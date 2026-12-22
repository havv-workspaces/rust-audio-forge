mod fixtures;

use audio_forge_core::{AudioError, Info, probe};
use fixtures::{aac_mp4, flac, fragmented_aac_mp4, id3, video_only_mp4, wav, wav_header};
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

#[test]
fn aac_in_mp4_reports_its_channels() {
    // AudioSpecificConfig: AAC-LC, 44.1 kHz, stereo
    let i = run(aac_mp4([0x12, 0x10], 44_100)).unwrap();
    assert_eq!((i.container.as_str(), i.codec.as_str()), ("m4a", "aac"));
    assert_eq!((i.channels, i.duration_sec), (2, Some(1.0)));
}

#[test]
fn unknown_mp4_duration_is_none() {
    // fragmented mp4 writes 0; "unknown" is all ones
    for d in [0, u32::MAX] {
        assert_eq!(
            run(aac_mp4([0x12, 0x10], d)).unwrap().duration_sec,
            None,
            "{d}"
        );
    }
}

#[test]
fn wav_written_to_a_pipe_has_unknown_duration() {
    let mut v = wav_header(44_100, 2, u32::MAX - 36);
    v[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
    v.extend_from_slice(&[0; 4096]);
    assert_eq!(run(v).unwrap().duration_sec, None);
}

#[test]
fn unsupported_wav_codec_is_unsupported_not_corrupt() {
    let mut v = wav(44_100, 1, 0.1);
    v[20..22].copy_from_slice(&0x0055u16.to_le_bytes()); // MP3 inside WAV
    assert_eq!(run(v).unwrap_err(), AudioError::Unsupported);
}

#[test]
fn id3_tag_does_not_hide_the_container() {
    let i = run([id3(100), flac()].concat()).unwrap();
    assert_eq!((i.container.as_str(), i.codec.as_str()), ("flac", "flac"));
}

#[test]
fn fragmented_mp4_duration_is_unknown() {
    // the header's duration covers only what was known when it was written
    let i = run(fragmented_aac_mp4(1402)).unwrap();
    assert_eq!((i.codec.as_str(), i.duration_sec), ("aac", None));
}
