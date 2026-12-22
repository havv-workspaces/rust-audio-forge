//! Audio decoding and processing for audio-forge. Pure Rust: no C, no unsafe.
#![forbid(unsafe_code)]

mod encode;
mod error;
mod probe;
mod source;

pub use encode::{Bits, Encoder, Ends, wav};
pub use error::AudioError;
pub use probe::probe;
pub use source::{Info, Source};

/// Longest audio accepted, in seconds (3 hours).
pub const MAX_DURATION_SEC: f64 = 10_800.0;
