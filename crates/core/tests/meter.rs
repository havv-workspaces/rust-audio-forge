// helpers outside `#[test]` functions are not covered by the in-tests allowance
#![allow(clippy::unwrap_used)]

use audio_forge_core::{AudioError, Loudness, Meter, normalise_gain_db};

fn measure(pcm: &[f32]) -> Loudness {
    let mut m = Meter::new(48_000, 2).unwrap();
    for chunk in pcm.chunks(9600) {
        m.push(chunk).unwrap();
    }
    m.finish()
}

/// A 997 Hz stereo sine; at amplitude 0.1 it reads -20 LUFS.
fn tone(amplitude: f32, frames: usize) -> Vec<f32> {
    (0..frames)
        .flat_map(|i| {
            let s = amplitude * (i as f32 * 997.0 / 48_000.0 * std::f32::consts::TAU).sin();
            [s, s]
        })
        .collect()
}

#[test]
fn normalising_a_quiet_sine_reaches_the_target() {
    let pcm = tone(0.1, 3 * 48_000);
    let l = measure(&pcm);
    assert_eq!(l.frames, 3 * 48_000);
    assert!((l.lufs.unwrap() + 20.0).abs() < 0.5, "{:?}", l.lufs);
    assert!((l.peak - 0.1).abs() < 0.001);
    let (gain, capped) = normalise_gain_db(&l, -14.0);
    assert!(!capped);
    let k = 10f32.powf(gain as f32 / 20.0);
    let louder: Vec<f32> = pcm.iter().map(|s| s * k).collect();
    assert!((measure(&louder).lufs.unwrap() + 14.0).abs() < 0.5);
}

#[test]
fn gain_is_capped_at_minus_one_dbfs() {
    // a click raises the peak without raising the loudness much
    let mut pcm = tone(0.1, 48_000);
    pcm[100] = 0.5;
    let (gain, capped) = normalise_gain_db(&measure(&pcm), -14.0);
    assert!(capped);
    assert!((0.5 * 10f64.powf(gain / 20.0) - 10f64.powf(-1.0 / 20.0)).abs() < 1e-3);
}

#[test]
fn silence_gain_is_zero() {
    for pcm in [vec![0.0; 96_000], Vec::new(), tone(0.5, 4800)] {
        let l = measure(&pcm);
        assert_eq!(l.lufs, None);
        assert_eq!(normalise_gain_db(&l, -14.0), (0.0, false));
    }
}

#[test]
fn meter_refuses_bad_shapes() {
    for (rate, channels) in [(0, 2), (48_000, 0), (48_000, 3)] {
        assert_eq!(
            Meter::new(rate, channels).err(),
            Some(AudioError::BadOptions)
        );
    }
}

#[test]
fn an_infinite_sample_does_not_make_the_gain_infinite() {
    let mut pcm = tone(0.1, 3 * 48_000);
    pcm.push(f32::INFINITY);
    pcm.push(0.0);
    let l = measure(&pcm);
    assert!((l.peak - 0.1).abs() < 0.001, "{}", l.peak);
    assert!(normalise_gain_db(&l, -14.0).0.is_finite());
}
