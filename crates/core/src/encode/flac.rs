use super::{Bits, Encoder, Ends};
use crate::AudioError;
use flacenc::bitsink::ByteSink;
use flacenc::component::{BitRepr, StreamInfo};
use flacenc::config;
use flacenc::error::{Verified, Verify};
use flacenc::source::{Context, Fill, FrameBuf};

/// Samples per channel in every frame but the last.
const BLOCK: usize = 4096;

struct Flac {
    config: Verified<config::Encoder>,
    info: StreamInfo,
    /// Totals and the MD5 of the samples, for STREAMINFO.
    totals: Context,
    frame: FrameBuf,
    channels: usize,
    full_scale: f32,
    pending: Vec<i32>,
    frames: usize,
    samples: usize,
}

pub fn flac(sample_rate: u32, channels: u16, bits: Bits) -> Result<Box<dyn Encoder>, AudioError> {
    let depth: usize = match bits {
        Bits::I16 => 16,
        Bits::I24 => 24,
        Bits::F32 => return Err(AudioError::BadOptions),
    };
    if sample_rate == 0 || sample_rate > 192_000 || !(1..=2).contains(&channels) {
        return Err(AudioError::BadOptions);
    }
    let channels = usize::from(channels);
    let config = config::Encoder::default()
        .into_verified()
        .map_err(|_| AudioError::EncodeFailed)?;
    let info = StreamInfo::new(sample_rate as usize, channels, depth)
        .map_err(|_| AudioError::BadOptions)?;
    let frame = FrameBuf::with_size(channels, BLOCK).map_err(|_| AudioError::EncodeFailed)?;
    Ok(Box::new(Flac {
        config,
        info,
        totals: Context::new(depth, channels),
        frame,
        channels,
        full_scale: (1u32 << (depth - 1)) as f32,
        pending: Vec::new(),
        frames: 0,
        samples: 0,
    }))
}

impl Flac {
    /// Encodes `block`, at most one frame's worth of interleaved samples.
    fn encode(&mut self, block: &[i32], out: &mut Vec<u8>) -> Result<(), AudioError> {
        let failed = |_| AudioError::EncodeFailed;
        self.totals.fill_interleaved(block).map_err(failed)?;
        self.frame.fill_interleaved(block).map_err(failed)?;
        let frame =
            flacenc::encode_fixed_size_frame(&self.config, &self.frame, self.frames, &self.info)
                .map_err(|_| AudioError::EncodeFailed)?;
        self.info.update_frame_info(&frame);
        let mut sink = ByteSink::new();
        frame
            .write(&mut sink)
            .map_err(|_| AudioError::EncodeFailed)?;
        out.extend_from_slice(sink.as_slice());
        self.frames += 1;
        self.samples += block.len() / self.channels;
        Ok(())
    }
}

impl Encoder for Flac {
    fn push(&mut self, pcm: &[f32]) -> Result<Vec<u8>, AudioError> {
        let scale = self.full_scale;
        // `clamp` keeps NaN, which `as` then turns into 0
        self.pending.extend(
            pcm.iter()
                .map(|&s| (s * scale).round().clamp(-scale, scale - 1.0) as i32),
        );
        let block = BLOCK * self.channels;
        let pending = std::mem::take(&mut self.pending);
        let mut out = Vec::new();
        let mut chunks = pending.chunks_exact(block);
        for chunk in &mut chunks {
            self.encode(chunk, &mut out)?;
        }
        self.pending = chunks.remainder().to_vec();
        Ok(out)
    }

    fn finish(mut self: Box<Self>) -> Result<Ends, AudioError> {
        let mut tail = Vec::new();
        let last = std::mem::take(&mut self.pending);
        if !last.is_empty() {
            self.encode(&last, &mut tail)?;
        }
        // the short last frame does not count towards the stream's block size
        self.info
            .set_block_sizes(BLOCK, BLOCK)
            .map_err(|_| AudioError::EncodeFailed)?;
        self.info.set_total_samples(self.samples);
        self.info.set_md5_digest(&self.totals.md5_digest());
        let mut sink = ByteSink::new();
        self.info
            .write(&mut sink)
            .map_err(|_| AudioError::EncodeFailed)?;
        // magic, then the header of the last metadata block: STREAMINFO, 34 bytes
        let mut header = b"fLaC\x80\0\0\x22".to_vec();
        header.extend_from_slice(sink.as_slice());
        Ok(Ends { header, tail })
    }
}
