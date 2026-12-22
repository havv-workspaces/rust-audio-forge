//! Trim, channel mix, resampling, gain and fades, a chunk at a time.

use crate::AudioError;
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{
    Async, FixedAsync, Resampler, SincInterpolationParameters, SincInterpolationType,
    WindowFunction,
};

/// Input frames given to the resampler at once. Fixed, so chunking does not change the output.
const RESAMPLE_CHUNK: usize = 1024;
/// Lower source rates are refused for resampling: one chunk would ask for gigabytes of output.
const MIN_RESAMPLE_RATE: u32 = 1_000;

#[derive(Debug, Clone, Default)]
pub struct ProcessOptions {
    /// Seconds of the source.
    pub trim_start: f64,
    pub trim_end: Option<f64>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u16>,
    pub gain_db: f64,
    pub fade_in: f64,
    pub fade_out: f64,
    /// Length of the output, which a fade-out needs to know where to begin.
    pub total_out_frames: Option<u64>,
}

pub struct Processor {
    in_channels: usize,
    out_channels: u16,
    out_rate: u32,
    /// Source frames kept: `start..end`.
    start: u64,
    end: u64,
    seen: u64,
    kept: u64,
    resample: Option<Resample>,
    gain: f32,
    fade_in: u64,
    fade_out: u64,
    total_out: u64,
    emitted: u64,
}

impl Processor {
    pub fn new(src_rate: u32, src_channels: u16, o: ProcessOptions) -> Result<Self, AudioError> {
        let time = |t: f64| t.is_finite() && t >= 0.0;
        let out_rate = o.sample_rate.unwrap_or(src_rate);
        let out_channels = o.channels.unwrap_or(src_channels.min(2));
        let ok = src_rate > 0
            && src_rate <= 768_000
            && src_channels > 0
            && o.sample_rate.is_none_or(|r| (8_000..=192_000).contains(&r))
            && (1..=2).contains(&out_channels)
            && time(o.trim_start)
            && o.trim_end.is_none_or(|e| time(e) && e > o.trim_start)
            && o.gain_db.is_finite()
            && time(o.fade_in)
            && time(o.fade_out)
            && (o.fade_out == 0.0 || o.total_out_frames.is_some());
        if !ok {
            return Err(AudioError::BadOptions);
        }
        if out_rate != src_rate && src_rate < MIN_RESAMPLE_RATE {
            return Err(AudioError::Unsupported);
        }
        // `as` saturates, so an absurdly late time is simply past the end
        let frames = |t: f64, rate: u32| (t * f64::from(rate)).round() as u64;
        let resample = (out_rate != src_rate)
            .then(|| Resample::new(src_rate, out_rate, usize::from(out_channels)))
            .transpose()?;
        Ok(Self {
            in_channels: usize::from(src_channels),
            out_channels,
            out_rate,
            start: frames(o.trim_start, src_rate),
            end: o.trim_end.map_or(u64::MAX, |e| frames(e, src_rate)),
            seen: 0,
            kept: 0,
            resample,
            gain: 10f64.powf(o.gain_db / 20.0) as f32,
            fade_in: frames(o.fade_in, out_rate),
            fade_out: frames(o.fade_out, out_rate),
            total_out: o.total_out_frames.unwrap_or(0),
            emitted: 0,
        })
    }

    pub fn out_rate(&self) -> u32 {
        self.out_rate
    }

    pub fn out_channels(&self) -> u16 {
        self.out_channels
    }

    pub fn push(&mut self, pcm: &[f32]) -> Result<Vec<f32>, AudioError> {
        let frames = (pcm.len() / self.in_channels) as u64;
        let from = self.start.saturating_sub(self.seen).min(frames);
        let to = self.end.saturating_sub(self.seen).min(frames).max(from);
        self.seen += frames;
        self.kept += to - from;
        let mut mixed = Vec::new();
        for frame in pcm
            .chunks_exact(self.in_channels)
            .skip(from as usize)
            .take((to - from) as usize)
        {
            mix(frame, self.out_channels, &mut mixed);
        }
        let mut out = match &mut self.resample {
            Some(r) => r.push(&mixed)?,
            None => mixed,
        };
        self.shape(&mut out);
        Ok(out)
    }

    pub fn finish(mut self) -> Result<Vec<f32>, AudioError> {
        let none = match &self.resample {
            Some(r) => r.expected() == 0,
            None => self.kept == 0,
        };
        if none {
            return Err(AudioError::BadOptions);
        }
        let mut out = match self.resample.take() {
            Some(r) => r.finish()?,
            None => Vec::new(),
        };
        self.shape(&mut out);
        Ok(out)
    }

    /// Gain and fades, by position in the output.
    fn shape(&mut self, pcm: &mut [f32]) {
        for frame in pcm.chunks_exact_mut(usize::from(self.out_channels)) {
            let mut k = self.gain;
            if self.emitted < self.fade_in {
                k *= self.emitted as f32 / self.fade_in as f32;
            }
            // the last frame is silent
            let left = self.total_out.saturating_sub(self.emitted + 1);
            if self.fade_out > 0 && left < self.fade_out {
                k *= left as f32 / self.fade_out as f32;
            }
            frame.iter_mut().for_each(|s| *s *= k);
            self.emitted += 1;
        }
    }
}

