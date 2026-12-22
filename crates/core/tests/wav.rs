// helpers outside `#[test]` functions are not covered by the in-tests allowance
#![allow(clippy::unwrap_used)]

use audio_forge_core::{AudioError, Bits, Encoder, Source, wav};
use std::io::Cursor;

fn encode(mut e: Box<dyn Encoder>, pcm: &[f32]) -> Vec<u8> {
    let mut body = Vec::new();
    for chunk in pcm.chunks(1000) {
        body.extend(e.push(chunk).unwrap());
    }
    let ends = e.finish().unwrap();
    [ends.header, body, ends.tail].concat()
}

fn decode(bytes: Vec<u8>) -> Vec<f32> {
    let mut s = Source::open(Box::new(Cursor::new(bytes))).unwrap();
    let mut out = Vec::new();
    while let Some(chunk) = s.next_pcm().unwrap() {
        out.extend(chunk);
    }
    out
}

/// Values every depth can hold exactly, including both ends of the range.
fn samples(steps: f32) -> Vec<f32> {
    let mut v: Vec<f32> = (0..6000)
        .map(|i| ((i * 37 % 4001) as f32 - 2000.0) / steps)
        .collect();
    v.extend([-1.0, (steps - 1.0) / steps, 0.0, 0.0]);
    v
}

#[test]
fn wav_roundtrip_16_24_f32_is_sample_exact() {
    for (bits, steps) in [
        (Bits::I16, 32_768.0),
        (Bits::I24, 8_388_608.0),
        (Bits::F32, 32_768.0),
    ] {
        for channels in [1, 2] {
            let pcm = samples(steps);
            let file = encode(wav(48_000, channels, bits).unwrap(), &pcm);
            assert_eq!(decode(file), pcm, "{bits:?} x{channels}");
        }
    }
}

#[test]
fn odd_24_bit_data_is_padded() {
    let file = encode(wav(8_000, 1, Bits::I24).unwrap(), &[0.5]);
    assert_eq!(file.len(), 44 + 4);
    assert_eq!(file[4..8], 40u32.to_le_bytes());
    assert_eq!(file[40..44], 3u32.to_le_bytes());
}

#[test]
fn over_full_scale_is_clamped() {
    let pcm = [2.0, -2.0, f32::NAN, 0.25];
    for (bits, max) in [
        (Bits::I16, 32_767.0 / 32_768.0),
        (Bits::I24, 8_388_607.0 / 8_388_608.0),
        (Bits::F32, 1.0),
    ] {
        let file = encode(wav(48_000, 2, bits).unwrap(), &pcm);
        assert_eq!(decode(file), [max, -1.0, 0.0, 0.25], "{bits:?}");
    }
}

#[test]
fn bad_wav_parameters_are_bad_options() {
    for (rate, channels) in [(0, 2), (48_000, 0), (48_000, 3)] {
        assert_eq!(
            wav(rate, channels, Bits::I16).err(),
            Some(AudioError::BadOptions)
        );
    }
}
