mod fixtures;

use audio_forge_core::{AudioError, Info, probe};
use fixtures::{video_only_mp4, wav, wav_header};
use std::io::Cursor;

fn run(bytes: Vec<u8>) -> Result<Info, AudioError> {
    probe(Box::new(Cursor::new(bytes)))
}

#[test]
fn probes_wav() {
    let i = run(wav(44_100, 2, 1.0)).unwrap();
    assert_eq!((i.container.as_str(), i.codec.as_str()), ("wav", "pcm"));
    assert_eq!((i.sample_rate, i.channels, i.external), (44_100, 2, false));
    assert!((i.duration_sec.unwrap() - 1.0).abs() < 0.01);
}

#[test]
fn rejects_text_as_unknown_format() {
    let text = b"just some notes, not audio at all\n".repeat(100);
    assert_eq!(run(text).unwrap_err(), AudioError::UnknownFormat);
}

#[test]
fn rejects_empty_as_unknown_format() {
    assert_eq!(run(Vec::new()).unwrap_err(), AudioError::UnknownFormat);
}

#[test]
fn truncated_wav_header_is_corrupt() {
    let mut v = wav(44_100, 2, 0.1);
    v.truncate(20);
    assert_eq!(run(v).unwrap_err(), AudioError::Corrupt);
}

#[test]
fn truncated_mp4_is_corrupt() {
    let mut v = video_only_mp4();
    v.truncate(100);
    assert_eq!(run(v).unwrap_err(), AudioError::Corrupt);
}

#[test]
fn video_without_audio_is_no_audio() {
    assert_eq!(run(video_only_mp4()).unwrap_err(), AudioError::NoAudio);
}

#[test]
fn over_three_hours_is_too_long() {
    let bytes = 10_801 * 8_000 * 2;
    assert_eq!(
        run(wav_header(8_000, 1, bytes)).unwrap_err(),
        AudioError::TooLong
    );
}

#[test]
fn error_codes_match_the_web_app() {
    use AudioError::*;
    let all = [
        UnknownFormat,
        Unsupported,
        Corrupt,
        NoAudio,
        BadOptions,
        TooLong,
        EncodeFailed,
    ];
    assert_eq!(
        all.map(|e| e.code()),
        [
            "unknown_format",
            "unsupported",
            "corrupt",
            "no_audio",
            "bad_options",
            "too_long",
            "encode_failed"
        ]
    );
}