/// Appends one source frame as `channels` (1 or 2) output samples. Samples that are not finite
/// become silence, so one bad value cannot spread through the filters.
fn mix(frame: &[f32], channels: u16, out: &mut Vec<f32>) {
    let clean = |s: f32| if s.is_finite() { s } else { 0.0 };
    let (left, right) = match *frame {
        [m] => (clean(m), clean(m)),
        [l, r] => (clean(l), clean(r)),
        _ => fold_down(frame, clean),
    };
    if channels == 1 {
        out.push((left + right) / 2.0);
    } else {
        out.extend([left, right]);
    }
}

#[derive(Clone, Copy)]
enum Side {
    Left,
    Right,
    Both,
    Neither,
}

/// Surround to stereo: the front pair as it is, every other speaker at -3 dB on its side (the
/// centres on both), the LFE dropped, and the sum scaled so it cannot clip.
fn fold_down(frame: &[f32], clean: impl Fn(f32) -> f32) -> (f32, f32) {
    use Side::{Both, Left as L, Neither as Lfe, Right as R};
    // the order of the WAV channel mask, which is the order the samples arrive in
    let layout: &[Side] = match frame.len() {
        3 => &[L, R, Both],
        4 => &[L, R, L, R],
        5 => &[L, R, Both, L, R],
        6 => &[L, R, Both, Lfe, L, R],
        7 => &[L, R, Both, Lfe, Both, L, R],
        _ => &[L, R, Both, Lfe, L, R, L, R],
    };
    let (mut left, mut right) = (0.0, 0.0);
    let (mut left_weight, mut right_weight) = (0.0, 0.0);
    for (i, (&side, &s)) in layout.iter().zip(frame).enumerate() {
        let k = if i < 2 {
            1.0
        } else {
            std::f32::consts::FRAC_1_SQRT_2
        };
        if matches!(side, L | Both) {
            left += k * clean(s);
            left_weight += k;
        }
        if matches!(side, R | Both) {
            right += k * clean(s);
            right_weight += k;
        }
    }
    (left / left_weight, right / right_weight)
}

struct Resample {
    inner: Async<f32>,
    channels: usize,
    ratio: f64,
    pending: Vec<f32>,
    /// Samples of filter delay still to drop from the start.
    skip: usize,
    in_frames: u64,
    out_frames: u64,
}

impl Resample {
    fn new(from: u32, to: u32, channels: usize) -> Result<Self, AudioError> {
        let ratio = f64::from(to) / f64::from(from);
        let mut parameters = SincInterpolationParameters::new(128, WindowFunction::BlackmanHarris2);
        parameters.interpolation = SincInterpolationType::Linear;
        parameters.oversampling_factor = 256;
        let inner = Async::new_sinc(
            ratio,
            1.0,
            &parameters,
            RESAMPLE_CHUNK,
            channels,
            FixedAsync::Input,
        )
        .map_err(|_| AudioError::Unsupported)?;
        let skip = inner.output_delay() * channels;
        Ok(Self {
            inner,
            channels,
            ratio,
            pending: Vec::new(),
            skip,
            in_frames: 0,
            out_frames: 0,
        })
    }

    fn push(&mut self, pcm: &[f32]) -> Result<Vec<f32>, AudioError> {
        self.in_frames += (pcm.len() / self.channels) as u64;
        self.pending.extend_from_slice(pcm);
        let mut out = Vec::new();
        let chunk = RESAMPLE_CHUNK * self.channels;
        let mut used = 0;
        while let Some(input) = self.pending.get(used..used + chunk) {
            let adapter = InterleavedSlice::new(input, self.channels, RESAMPLE_CHUNK)
                .map_err(|_| AudioError::EncodeFailed)?;
            let data = self
                .inner
                .process(&adapter, None)
                .map_err(|_| AudioError::EncodeFailed)?
                .take_data();
            let drop = self.skip.min(data.len());
            self.skip -= drop;
            out.extend(data.into_iter().skip(drop));
            used += chunk;
        }
        self.pending.drain(..used);
        self.out_frames += (out.len() / self.channels) as u64;
        Ok(out)
    }

    /// Output frames that the input so far is worth.
    fn expected(&self) -> u64 {
        (self.in_frames as f64 * self.ratio).round() as u64
    }

    /// Pushes silence until every input frame has come out of the filter.
    fn finish(mut self) -> Result<Vec<f32>, AudioError> {
        let expected = self.expected();
        let done = self.out_frames;
        let want = expected.saturating_sub(done) as usize * self.channels;
        let silence = vec![0.0; RESAMPLE_CHUNK * self.channels];
        let mut out = Vec::new();
        while out.len() < want {
            out.extend(self.push(&silence)?);
        }
        out.truncate(want);
        Ok(out)
    }
}
