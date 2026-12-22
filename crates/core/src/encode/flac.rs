use super::{Bits, Encoder, Ends};
use crate::AudioError;
use flacenc::bitsink::ByteSink;
use flacenc::component::{BitRepr, StreamInfo};
use flacenc::config;
use flacenc::error::{Verified, Verify};
use flacenc::source::{Context, Fill, FrameBuf};

/// Samples per channel in every frame but the last.
const BLOCK: usize = 4096;
/// The highest rate flacenc accepts. Above it, frames are encoded as if at this rate and the rate
/// fields are rewritten: the samples do not depend on it.
const FLACENC_MAX_RATE: u32 = 96_000;

struct Flac {
    sample_rate: u32,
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
    let info = StreamInfo::new(sample_rate.min(FLACENC_MAX_RATE) as usize, channels, depth)
        .map_err(|_| AudioError::BadOptions)?;
    let frame = FrameBuf::with_size(channels, BLOCK).map_err(|_| AudioError::EncodeFailed)?;
    Ok(Box::new(Flac {
        sample_rate,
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
        let mut bytes = sink.as_slice().to_vec();
        if self.sample_rate > FLACENC_MAX_RATE {
            set_frame_rate(&mut bytes, self.sample_rate)?;
        }
        out.append(&mut bytes);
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
        if self.samples == 0 && self.pending.is_empty() {
            return Err(AudioError::EncodeFailed);
        }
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
        let mut info = sink.as_slice().to_vec();
        // bytes 10..13 of the body hold the 20-bit rate, then channels and part of the depth
        let low = info.get(12).copied().unwrap_or(0) & 0x0f;
        let rate = ((self.sample_rate << 4) | u32::from(low)).to_be_bytes();
        if let (Some(to), Some(from)) = (info.get_mut(10..13), rate.get(1..)) {
            to.copy_from_slice(from);
        }
        header.append(&mut info);
        Ok(Ends { header, tail })
    }
}

/// Rewrites a frame's sample rate code and the two checksums that cover it.
fn set_frame_rate(frame: &mut [u8], rate: u32) -> Result<(), AudioError> {
    // the codes for rates above 96 kHz; 0 sends the decoder to STREAMINFO
    let code = match rate {
        176_400 => 2,
        192_000 => 3,
        _ => 0,
    };
    let byte = frame.get_mut(2).ok_or(AudioError::EncodeFailed)?;
    *byte = (*byte & 0xf0) | code;
    let block_code = *byte >> 4;
    // the frame number is written like UTF-8: its first byte says how long it is
    let number = match frame.get(4).map(|b| b.leading_ones()) {
        Some(0) => 1,
        Some(n) => n as usize,
        None => return Err(AudioError::EncodeFailed),
    };
    let extra = match block_code {
        6 => 1,
        7 => 2,
        _ => 0,
    };
    let crc8_at = 4 + number + extra;
    let crc8 = crc(
        frame.get(..crc8_at).ok_or(AudioError::EncodeFailed)?,
        0x07,
        8,
    );
    *frame.get_mut(crc8_at).ok_or(AudioError::EncodeFailed)? = crc8 as u8;
    let end = frame.len().checked_sub(2).ok_or(AudioError::EncodeFailed)?;
    let (body, tail) = frame.split_at_mut(end);
    tail.copy_from_slice(&crc(body, 0x8005, 16).to_be_bytes());
    Ok(())
}

/// MSB-first CRC from zero, `width` 8 or 16, as FLAC uses.
fn crc(data: &[u8], poly: u16, width: u32) -> u16 {
    let mut c: u16 = 0;
    for &b in data {
        c ^= u16::from(b) << (width - 8);
        for _ in 0..8 {
            let top = c & (1 << (width - 1)) != 0;
            c <<= 1;
            if top {
                c ^= poly;
            }
        }
    }
    if width == 8 { c & 0xff } else { c }
}
