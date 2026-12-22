// helpers outside `#[test]` functions are not covered by the in-tests allowance
#![allow(clippy::unwrap_used)]

use audio_forge_core::{AudioError, ProcessOptions, Processor};
use proptest::prelude::*;

fn run(rate: u32, channels: u16, o: ProcessOptions, pcm: &[f32], chunk: usize) -> Vec<f32> {
    let mut p = Processor::new(rate, channels, o).unwrap();
    let mut out = Vec::new();
    for c in pcm.chunks(chunk * usize::from(channels)) {
        out.extend(p.push(c).unwrap());
    }
    out.extend(p.finish().unwrap());
    out
}

fn ramp(frames: usize) -> Vec<f32> {
    (0..frames).map(|i| i as f32 / 100_000.0).collect()
}

fn sine(rate: u32, hz: f64, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|i| ((i as f64 * hz / f64::from(rate)) * std::f64::consts::TAU).sin() as f32)
        .collect()
}

#[test]
fn no_options_passes_samples_through() {
    let pcm = ramp(5000);
    assert_eq!(run(8000, 1, ProcessOptions::default(), &pcm, 700), pcm);
}

#[test]
fn trim_keeps_exactly_start_to_end() {
    let o = ProcessOptions {
        trim_start: 0.25,
        trim_end: Some(0.75),
        ..Default::default()
    };
    let pcm = ramp(8000);
    assert_eq!(run(8000, 1, o, &pcm, 333), pcm[2000..6000]);
}

#[test]
fn trim_start_past_end_is_bad_options() {
    let o = ProcessOptions {
        trim_start: 2.0,
        ..Default::default()
    };
    let mut p = Processor::new(8000, 1, o).unwrap();
    assert!(p.push(&ramp(8000)).unwrap().is_empty());
    assert_eq!(p.finish().err(), Some(AudioError::BadOptions));
}

#[test]
fn stereo_to_mono_is_the_average_and_mono_to_stereo_duplicates() {
    let to = |n| ProcessOptions {
        channels: Some(n),
        ..Default::default()
    };
    assert_eq!(
        run(8000, 2, to(1), &[0.5, 0.25, -1.0, 0.0], 1),
        [0.375, -0.5]
    );
    assert_eq!(
        run(8000, 1, to(2), &[0.5, -0.25], 1),
        [0.5, 0.5, -0.25, -0.25]
    );
}

#[test]
fn surround_is_folded_down_to_stereo() {
    // FL FR FC LFE BL BR: the centre reaches both sides, the LFE neither
    let out = run(
        48_000,
        6,
        ProcessOptions::default(),
        &[0.0, 0.0, 0.5, 0.9, 0.0, 0.0],
        1,
    );
    assert_eq!(out.len(), 2);
    assert_eq!(out[0], out[1]);
    assert!(out[0] > 0.1 && out[0] < 0.5, "{out:?}");
    assert_eq!(
        Processor::new(48_000, 6, ProcessOptions::default())
            .unwrap()
            .out_channels(),
        2
    );
}

#[test]
fn resampling_keeps_length_and_pitch() {
    let o = ProcessOptions {
        sample_rate: Some(48_000),
        ..Default::default()
    };
    let out = run(44_100, 1, o, &sine(44_100, 1000.0, 44_100), 4096);
    assert!(out.len().abs_diff(48_000) <= 1, "{}", out.len());
    let crossings = out
        .windows(2)
        .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
        .count();
    assert!(crossings.abs_diff(2000) <= 2, "{crossings}");
    // no leading silence from the filter
    assert!(out[..48].iter().any(|s| s.abs() > 0.9));
}

#[test]
fn fades_start_and_end_at_zero() {
    let o = ProcessOptions {
        fade_in: 0.25,
        fade_out: 0.25,
        total_out_frames: Some(8000),
        ..Default::default()
    };
    let out = run(8000, 1, o, &vec![0.5; 8000], 512);
    assert_eq!((out[0], out[7999]), (0.0, 0.0));
    assert_eq!(out[4000], 0.5);
    assert!((out[1000] - 0.25).abs() < 0.01);
}

