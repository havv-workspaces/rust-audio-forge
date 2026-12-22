//! The browser face of `audio-forge-core`.

mod js_source;

use audio_forge_core::AudioError;
use js_sys::Function;
use serde::Serialize;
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
}

fn js_error(e: AudioError) -> JsError {
    JsError::new(e.code())
}

/// What the file of `size` bytes holds. `read(offset, len)` returns a `Uint8Array` synchronously.
/// Throws an `Error` whose message is a code of `AudioError`.
#[wasm_bindgen]
pub fn probe(size: f64, read: Function) -> Result<JsValue, JsError> {
    let source = js_source::JsSource::new(size, read);
    let i = audio_forge_core::probe(Box::new(source)).map_err(js_error)?;
    let info = JsInfo {
        container: i.container,
        codec: i.codec,
        sample_rate: i.sample_rate,
        channels: i.channels,
        duration_sec: i.duration_sec,
        external: i.external,
    };
    let serializer = serde_wasm_bindgen::Serializer::new().serialize_missing_as_null(true);
    info.serialize(&serializer)
        .map_err(|_| JsError::new("corrupt"))
}
