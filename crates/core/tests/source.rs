// helpers outside `#[test]` functions are not covered by the in-tests allowance
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

mod fixtures;

use audio_forge_core::{AudioError, OggOpus, Source};
use fixtures::{aac_mp4, flac, mp3_bad, mp3_frame, opus_mp4, shift_ogg_granules, wav, wav_header};
use std::io::Cursor;
use symphonia::core::io::MediaSource;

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
    // AudioSpecificConfig with object type 5 (SBR); the fixture holds no samples
    let file = aac_mp4([0x2b, 0x92], 44_100);
    let info = audio_forge_core::probe(Box::new(Cursor::new(file.clone()))).unwrap();
    assert!(info.external);
    assert_eq!(info.codec_private, Some(vec![0x2b, 0x92]));
    assert_eq!(open(file).err(), Some(AudioError::NoAudio));
}

#[test]
fn a_variable_bitrate_mp3_without_a_tag_is_not_cut_short() {
    // loud frames first, so a length estimated from the start is far too low
    let mut loud = vec![0xff, 0xfb, 0xe0, 0x00];
    loud.resize(144 * 320_000 / 44_100, 0);
    let file = [loud.repeat(20), mp3_frame(44_100, 2).repeat(200)].concat();
    assert_eq!(frames(file).unwrap(), 220 * 1152);
}

#[test]
fn a_file_with_no_samples_is_no_audio() {
    assert_eq!(
        open(wav_header(44_100, 2, 0)).err(),
        Some(AudioError::NoAudio)
    );
}

#[test]
fn skipped_packets_mark_the_file_as_damaged() {
    let good = mp3_frame(44_100, 2);
    for (bad, damaged) in [(0, false), (3, true)] {
        let mut s = open([good.repeat(4), mp3_bad().repeat(bad), good.repeat(4)].concat()).unwrap();
        while s.next_pcm().unwrap().is_some() {}
        assert_eq!(s.damaged(), damaged, "{bad} bad packets");
    }
}

/// A file that stops being readable part way, as when it is moved during a conversion.
struct Failing(Cursor<Vec<u8>>);

impl std::io::Read for Failing {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.0.position() >= 100_000 {
            return Err(std::io::Error::other("read failed"));
        }
        self.0.read(buf)
    }
}

impl std::io::Seek for Failing {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        self.0.seek(to)
    }
}

impl MediaSource for Failing {
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        Some(self.0.get_ref().len() as u64)
    }
}

#[test]
fn a_failed_read_is_not_taken_for_the_end() {
    let file = Failing(Cursor::new(wav(44_100, 2, 2.0)));
    let mut s = Source::open(Box::new(file)).unwrap();
    let end = loop {
        match s.next_pcm() {
            Ok(Some(_)) => {}
            other => break other.map(|_| ()),
        }
    };
    assert_eq!(end, Err(AudioError::Corrupt));
}

/// An Ogg Opus file of `packets` 20 ms packets holding `audio` samples; the bytes are not real Opus.
fn opus(packets: u8, audio: u64) -> Vec<u8> {
    let mut m = OggOpus::new(2, 312, 48_000);
    let mut out = Vec::new();
    for n in 0..packets {
        // 0xfc: CELT 20 ms stereo, one frame
        out.extend(m.push(&[0xfc, n, n], 960).unwrap());
    }
    out.extend(m.finish(audio).unwrap());
    out
}

#[test]
fn a_browser_codec_hands_out_its_packets_and_setup_data() {
    let mut s = open(opus(60, 57_000)).unwrap();
    assert!(s.info().external);
    let setup = s.info().codec_private.clone().unwrap();
    assert!(setup.starts_with(b"OpusHead"));
    assert_eq!(s.next_pcm().err(), Some(AudioError::Unsupported));
    let mut packets = Vec::new();
    while let Some(p) = s.next_packet().unwrap() {
        packets.push(p);
    }
    let expected: Vec<Vec<u8>> = (0..60).map(|n| vec![0xfc, n, n]).collect();
    assert_eq!(packets, expected);
}

#[test]
fn an_opus_file_reports_the_length_without_pre_skip_and_padding() {
    let s = open(opus(60, 57_000)).unwrap();
    let length = s.info().duration_sec.unwrap();
    assert!((length - 57_000.0 / 48_000.0).abs() < 1e-4, "{length}");
}

#[test]
fn a_decodable_file_has_no_packets_to_hand_out() {
    let mut s = open(wav(8000, 1, 0.1)).unwrap();
    assert_eq!(s.next_packet().err(), Some(AudioError::Unsupported));
    assert_eq!(s.info().codec_private, None);
}

#[test]
fn the_opus_setup_of_an_mp4_is_an_opus_head() {
    let info = audio_forge_core::probe(Box::new(Cursor::new(opus_mp4(3840)))).unwrap();
    let head = info.codec_private.unwrap();
    assert!(head.starts_with(b"OpusHead"));
    assert_eq!((info.channels, head[9]), (2, 2));
    // little-endian, as an OpusHead is
    assert_eq!(head[10..12], 3840u16.to_le_bytes());
    assert_eq!(head[12..16], 48_000u32.to_le_bytes());
}

#[test]
fn a_capture_that_starts_mid_stream_has_its_own_length() {
    let mut file = opus(120, 115_000);
    let whole = open(file.clone()).unwrap().info().duration_sec.unwrap();
    // as if the stream had been running for four hours
    shift_ogg_granules(&mut file, |g| g + 4 * 3600 * 48_000);
    let length = open(file).unwrap().info().duration_sec.unwrap();
    assert!((length - whole).abs() < 1e-4, "{length} != {whole}");
}

#[test]
fn a_file_that_ends_with_another_stream_has_no_exact_length() {
    // as `cat long.opus other.ogg`: the last page says nothing about the Opus track
    let mut other = opus(2, 1000);
    for at in 0..other.len() - 4 {
        if other[at..].starts_with(b"OggS") {
            other[at + 14] ^= 0xff;
        }
    }
    shift_ogg_granules(&mut other, |g| g);
    let file = [opus(120, 115_000), other].concat();
    assert_eq!(open(file).unwrap().info().duration_sec, None);
}

#[test]
fn skipped_frames_of_another_shape_mark_the_file_as_damaged() {
    let good = mp3_frame(44_100, 2);
    let odd = mp3_frame(48_000, 2);
    // one stray frame in the middle, and a tail too short to count as a format change
    for file in [
        [good.repeat(4), odd.clone(), good.repeat(4)].concat(),
        [good.repeat(8), odd.repeat(3)].concat(),
    ] {
        let mut s = open(file).unwrap();
        let mut samples = 0;
        while let Some(chunk) = s.next_pcm().unwrap() {
            samples += chunk.len();
        }
        assert_eq!(samples, 8 * 1152 * 2);
        assert!(s.damaged());
    }
}
