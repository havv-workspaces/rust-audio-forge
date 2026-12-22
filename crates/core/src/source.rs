//! What a file holds (the container from its first bytes, the audio track from symphonia), and
//! its samples, decoded a packet at a time.

use crate::{AudioError, MAX_DURATION_SEC, probe};
use std::io::ErrorKind;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{self, CodecParameters, CodecType, Decoder, DecoderOptions};
use symphonia::core::errors::Error;
use symphonia::core::formats::FormatReader;
use symphonia::core::io::MediaSource;

/// This many unreadable packets are skipped; one more in a row and the file is refused.
const MAX_BAD_PACKETS: u32 = 64;
/// Packets in a row that disagree about rate or channels before it is a change and not damage.
const SPEC_CHANGE_PACKETS: u32 = 4;

#[derive(Debug, Clone, PartialEq)]
pub struct Info {
    pub container: String,
    pub codec: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub duration_sec: Option<f64>,
    /// A codec symphonia cannot decode (Opus, HE-AAC): the browser decodes it.
    pub external: bool,
    /// The setup data of an external codec: an OpusHead, or an AudioSpecificConfig.
    pub codec_private: Option<Vec<u8>>,
}

/// The container named by the magic bytes, or `None` for anything else.
pub(crate) fn sniff(head: &[u8]) -> Option<&'static str> {
    let at =
        |from: usize, magic: &[u8]| head.get(from..).is_some_and(|rest| rest.starts_with(magic));
    if at(0, b"RIFF") && at(8, b"WAVE") {
        Some("wav")
    } else if at(0, b"fLaC") {
        Some("flac")
    } else if at(0, b"OggS") {
        Some("ogg")
    } else if at(4, b"ftyp") {
        Some(if at(8, b"M4A ") { "m4a" } else { "mp4" })
    } else if at(0, &[0x1a, 0x45, 0xdf, 0xa3]) {
        Some(if head.windows(4).any(|w| w == b"webm") {
            "webm"
        } else {
            "mkv"
        })
    } else {
        match head {
            // MPEG frame sync; layer bits 00 are ADTS (AAC), anything else MPEG audio.
            [0xff, b, ..] if b & 0xf6 == 0xf0 => Some("aac"),
            [0xff, b, ..] if b & 0xe0 == 0xe0 => Some("mp3"),
            _ => None,
        }
    }
}

fn codec_name(c: CodecType) -> &'static str {
    // no opus decoder is registered, so it has no descriptor
    if c == codecs::CODEC_TYPE_OPUS {
        return "opus";
    }
    match symphonia::default::get_codecs()
        .get_codec(c)
        .map(|d| d.short_name)
    {
        Some(n) if n.starts_with("pcm_") => "pcm",
        Some(n) => n,
        None => "unknown",
    }
}

/// Explicit SBR/PS signalling in the AudioSpecificConfig (object types 5 and 29).
fn is_he_aac(p: &CodecParameters) -> bool {
    p.codec == codecs::CODEC_TYPE_AAC
        && p.extra_data
            .as_ref()
            .and_then(|d| d.first())
            .is_some_and(|b| matches!(b >> 3, 5 | 29))
}

/// symphonia's isomp4 reader leaves the channel count of AAC and Opus to the codec's setup data.
fn channels_from_extra_data(p: &CodecParameters) -> Option<usize> {
    let data = p.extra_data.as_deref()?;
    let n = match p.codec {
        // AudioSpecificConfig: 5 bits object type, 4 bits rate index, 4 bits channel configuration
        codecs::CODEC_TYPE_AAC => match (data.get(1)? >> 3) & 0x0f {
            7 => 8,
            c => c,
        },
        // OpusHead
        codecs::CODEC_TYPE_OPUS => *data.get(9)?,
        _ => return None,
    };
    (n > 0).then_some(usize::from(n))
}

/// False for the "not known" markers: fragmented mp4 writes 0 or all ones, and a WAV written to
/// a pipe declares a data chunk of `u32::MAX` bytes.
fn is_real_length(container: &str, p: &CodecParameters, channels: u16, frames: u64) -> bool {
    if frames == 0 || frames == u64::from(u32::MAX) || frames == u64::MAX {
        return false;
    }
    let bytes = p.bits_per_coded_sample.or(p.bits_per_sample).unwrap_or(0) / 8;
    let block = u64::from(channels) * u64::from(bytes);
    !(container == "wav" && block > 0 && frames >= u64::from(u32::MAX) / block)
}

/// symphonia hands over an mp4's `dOps` box behind the `OpusHead` magic as it stands, but its
/// numbers are big-endian where an OpusHead's are little-endian: pre-skip, rate and gain.
fn dops_to_opus_head(head: &mut [u8]) {
    for field in [10..12, 12..16, 16..18] {
        if let Some(bytes) = head.get_mut(field) {
            bytes.reverse();
        }
    }
}

pub(crate) fn info(container: &str, p: &CodecParameters) -> Info {
    let sample_rate = p.sample_rate.unwrap_or(0);
    let channels = p
        .channels
        .map(|c| c.count())
        .or_else(|| p.channel_layout.map(|l| l.into_channels().count()))
        .or_else(|| channels_from_extra_data(p))
        .and_then(|c| u16::try_from(c).ok())
        .unwrap_or(0);
    let external = p.codec == codecs::CODEC_TYPE_OPUS || is_he_aac(p);
    let duration_sec = p
        .n_frames
        .filter(|&n| sample_rate > 0 && is_real_length(container, p, channels, n))
        .map(|n| match p.time_base {
            Some(tb) => {
                let t = tb.calc_time(n);
                t.seconds as f64 + t.frac
            }
            None => n as f64 / f64::from(sample_rate),
        });
    Info {
        container: container.to_owned(),
        codec: codec_name(p.codec).to_owned(),
        sample_rate,
        channels,
        duration_sec,
        external,
        codec_private: p.extra_data.as_ref().filter(|_| external).map(|d| {
            let mut d = d.to_vec();
            if matches!(container, "mp4" | "m4a") && p.codec == codecs::CODEC_TYPE_OPUS {
                dops_to_opus_head(&mut d);
            }
            d
        }),
    }
}

