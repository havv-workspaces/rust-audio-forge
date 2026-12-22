use crate::source::{self, Info};
use crate::{AudioError, MAX_DURATION_SEC};
use std::io::{Read, SeekFrom};
use symphonia::core::codecs::CODEC_TYPE_NULL;
use symphonia::core::errors::Error;
use symphonia::core::formats::{FormatOptions, FormatReader, Track};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// The demuxer for a file, and what is known about its audio track.
pub(crate) struct Opened {
    pub format: Box<dyn FormatReader>,
    pub track: Track,
    pub info: Info,
}

/// Reads the container headers only; no audio is decoded.
pub fn probe(src: Box<dyn MediaSource>) -> Result<Info, AudioError> {
    open(src).map(|o| o.info)
}

pub(crate) fn open(mut src: Box<dyn MediaSource>) -> Result<Opened, AudioError> {
    let container = container(src.as_mut())?;
    let fragmented = matches!(container, "mp4" | "m4a") && is_fragmented(src.as_mut())?;
    let last_granule = match container {
        "ogg" => last_granule(src.as_mut())?,
        _ => None,
    };

    let stream = MediaSourceStream::new(src, Default::default());
    let format = symphonia::default::get_probe()
        .format(
            &Hint::new(),
            stream,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| match e {
            Error::Unsupported(_) => AudioError::Unsupported,
            _ => AudioError::Corrupt,
        })?
        .format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL && t.codec_params.sample_rate.is_some())
        .ok_or(AudioError::NoAudio)?
        .clone();
    let mut info = source::info(container, &track.codec_params);
    if fragmented {
        // the header holds only what was known when recording started; decoding counts the rest
        info.duration_sec = None;
    }
    if let (Some(granule), Some(pre_skip)) = (last_granule, opus_pre_skip(&info)) {
        // Opus positions count 48 kHz samples, pre-skip included; what follows the last is padding
        info.duration_sec = Some(granule.saturating_sub(pre_skip) as f64 / 48_000.0);
    }
    if info.duration_sec.is_some_and(|d| d > MAX_DURATION_SEC) {
        return Err(AudioError::TooLong);
    }
    Ok(Opened {
        format,
        track,
        info,
    })
}

/// The container by its magic bytes, looking past a leading ID3v2 tag (FLAC and AAC carry one too).
fn container(src: &mut dyn MediaSource) -> Result<&'static str, AudioError> {
    let head = read_at(src, 0)?;
    let found = if let [b'I', b'D', b'3', _, _, _, a, b, c, d, ..] = head[..] {
        // syncsafe integer: 7 bits per byte
        let size = [a, b, c, d]
            .iter()
            .fold(0u64, |n, &x| (n << 7) | u64::from(x & 0x7f));
        Some(source::sniff(&read_at(src, 10 + size)?).unwrap_or("mp3"))
    } else {
        source::sniff(&head)
    };
    src.seek(SeekFrom::Start(0))
        .map_err(|_| AudioError::Corrupt)?;
    found.ok_or(AudioError::UnknownFormat)
}

fn read_at(src: &mut dyn MediaSource, at: u64) -> Result<Vec<u8>, AudioError> {
    src.seek(SeekFrom::Start(at))
        .map_err(|_| AudioError::Corrupt)?;
    let mut head = Vec::with_capacity(64);
    src.take(64)
        .read_to_end(&mut head)
        .map_err(|_| AudioError::Corrupt)?;
    Ok(head)
}

fn opus_pre_skip(info: &Info) -> Option<u64> {
    match info.codec_private.as_deref()? {
        [
            b'O',
            b'p',
            b'u',
            b's',
            b'H',
            b'e',
            b'a',
            b'd',
            _,
            _,
            a,
            b,
            ..,
        ] => Some(u64::from(u16::from_le_bytes([*a, *b]))),
        _ => None,
    }
}

/// The position on the last Ogg page, found in the file's final 64 KiB. Leaves the source at 0.
fn last_granule(src: &mut dyn MediaSource) -> Result<Option<u64>, AudioError> {
    // the largest page there can be
    const TAIL: u64 = 65_307;
    let len = src.byte_len().unwrap_or(0);
    let mut tail = Vec::new();
    src.seek(SeekFrom::Start(len.saturating_sub(TAIL)))
        .map_err(|_| AudioError::Corrupt)?;
    src.take(TAIL)
        .read_to_end(&mut tail)
        .map_err(|_| AudioError::Corrupt)?;
    src.seek(SeekFrom::Start(0))
        .map_err(|_| AudioError::Corrupt)?;
    let page = (0..tail.len()).rev().find_map(|at| {
        match tail.get(at..at + 14)? {
            // capture pattern, version 0, header type, then the position
            [b'O', b'g', b'g', b'S', 0, _, g @ ..] => <[u8; 8]>::try_from(g).ok(),
            _ => None,
        }
    });
    // all ones marks a page on which no packet ends
    Ok(page.map(u64::from_le_bytes).filter(|&g| g != u64::MAX))
}

/// True when the mp4's `moov` has an `mvex` box. Walks box headers only, and leaves the source at 0.
fn is_fragmented(src: &mut dyn MediaSource) -> Result<bool, AudioError> {
    let (mut at, mut end, mut found) = (0u64, u64::MAX, false);
    // a bound on the number of boxes, for files made of empty ones
    for _ in 0..1024 {
        if at >= end {
            break;
        }
        let head = read_at(src, at)?;
        let [a, b, c, d, n0, n1, n2, n3, ref rest @ ..] = head[..] else {
            break;
        };
        let (size, header) = match u32::from_be_bytes([a, b, c, d]) {
            1 => match rest {
                [e, f, g, h, i, j, k, l, ..] => {
                    (u64::from_be_bytes([*e, *f, *g, *h, *i, *j, *k, *l]), 16)
                }
                _ => break,
            },
            n => (u64::from(n), 8),
        };
        match &[n0, n1, n2, n3] {
            // step into moov
            b"moov" if size >= header => {
                end = at.saturating_add(size);
                at = at.saturating_add(header);
                continue;
            }
            b"mvex" => {
                found = true;
                break;
            }
            _ => {}
        }
        if size < header {
            break;
        }
        at = at.saturating_add(size);
    }
    src.seek(SeekFrom::Start(0))
        .map_err(|_| AudioError::Corrupt)?;
    Ok(found)
}
