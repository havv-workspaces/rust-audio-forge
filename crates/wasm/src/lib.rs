//! The browser face of `audio-forge-core`. Every thrown `Error` has a code of `AudioError` as
//! its message. A stage that has been finished throws `encode_failed` if used again.

mod js_source;

use audio_forge_core as core;
use core::AudioError;
use js_sys::{Array, Function, Uint8Array};
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JsInfo {
    container: String,
    codec: String,
    sample_rate: u32,
    channels: u16,
    duration_sec: Option<f64>,
    external: bool,
    codec_private: Option<Vec<u8>>,
}

impl From<core::Info> for JsInfo {
    fn from(i: core::Info) -> Self {
        Self {
            container: i.container,
            codec: i.codec,
            sample_rate: i.sample_rate,
            channels: i.channels,
            duration_sec: i.duration_sec,
            external: i.external,
            codec_private: i.codec_private,
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct JsOptions {
    trim_start: f64,
    trim_end: Option<f64>,
    sample_rate: Option<u32>,
    channels: Option<u16>,
    gain_db: f64,
    fade_in: f64,
    fade_out: f64,
    total_out_frames: Option<f64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JsMeasure {
    frames: f64,
    gain_db: f64,
    capped: bool,
}

fn js_error(e: AudioError) -> JsError {
    JsError::new(e.code())
}

/// A plain object, with `null` rather than a missing key for `None`.
fn object(value: &impl Serialize) -> Result<JsValue, JsError> {
    let serializer = serde_wasm_bindgen::Serializer::new().serialize_missing_as_null(true);
    value
        .serialize(&serializer)
        .map_err(|_| JsError::new("corrupt"))
}

fn spent<T>(stage: Option<T>) -> Result<T, JsError> {
    stage.ok_or_else(|| js_error(AudioError::EncodeFailed))
}

/// What the file of `size` bytes holds. `read(offset, len)` returns a `Uint8Array` synchronously.
#[wasm_bindgen]
pub fn probe(size: f64, read: Function) -> Result<JsValue, JsError> {
    let source = js_source::JsSource::new(size, read);
    let info = core::probe(Box::new(source)).map_err(js_error)?;
    object(&JsInfo::from(info))
}

/// The samples of one file, read through `read(offset, len)` as they are needed.
#[wasm_bindgen]
pub struct Source(core::Source);

#[wasm_bindgen]
impl Source {
    #[wasm_bindgen(constructor)]
    pub fn new(size: f64, read: Function) -> Result<Source, JsError> {
        let source = js_source::JsSource::new(size, read);
        core::Source::open(Box::new(source))
            .map(Source)
            .map_err(js_error)
    }

    pub fn info(&self) -> Result<JsValue, JsError> {
        object(&JsInfo::from(self.0.info().clone()))
    }

    /// Interleaved samples, or `undefined` at the end.
    #[wasm_bindgen(js_name = nextPcm)]
    pub fn next_pcm(&mut self) -> Result<Option<Vec<f32>>, JsError> {
        self.0.next_pcm().map_err(js_error)
    }

    /// The next packet of an external codec, or `undefined` at the end.
    #[wasm_bindgen(js_name = nextPacket)]
    pub fn next_packet(&mut self) -> Result<Option<Vec<u8>>, JsError> {
        self.0.next_packet().map_err(js_error)
    }

    pub fn damaged(&self) -> bool {
        self.0.damaged()
    }
}

#[wasm_bindgen]
pub struct Processor {
    stage: Option<core::Processor>,
    out_rate: u32,
    out_channels: u16,
}

#[wasm_bindgen]
impl Processor {
    #[wasm_bindgen(constructor)]
    pub fn new(src_rate: u32, src_channels: u16, options: JsValue) -> Result<Processor, JsError> {
        let o: JsOptions = serde_wasm_bindgen::from_value(options)
            .map_err(|_| js_error(AudioError::BadOptions))?;
        let stage = core::Processor::new(
            src_rate,
            src_channels,
            core::ProcessOptions {
                trim_start: o.trim_start,
                trim_end: o.trim_end,
                sample_rate: o.sample_rate,
                channels: o.channels,
                gain_db: o.gain_db,
                fade_in: o.fade_in,
                fade_out: o.fade_out,
                total_out_frames: o.total_out_frames.map(|n| n as u64),
            },
        )
        .map_err(js_error)?;
        Ok(Processor {
            out_rate: stage.out_rate(),
            out_channels: stage.out_channels(),
            stage: Some(stage),
        })
    }

    #[wasm_bindgen(getter, js_name = outRate)]
    pub fn out_rate(&self) -> u32 {
        self.out_rate
    }

    #[wasm_bindgen(getter, js_name = outChannels)]
    pub fn out_channels(&self) -> u16 {
        self.out_channels
    }

    pub fn push(&mut self, pcm: &[f32]) -> Result<Vec<f32>, JsError> {
        spent(self.stage.as_mut())?.push(pcm).map_err(js_error)
    }

    pub fn finish(&mut self) -> Result<Vec<f32>, JsError> {
        spent(self.stage.take())?.finish().map_err(js_error)
    }
}

#[wasm_bindgen]
pub struct Meter(Option<core::Meter>);

#[wasm_bindgen]
impl Meter {
    #[wasm_bindgen(constructor)]
    pub fn new(rate: u32, channels: u16) -> Result<Meter, JsError> {
        core::Meter::new(rate, channels)
            .map(|m| Meter(Some(m)))
            .map_err(js_error)
    }

    pub fn push(&mut self, pcm: &[f32]) -> Result<(), JsError> {
        spent(self.0.as_mut())?.push(pcm).map_err(js_error)
    }

    /// `{frames, gainDb, capped}`: the gain to `target` LUFS, or 0 when no target is given.
    pub fn finish(&mut self, target: Option<f64>) -> Result<JsValue, JsError> {
        let loudness = spent(self.0.take())?.finish();
        let (gain_db, capped) =
            target.map_or((0.0, false), |t| core::normalise_gain_db(&loudness, t));
        object(&JsMeasure {
            frames: loudness.frames as f64,
            gain_db,
            capped,
        })
    }
}

#[wasm_bindgen]
pub struct Encoder(Option<Box<dyn core::Encoder>>);

fn bits(n: u32) -> Result<core::Bits, JsError> {
    match n {
        16 => Ok(core::Bits::I16),
        24 => Ok(core::Bits::I24),
        32 => Ok(core::Bits::F32),
        _ => Err(js_error(AudioError::BadOptions)),
    }
}

#[wasm_bindgen]
impl Encoder {
    pub fn wav(rate: u32, channels: u16, depth: u32) -> Result<Encoder, JsError> {
        core::wav(rate, channels, bits(depth)?)
            .map(|e| Encoder(Some(e)))
            .map_err(js_error)
    }

    pub fn flac(rate: u32, channels: u16, depth: u32) -> Result<Encoder, JsError> {
        core::flac(rate, channels, bits(depth)?)
            .map(|e| Encoder(Some(e)))
            .map_err(js_error)
    }

    pub fn push(&mut self, pcm: &[f32]) -> Result<Vec<u8>, JsError> {
        spent(self.0.as_mut())?.push(pcm).map_err(js_error)
    }

    /// `[header, tail]`: the file is header, then what `push` returned, then tail.
    pub fn finish(&mut self) -> Result<Array, JsError> {
        let ends = spent(self.0.take())?.finish().map_err(js_error)?;
        Ok([ends.header, ends.tail]
            .iter()
            .map(|bytes| Uint8Array::from(bytes.as_slice()))
            .collect())
    }
}

#[wasm_bindgen]
pub struct OggOpus(Option<core::OggOpus>);

#[wasm_bindgen]
impl OggOpus {
    #[wasm_bindgen(constructor)]
    pub fn new(channels: u16, pre_skip: u16, input_rate: u32) -> OggOpus {
        OggOpus(Some(core::OggOpus::new(channels, pre_skip, input_rate)))
    }

    pub fn push(&mut self, packet: &[u8], frames_48k: u32) -> Result<Vec<u8>, JsError> {
        spent(self.0.as_mut())?
            .push(packet, frames_48k)
            .map_err(js_error)
    }

    pub fn finish(&mut self, input_frames_48k: f64) -> Result<Vec<u8>, JsError> {
        spent(self.0.take())?
            .finish(input_frames_48k as u64)
            .map_err(js_error)
    }
}