/// The audio of one file, pulled in chunks.
pub struct Source {
    format: Box<dyn FormatReader>,
    /// `None` for an external codec, whose packets are handed out instead.
    decoder: Option<Box<dyn Decoder>>,
    track_id: u32,
    info: Info,
    /// The chunk decoded by `open`, not yet handed out.
    first: Option<Vec<f32>>,
    /// The same for the packet of an external codec.
    first_packet: Option<Vec<u8>>,
    frames: u64,
    damaged: bool,
}

impl Source {
    /// Reads the headers and the first packet, so `info` holds the rate and channels as decoded.
    pub fn open(src: Box<dyn MediaSource>) -> Result<Self, AudioError> {
        let probe::Opened {
            format,
            track,
            info,
        } = probe::open(src)?;
        let decoder = match info.external {
            true => None,
            false => Some(
                symphonia::default::get_codecs()
                    .make(&track.codec_params, &DecoderOptions::default())
                    .map_err(|_| AudioError::Unsupported)?,
            ),
        };
        let mut source = Self {
            format,
            decoder,
            track_id: track.id,
            info,
            first: None,
            first_packet: None,
            frames: 0,
            damaged: false,
        };
        if source.decoder.is_some() {
            source.first = source.decode()?;
        } else {
            source.first_packet = source.read_packet()?;
        }
        if source.first.is_none() && source.first_packet.is_none() {
            return Err(AudioError::NoAudio);
        }
        Ok(source)
    }

    pub fn info(&self) -> &Info {
        &self.info
    }

    /// True once any packet has been skipped as unreadable.
    pub fn damaged(&self) -> bool {
        self.damaged
    }

    /// The next interleaved samples, or `None` at the end of the file.
    pub fn next_pcm(&mut self) -> Result<Option<Vec<f32>>, AudioError> {
        match self.first.take() {
            Some(pcm) => Ok(Some(pcm)),
            None => self.decode(),
        }
    }

    /// The next packet of an external codec, or `None` at the end of the file.
    pub fn next_packet(&mut self) -> Result<Option<Vec<u8>>, AudioError> {
        if self.decoder.is_some() {
            return Err(AudioError::Unsupported);
        }
        match self.first_packet.take() {
            Some(p) => Ok(Some(p)),
            None => self.read_packet(),
        }
    }

    fn read_packet(&mut self) -> Result<Option<Vec<u8>>, AudioError> {
        loop {
            match self.format.next_packet() {
                Ok(p) if p.track_id() != self.track_id => {}
                Ok(p) => return Ok(Some(p.data.into_vec())),
                Err(Error::IoError(e)) if e.kind() == ErrorKind::UnexpectedEof => return Ok(None),
                Err(Error::ResetRequired) => return Err(AudioError::Unsupported),
                Err(_) => return Err(AudioError::Corrupt),
            }
        }
    }

    fn decode(&mut self) -> Result<Option<Vec<f32>>, AudioError> {
        let Some(decoder) = self.decoder.as_mut() else {
            return Err(AudioError::Unsupported);
        };
        let (mut bad, mut changed) = (0u32, 0u32);
        loop {
            let decoded = match self.format.next_packet() {
                Ok(packet) if packet.track_id() != self.track_id => continue,
                Ok(packet) => decoder.decode(&packet),
                // the end, or a file cut short: keep what there is
                Err(Error::IoError(e)) if e.kind() == ErrorKind::UnexpectedEof => {
                    return if self.frames == 0 && bad > 0 {
                        Err(AudioError::Corrupt)
                    } else {
                        Ok(None)
                    };
                }
                // a second stream chained after the first
                Err(Error::ResetRequired) => return Err(AudioError::Unsupported),
                // the file could not be read: what was decoded is not the whole of it
                Err(Error::IoError(_)) => return Err(AudioError::Corrupt),
                Err(e) => Err(e),
            };
            match decoded {
                Ok(buf) if buf.frames() == 0 => {}
                Ok(buf) => {
                    let spec = *buf.spec();
                    let channels = u16::try_from(spec.channels.count())
                        .map_err(|_| AudioError::Unsupported)?;
                    if self.frames == 0 {
                        self.info.sample_rate = spec.rate;
                        self.info.channels = channels;
                    } else if (spec.rate, channels) != (self.info.sample_rate, self.info.channels) {
                        return Err(AudioError::Unsupported);
                    }
                    self.frames += buf.frames() as u64;
                    if self.frames as f64 > MAX_DURATION_SEC * f64::from(spec.rate) {
                        return Err(AudioError::TooLong);
                    }
                    let mut pcm = SampleBuffer::<f32>::new(buf.capacity() as u64, spec);
                    pcm.copy_interleaved_ref(buf);
                    return Ok(Some(pcm.samples().to_vec()));
                }
                // the MPEG decoder refuses a frame whose rate or channels differ from the first
                Err(Error::DecodeError(m)) if m.contains("signal spec") => {
                    self.damaged = true;
                    changed += 1;
                    if changed >= SPEC_CHANGE_PACKETS {
                        return Err(AudioError::Unsupported);
                    }
                }
                Err(_) => {
                    bad += 1;
                    self.damaged = true;
                    if bad > MAX_BAD_PACKETS {
                        return Err(AudioError::Corrupt);
                    }
                }
            }
        }
    }
}
