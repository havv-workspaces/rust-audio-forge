mod fixtures;

use audio_forge_core::{AudioError, Source};
use fixtures::{aac_mp4, flac, mp3_bad, mp3_frame, wav, wav_header};
use std::io::Cursor;

fn open(bytes: Vec<u8>) -> Result<Source, AudioError> {
    Source::open(Box::new(Cursor::new(bytes)))
}

/// Decodes to the end; the number of frames, or the first error.
fn frames(bytes: Vec<u8>) -> Result<usize, AudioError> {
    let mut s = open(bytes)?;
    let channels = usize::from(s.info().channels);
    let mut n = 0;
    while let Some(chunk) = s.next_pcm()? {
        n += chunk.len() / channels;
    }
    Ok(n)
}

#[test]
fn decodes_a_whole_wav_in_chunks() {
    let mut s = open(wav(44_100, 2, 1.0)).unwrap();
    assert_eq!((s.info().sample_rate, s.info().channels), (44_100, 2));
    let first = s.next_pcm().unwrap().unwrap();
    assert!(first.len() < 44_100 * 2, "not streamed: {}", first.len());
    assert_eq!(frames(wav(44_100, 2, 1.0)).unwrap(), 44_100);
}

#[test]
fn decodes_flac() {
    assert_eq!(frames(flac()).unwrap(), 4096);
}

#[test]
fn decoded_past_three_hours_is_too_long() {
    // a WAV written to a pipe declares no length, so only decoding can tell
    let mut v = wav_header(100, 1, u32::MAX);
    v.resize(v.len() + 10_801 * 100 * 2, 0);
    assert_eq!(frames(v).unwrap_err(), AudioError::TooLong);
}

#[test]
fn rate_change_is_unsupported() {
    let mut v = mp3_frame(44_100, 2).repeat(6);
    v.extend(mp3_frame(48_000, 2).repeat(20));
    assert_eq!(frames(v).unwrap_err(), AudioError::Unsupported);
}

#[test]
fn channel_change_is_unsupported() {
    let mut v = mp3_frame(44_100, 2).repeat(6);
    v.extend(mp3_frame(44_100, 1).repeat(20));
    assert_eq!(frames(v).unwrap_err(), AudioError::Unsupported);
}

#[test]
fn bad_middle_packets_are_skipped_then_corrupt_after_64_in_a_row() {
    let good = mp3_frame(44_100, 2);
    let file = |bad: usize| [good.repeat(4), mp3_bad().repeat(bad), good.repeat(4)].concat();
    assert_eq!(frames(file(10)).unwrap(), 8 * 1152);
    assert_eq!(frames(file(64)).unwrap(), 8 * 1152);
    assert_eq!(frames(file(65)).unwrap_err(), AudioError::Corrupt);
}

#[test]
fn nothing_but_bad_packets_is_corrupt() {
    assert_eq!(
        frames(mp3_bad().repeat(5)).unwrap_err(),
        AudioError::Corrupt
    );
}

#[test]
fn he_aac_is_left_to_the_browser() {
    // AudioSpecificConfig with object type 5 (SBR)
    let file = aac_mp4([0x2b, 0x92], 44_100);
    assert_eq!(open(file).err(), Some(AudioError::Unsupported));
}
