#![cfg(target_arch = "wasm32")]
#![allow(clippy::unwrap_used)] // a failed assertion is the point of a test

#[path = "../../core/tests/fixtures/mod.rs"]
mod fixtures;

use js_sys::{Function, Reflect, Uint8Array};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_test::wasm_bindgen_test;

/// A `read(offset, len)` over a byte vector, as the worker builds one over a File.
fn reader(bytes: Vec<u8>) -> (f64, Function) {
    let size = bytes.len() as f64;
    let read = Closure::<dyn Fn(f64, f64) -> Uint8Array>::new(move |offset: f64, len: f64| {
        let start = (offset as usize).min(bytes.len());
        let end = start.saturating_add(len as usize).min(bytes.len());
        Uint8Array::from(bytes.get(start..end).unwrap_or_default())
    });
    (size, read.into_js_value().unchecked_into())
}

fn get(v: &JsValue, key: &str) -> JsValue {
    Reflect::get(v, &key.into()).unwrap()
}

#[wasm_bindgen_test]
fn probes_a_wav_through_js_reads() {
    let (size, read) = reader(fixtures::wav(48_000, 1, 0.5));
    let info = audio_forge_wasm::probe(size, read).ok().unwrap();
    assert_eq!(get(&info, "container").as_string().as_deref(), Some("wav"));
    assert_eq!(get(&info, "sampleRate").as_f64(), Some(48_000.0));
    assert_eq!(get(&info, "channels").as_f64(), Some(1.0));
    assert_eq!(get(&info, "durationSec").as_f64(), Some(0.5));
    assert_eq!(get(&info, "external").as_bool(), Some(false));
}

#[wasm_bindgen_test]
fn error_message_is_the_code() {
    let (size, read) = reader(b"not audio".to_vec());
    let err: JsValue = audio_forge_wasm::probe(size, read).err().unwrap().into();
    assert_eq!(
        get(&err, "message").as_string().as_deref(),
        Some("unknown_format")
    );
}

fn options(json: &str) -> JsValue {
    js_sys::JSON::parse(json).unwrap()
}

#[wasm_bindgen_test]
fn converts_a_wav_to_flac_and_back() {
    let (size, read) = reader(fixtures::wav(48_000, 2, 0.5));
    let mut source = audio_forge_wasm::Source::new(size, read).ok().unwrap();
    let info = source.info().ok().unwrap();
    assert_eq!(get(&info, "channels").as_f64(), Some(2.0));
    assert!(!source.damaged());

    let mut processor = audio_forge_wasm::Processor::new(48_000, 2, options("{}"))
        .ok()
        .unwrap();
    assert_eq!(
        (processor.out_rate(), processor.out_channels()),
        (48_000, 2)
    );
    let mut meter = audio_forge_wasm::Meter::new(48_000, 2).ok().unwrap();
    let mut encoder = audio_forge_wasm::Encoder::flac(48_000, 2, 16).ok().unwrap();
    let (mut body, mut original) = (Vec::new(), Vec::new());
    while let Some(pcm) = source.next_pcm().ok().unwrap() {
        original.extend_from_slice(&pcm);
        let out = processor.push(&pcm).ok().unwrap();
        meter.push(&out).ok().unwrap();
        body.extend(encoder.push(&out).ok().unwrap());
    }
    body.extend(
        encoder
            .push(&processor.finish().ok().unwrap())
            .ok()
            .unwrap(),
    );
    let loudness = meter.finish(Some(-14.0)).ok().unwrap();
    assert_eq!(get(&loudness, "frames").as_f64(), Some(24_000.0));
    assert!(get(&loudness, "gainDb").as_f64().unwrap() < 0.0);
    assert_eq!(get(&loudness, "capped").as_bool(), Some(false));
    let ends = encoder.finish().ok().unwrap();
    let part = |i| Uint8Array::from(ends.get(i)).to_vec();
    let file = [part(0), body, part(1)].concat();

    let (size, read) = reader(file);
    let mut back = audio_forge_wasm::Source::new(size, read).ok().unwrap();
    let mut decoded = Vec::new();
    while let Some(pcm) = back.next_pcm().ok().unwrap() {
        decoded.extend(pcm);
    }
    assert_eq!(decoded, original);
}

#[wasm_bindgen_test]
fn options_are_read_in_camel_case() {
    let new = |json| audio_forge_wasm::Processor::new(48_000, 2, options(json));
    let p = new(r#"{"sampleRate":8000,"channels":1,"trimEnd":null}"#)
        .ok()
        .unwrap();
    assert_eq!((p.out_rate(), p.out_channels()), (8000, 1));
    for bad in [r#"{"fadeOut":1}"#, r#"{"trimStart":-1}"#] {
        let err: JsValue = new(bad).err().unwrap().into();
        assert_eq!(
            get(&err, "message").as_string().as_deref(),
            Some("bad_options")
        );
    }
}

#[wasm_bindgen_test]
fn muxes_opus_packets() {
    let mut ogg = audio_forge_wasm::OggOpus::new(2, 312, 48_000);
    let mut file = ogg.push(&[0xfc; 40], 960).ok().unwrap();
    file.extend(ogg.finish(600.0).ok().unwrap());
    assert!(file.starts_with(b"OggS"));
    assert!(ogg.push(&[0xfc; 40], 960).is_err());
}
