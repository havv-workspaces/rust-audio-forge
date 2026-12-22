use crate::source::{self, Info};
use crate::{AudioError, MAX_DURATION_SEC};
use std::io::{Read, Seek, SeekFrom};
use symphonia::core::codecs::CODEC_TYPE_NULL;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// Reads the container headers only; no audio is decoded.
pub fn probe(mut src: Box<dyn MediaSource>) -> Result<Info, AudioError> {
    let mut head = Vec::with_capacity(64);
    (&mut src)
        .take(64)
        .read_to_end(&mut head)
        .map_err(|_| AudioError::Corrupt)?;
    let container = source::sniff(&head).ok_or(AudioError::UnknownFormat)?;
    src.seek(SeekFrom::Start(0))
        .map_err(|_| AudioError::Corrupt)?;

    let stream = MediaSourceStream::new(src, Default::default());
    let format = symphonia::default::get_probe()
        .format(
            &Hint::new(),
            stream,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|_| AudioError::Corrupt)?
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
