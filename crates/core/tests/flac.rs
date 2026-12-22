// helpers outside `#[test]` functions are not covered by the in-tests allowance
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

mod fixtures;

use audio_forge_core::{AudioError, Bits, Encoder, Source, flac};
use fixtures::crc;
use md5::{Digest, Md5};
use std::io::Cursor;

fn encode(mut e: Box<dyn Encoder>, pcm: &[f32]) -> Vec<u8> {
    let mut body = Vec::new();
    for chunk in pcm.chunks(1234) {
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
    assert!(!s.damaged());
    out
}

/// Integers in the range of `bits`, mixed enough that both channels differ.
fn samples(bits: u32, len: usize) -> Vec<i32> {
    let max = (1 << (bits - 1)) - 1;
    (0..len)
        .map(|i| match i % 97 {
            0 => max,
            1 => -max - 1,
            n => ((i as i64 * 7919 + n as i64) % 2001 - 1000) as i32 * (max / 2000),
        })
        .collect()
}

#[test]
fn flac_roundtrip_is_sample_exact_and_streaminfo_matches() {
    for (bits, depth) in [(Bits::I16, 16u32), (Bits::I24, 24)] {
        for channels in [1u16, 2] {
            // whole blocks, a short last block, a last block of one frame, one short block
            for frames in [8192usize, 10_000, 4097, 5] {
                let ints = samples(depth, frames * usize::from(channels));
                let scale = (1u32 << (depth - 1)) as f32;
                let pcm: Vec<f32> = ints.iter().map(|&v| v as f32 / scale).collect();
                let file = encode(flac(44_100, channels, bits).unwrap(), &pcm);
                let case = format!("{depth} bit x{channels}, {frames} frames");

                // STREAMINFO body starts at byte 8
                assert_eq!(&file[..4], b"fLaC", "{case}");
                let packed = u64::from_be_bytes(file[18..26].try_into().unwrap());
                assert_eq!(packed >> 44, 44_100, "{case}");
                assert_eq!(packed & 0xf_ffff_ffff, frames as u64, "{case}");
                let mut md5 = Md5::new();
                for v in &ints {
                    md5.update(&v.to_le_bytes()[..depth as usize / 8]);
                }
                assert_eq!(file[26..42], md5.finalize()[..], "{case}");

                assert_eq!(decode(file), pcm, "{case}");
            }
        }
    }
}

#[test]
fn flac_clamps_and_refuses_bad_parameters() {
    let file = encode(flac(48_000, 1, Bits::I16).unwrap(), &[2.0, -2.0, f32::NAN]);
    assert_eq!(decode(file), [32_767.0 / 32_768.0, -1.0, 0.0]);
    for (rate, channels, bits) in [
        (0, 1, Bits::I16),
        (48_000, 3, Bits::I16),
        (48_000, 1, Bits::F32),
        // past the highest rate FLAC players are expected to take
        (192_001, 1, Bits::I16),
    ] {
        assert_eq!(
            flac(rate, channels, bits).err(),
            Some(AudioError::BadOptions)
        );
    }
}

#[test]
fn hi_res_rates_above_96_khz_are_kept() {
    let ints = samples(24, 5000 * 2);
    let pcm: Vec<f32> = ints.iter().map(|&v| v as f32 / 8_388_608.0).collect();
    // the two rates with a frame header code, and one without
    for (rate, code) in [(176_400, 0b0010), (192_000, 0b0011), (128_000, 0b0000)] {
        let file = encode(flac(rate, 2, Bits::I24).unwrap(), &pcm);
        let packed = u64::from_be_bytes(file[18..26].try_into().unwrap());
        assert_eq!(packed >> 44, u64::from(rate));
        assert_eq!(file[42 + 2] & 0x0f, code, "{rate}");
        let s = Source::open(Box::new(Cursor::new(file.clone()))).unwrap();
        assert_eq!(s.info().sample_rate, rate);
        assert_eq!(decode(file), pcm, "{rate}");

        // one frame: its trailing CRC-16 must cover the rewritten header
        let one = encode(flac(rate, 2, Bits::I24).unwrap(), &pcm[..2000]);
        assert_eq!(crc(&one[42..], 0x8005, 16), 0, "{rate}");
    }
}

#[test]
fn a_flac_without_samples_is_encode_failed() {
    let e = flac(48_000, 1, Bits::I16).unwrap();
    assert_eq!(e.finish().err(), Some(AudioError::EncodeFailed));
}
