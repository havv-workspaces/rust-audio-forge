//! What a file holds: the container from its first bytes, the audio track from symphonia.

use symphonia::core::codecs::{self, CodecParameters, CodecType};

#[derive(Debug, Clone, PartialEq)]
pub struct Info {
    pub container: String,
    pub codec: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub duration_sec: Option<f64>,
    /// A codec symphonia cannot decode (Opus, HE-AAC): the browser decodes it.
    pub external: bool,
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

pub(crate) fn info(container: &str, p: &CodecParameters) -> Info {
    let sample_rate = p.sample_rate.unwrap_or(0);
    let channels = p
        .channels
        .map(|c| c.count())
        .or_else(|| p.channel_layout.map(|l| l.into_channels().count()))
        .or_else(|| channels_from_extra_data(p))
        .and_then(|c| u16::try_from(c).ok())
        .unwrap_or(0);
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
        external: p.codec == codecs::CODEC_TYPE_OPUS || is_he_aac(p),
    }
}
