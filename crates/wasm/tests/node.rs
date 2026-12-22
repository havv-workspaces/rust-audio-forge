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
