//! Writers that take interleaved samples in chunks and hand back the file in chunks.

mod flac;
mod ogg_opus;
mod wav;

pub use flac::flac;
pub use ogg_opus::OggOpus;
pub use wav::wav;

use crate::AudioError;

/// The file is `header`, then every chunk `push` returned, then `tail`. The header comes last
/// because it holds lengths that are known only at the end.
pub struct Ends {
    pub header: Vec<u8>,
    pub tail: Vec<u8>,
}

pub trait Encoder {
    fn push(&mut self, pcm: &[f32]) -> Result<Vec<u8>, AudioError>;
    fn finish(self: Box<Self>) -> Result<Ends, AudioError>;
}

/// Sample format of a lossless output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bits {
    I16,
    I24,
    F32,
}
