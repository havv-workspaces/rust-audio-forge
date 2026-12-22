//! First pass over a file: integrated loudness (EBU R128) and sample peak.

use crate::AudioError;
use ebur128::{EbuR128, Mode};

/// Highest sample peak a normalised file may reach.
const CEILING_DBFS: f64 = -1.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Loudness {
    /// `None` for silence and for less than one 400 ms block.
    pub lufs: Option<f64>,
    pub peak: f32,
    pub frames: u64,
}

pub struct Meter {
    r128: EbuR128,
    channels: usize,
    peak: f32,
    frames: u64,
}

impl Meter {
    pub fn new(rate: u32, channels: u16) -> Result<Self, AudioError> {
        if !(1..=2).contains(&channels) {
            return Err(AudioError::BadOptions);
        }
        let r128 =
            EbuR128::new(u32::from(channels), rate, Mode::I).map_err(|_| AudioError::BadOptions)?;
        Ok(Self {
            r128,
            channels: usize::from(channels),
            peak: 0.0,
            frames: 0,
        })
    }

    pub fn push(&mut self, pcm: &[f32]) -> Result<(), AudioError> {
        // one infinite sample would otherwise make the loudness and the gain infinite
        let clean: Vec<f32> = pcm
            .iter()
            .map(|&s| if s.is_finite() { s } else { 0.0 })
            .collect();
        self.r128
            .add_frames_f32(&clean)
            .map_err(|_| AudioError::EncodeFailed)?;
        self.peak = clean.iter().fold(self.peak, |p, s| p.max(s.abs()));
        self.frames += (pcm.len() / self.channels) as u64;
        Ok(())
    }

    pub fn finish(self) -> Loudness {
        Loudness {
            // silence reads as minus infinity
            lufs: self.r128.loudness_global().ok().filter(|l| l.is_finite()),
            peak: self.peak,
            frames: self.frames,
        }
    }
}

/// The gain in dB that brings `l` to `target_lufs`, and whether the peak ceiling cut it short.
pub fn normalise_gain_db(l: &Loudness, target_lufs: f64) -> (f64, bool) {
    let Some(lufs) = l.lufs else {
        return (0.0, false);
    };
    let wanted = target_lufs - lufs;
    let headroom = CEILING_DBFS - 20.0 * f64::from(l.peak).log10();
    if wanted > headroom {
        (headroom, true)
    } else {
        (wanted, false)
    }
}
