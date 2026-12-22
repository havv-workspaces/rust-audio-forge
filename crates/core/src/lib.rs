//! Audio decoding and processing for audio-forge. Pure Rust: no C, no unsafe.
#![forbid(unsafe_code)]

mod encode;
mod error;
mod meter;
mod probe;
mod process;
mod source;

pub use encode::{Bits, Encoder, Ends, OggOpus, flac, wav};
pub use error::AudioError;
pub use meter::{Loudness, Meter, normalise_gain_db};
pub use probe::probe;
pub use process::{ProcessOptions, Processor};
pub use source::{Info, Source};

/// Longest audio accepted, in seconds (3 hours).
pub const MAX_DURATION_SEC: f64 = 10_800.0;
