use crate::source::{self, Info};
use crate::{AudioError, MAX_DURATION_SEC};
use std::io::{Read, SeekFrom};
use symphonia::core::codecs::CODEC_TYPE_NULL;
use symphonia::core::errors::Error;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// Reads the container headers only; no audio is decoded.
pub fn probe(mut src: Box<dyn MediaSource>) -> Result<Info, AudioError> {
    let container = container(src.as_mut())?;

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
        .ok_or(AudioError::NoAudio)?;
    let info = source::info(container, &track.codec_params);
    if info.duration_sec.is_some_and(|d| d > MAX_DURATION_SEC) {
        return Err(AudioError::TooLong);
    }
    Ok(info)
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