#[test]
fn a_fade_longer_than_the_file_still_produces_it() {
    let o = ProcessOptions {
        fade_out: 10.0,
        total_out_frames: Some(100),
        ..Default::default()
    };
    let out = run(8000, 1, o, &vec![0.5; 100], 7);
    assert_eq!(out.len(), 100);
    assert_eq!(out[99], 0.0);
}

#[test]
fn gain_is_applied() {
    let o = ProcessOptions {
        gain_db: 20.0,
        ..Default::default()
    };
    let out = run(8000, 1, o, &[0.01], 1);
    assert!((out[0] - 0.1).abs() < 1e-6);
}

#[test]
fn options_out_of_range_are_bad_options() {
    let d = ProcessOptions::default;
    let bad = [
        ProcessOptions {
            fade_out: 1.0,
            ..d()
        },
        ProcessOptions {
            sample_rate: Some(7999),
            ..d()
        },
        ProcessOptions {
            sample_rate: Some(192_001),
            ..d()
        },
        ProcessOptions {
            channels: Some(0),
            ..d()
        },
        ProcessOptions {
            channels: Some(3),
            ..d()
        },
        ProcessOptions {
            trim_start: -1.0,
            ..d()
        },
        ProcessOptions {
            trim_start: f64::NAN,
            ..d()
        },
        ProcessOptions {
            trim_start: 2.0,
            trim_end: Some(1.0),
            ..d()
        },
        ProcessOptions {
            fade_in: -0.5,
            ..d()
        },
        ProcessOptions {
            gain_db: f64::INFINITY,
            ..d()
        },
    ];
    for o in bad {
        let text = format!("{o:?}");
        assert_eq!(
            Processor::new(44_100, 2, o).err(),
            Some(AudioError::BadOptions),
            "{text}"
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]
    #[test]
    fn chunked_pushes_match_one_push(chunk in 1usize..3000, to in prop_oneof![Just(None), Just(Some(48_000u32)), Just(Some(22_050u32))]) {
        let o = || ProcessOptions { sample_rate: to, trim_start: 0.01, fade_in: 0.02, ..Default::default() };
        let pcm = sine(44_100, 440.0, 2 * 5000);
        prop_assert_eq!(run(44_100, 2, o(), &pcm, chunk), run(44_100, 2, o(), &pcm, 5000));
    }
}

#[test]
fn every_surround_channel_reaches_its_own_side() {
    // (channels, index, left is heard, right is heard), in the order of the WAV channel mask
    let cases = [
        (3, 2, true, true),
        (4, 2, true, false),
        (4, 3, false, true),
        (5, 2, true, true),
        (5, 3, true, false),
        (5, 4, false, true),
        (7, 4, true, true),
        (7, 5, true, false),
        (8, 6, true, false),
        (8, 7, false, true),
    ];
    for (channels, index, left, right) in cases {
        let mut frame = vec![0.0; usize::from(channels)];
        frame[index] = 1.0;
        let out = run(48_000, channels, ProcessOptions::default(), &frame, 1);
        assert_eq!(
            (out[0] > 0.0, out[1] > 0.0),
            (left, right),
            "{channels} channels, index {index}"
        );
    }
}

#[test]
fn resampling_from_an_absurd_rate_is_unsupported() {
    let o = ProcessOptions {
        sample_rate: Some(192_000),
        ..Default::default()
    };
    assert_eq!(Processor::new(1, 2, o).err(), Some(AudioError::Unsupported));
}

#[test]
fn non_finite_samples_become_silence() {
    let pcm = [f32::INFINITY, f32::NAN, f32::NEG_INFINITY, 0.5];
    assert_eq!(
        run(8000, 1, ProcessOptions::default(), &pcm, 2),
        [0.0, 0.0, 0.0, 0.5]
    );
}

#[test]
fn a_trim_that_resamples_to_nothing_is_bad_options() {
    let o = ProcessOptions {
        trim_end: Some(0.00001),
        sample_rate: Some(8_000),
        ..Default::default()
    };
    let mut p = Processor::new(192_000, 1, o).unwrap();
    assert!(p.push(&ramp(100)).unwrap().is_empty());
    assert_eq!(p.finish().err(), Some(AudioError::BadOptions));
}
