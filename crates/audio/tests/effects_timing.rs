//! Attack, hold and release timing of the dynamics effects (ADR-0071),
//! measured on level steps of constant (DC) signals at 48 kHz, so the
//! detectors read a steady level and only the time constants move the
//! gain:
//!
//! - compressor: the attenuation reaches `1 − 1/e` of a step at the
//!   attack time, and falls back to `1/e` of it at the time the release
//!   and attack stages in series give;
//! - gate: it opens on the first sample above the threshold, its gain
//!   rises with the attack time, it closes exactly the hold time after
//!   the level falls below the closing threshold, and its gain falls
//!   with the release time;
//! - expander: the gain rises with the attack time and falls within the
//!   release time plus the detector's;
//! - limiter: after a loud passage the gain recovers with the release
//!   time, late by at most the lookahead's averaging.

#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use openrecord_audio::effects::compressor::{Compressor, CompressorParams, Detector};
use openrecord_audio::effects::gate::{Gate, GateMode, GateParams};
use openrecord_audio::effects::limiter::{Limiter, LimiterParams};
use openrecord_audio::effects::{AudioBlockMut, Effect, ProcessSpec};

const RATE: f64 = 48_000.0;

fn mono() -> ProcessSpec {
    ProcessSpec {
        sample_rate: 48_000,
        channels: 1,
        max_frames: 480,
    }
}

/// Process one sample of value `x`.
fn step(effect: &mut dyn Effect, x: f32) -> f32 {
    let mut sample = [x];
    effect.process(&mut AudioBlockMut::new(&mut sample, 1).unwrap());
    sample[0]
}

/// Samples in `ms` milliseconds at 48 kHz.
fn samples(ms: f64) -> f64 {
    ms / 1000.0 * RATE
}

/// Index of the first value for which `done` holds.
fn first(values: &[f64], done: impl Fn(f64) -> bool) -> usize {
    values
        .iter()
        .position(|&v| done(v))
        .expect("the level was reached")
}

/// The time, in samples, at which two one-pole stages in series (time
/// constants `a` and `b`, in samples) fed a decaying step fall to `1/e`
/// of it: `(a·e^(−t/a) − b·e^(−t/b)) / (a − b) = 1/e`, by bisection.
fn series_decay_to_one_over_e(a: f64, b: f64) -> f64 {
    let level = |t: f64| (a * (-t / a).exp() - b * (-t / b).exp()) / (a - b);
    let target = (-1.0_f64).exp();
    let (mut low, mut high) = (0.0, 10.0 * (a + b));
    for _ in 0..200 {
        let mid = f64::midpoint(low, high);
        if level(mid) > target {
            low = mid;
        } else {
            high = mid;
        }
    }
    f64::midpoint(low, high)
}

#[test]
fn compressor_attack_and_release_follow_their_times() {
    let attack_ms = 5.0;
    let release_ms = 100.0;
    let mut compressor = Compressor::new(CompressorParams {
        detector: Detector::Peak,
        threshold_db: -20.0,
        ratio: 4.0,
        knee_db: 0.0,
        attack_ms: attack_ms as f32,
        release_ms: release_ms as f32,
        makeup_db: 0.0,
    });
    compressor.prepare(mono());
    // 0.5 s at -40 dBFS (below the threshold), 0.5 s at 0 dBFS, 1 s at
    // -40 dBFS again.
    let quiet = 0.01_f32;
    let half = (0.5 * RATE) as usize;
    for _ in 0..half {
        step(&mut compressor, quiet);
    }
    assert!(compressor.gain_reduction_db().abs() < 1e-12);
    let mut rising = Vec::new();
    for _ in 0..half {
        step(&mut compressor, 1.0);
        rising.push(compressor.gain_reduction_db());
    }
    // 0 dBFS is 20 dB over the threshold: 15 dB of attenuation at 4:1.
    let full = 15.0;
    let settled = *rising.last().unwrap();
    assert!((settled - full).abs() < 1e-6, "{settled}");
    let mut falling = Vec::new();
    for _ in 0..2 * half {
        step(&mut compressor, quiet);
        falling.push(compressor.gain_reduction_db());
    }
    // One pole on a step: `1 − a^(k+1)` of it after sample `k`.
    let attack = first(&rising, |r| r >= full * (1.0 - (-1.0_f64).exp())) + 1;
    let release = first(&falling, |r| r <= full * (-1.0_f64).exp()) + 1;
    let expected_release = series_decay_to_one_over_e(samples(release_ms), samples(attack_ms));
    println!(
        "compressor: attack {attack} samples to 63 % (time {:.0}), release {release} samples to \
         37 % (release and attack in series: {expected_release:.1}); 15 dB at 0 dBFS, {:.2e} \
         dB left after 1 s",
        samples(attack_ms),
        falling.last().unwrap()
    );
    assert!(
        (attack as f64 - samples(attack_ms)).abs() <= 1.0,
        "{attack}"
    );
    assert!(
        (release as f64 - expected_release).abs() <= 2.0,
        "{release} against {expected_release}"
    );
    assert!(falling.last().unwrap().abs() < 1e-3);
}

#[test]
fn gate_opens_at_once_holds_then_releases_on_time() {
    let attack_ms = 2.0;
    let hold_ms = 50.0;
    let release_ms = 100.0;
    let range = 60.0;
    let mut gate = Gate::new(GateParams {
        mode: GateMode::Gate,
        threshold_db: -40.0,
        hysteresis_db: 6.0,
        range_db: range as f32,
        attack_ms: attack_ms as f32,
        hold_ms: hold_ms as f32,
        release_ms: release_ms as f32,
    });
    gate.prepare(mono());
    let quiet = 0.001_f32; // -60 dBFS
    let loud = 0.1_f32; // -20 dBFS
    let half = (0.5 * RATE) as usize;
    for _ in 0..half {
        step(&mut gate, quiet);
    }
    assert!(!gate.is_open());
    assert!((gate.gain_db() + range).abs() < 1e-9);

    let mut opening = Vec::new();
    for k in 0..half {
        step(&mut gate, loud);
        if k == 0 {
            assert!(gate.is_open(), "the gate opens on the first loud sample");
        }
        opening.push(gate.gain_db());
    }
    let attack = first(&opening, |g| g >= -range * (-1.0_f64).exp()) + 1;

    // Back to -60 dBFS: the detector decays (20 ms) through the closing
    // threshold, -46 dBFS; the gate stays open for the hold, then falls.
    let mut level = Vec::new();
    let mut open = Vec::new();
    let mut closing = Vec::new();
    for _ in 0..2 * half {
        step(&mut gate, quiet);
        level.push(gate.level_db());
        open.push(gate.is_open());
        closing.push(gate.gain_db());
    }
    let below = first(&level, |l| l < -46.0);
    let closed = open.iter().position(|&o| !o).expect("the gate closed");
    let held = closed - below;
    assert!(closing[..closed].iter().all(|&g| g.abs() < 1e-9));
    let release = first(&closing[closed..], |g| {
        g <= -range * (1.0 - (-1.0_f64).exp())
    }) + 1;
    println!(
        "gate: open on the first sample over -40 dBFS, attack {attack} samples to 63 % (time \
         {:.0}); below -46 dBFS at sample {below}, closed {held} samples later (hold {:.0}), \
         release {release} samples to 63 % (time {:.0}); gain after 1 s {:.2} dB",
        samples(attack_ms),
        samples(hold_ms),
        samples(release_ms),
        closing.last().unwrap()
    );
    assert!(
        (attack as f64 - samples(attack_ms)).abs() <= 1.0,
        "{attack}"
    );
    assert_eq!(held as f64, samples(hold_ms));
    assert!(
        (release as f64 - samples(release_ms)).abs() <= 1.0,
        "{release}"
    );
    assert!((closing.last().unwrap() + range).abs() < 0.05);
}

#[test]
fn expander_attack_and_release_follow_their_times() {
    let attack_ms = 2.0;
    let release_ms = 500.0;
    let mut expander = Gate::new(GateParams {
        mode: GateMode::Expander { ratio: 2.0 },
        threshold_db: -40.0,
        hysteresis_db: 0.0,
        range_db: 30.0,
        attack_ms: attack_ms as f32,
        hold_ms: 0.0,
        release_ms: release_ms as f32,
    });
    expander.prepare(mono());
    // -45 dBFS: 5 dB under the threshold, 5 dB of expansion at 2:1.
    let under = 10.0_f32.powf(-45.0 / 20.0);
    let loud = 0.1_f32;
    let second = RATE as usize;
    for _ in 0..3 * second {
        step(&mut expander, under);
    }
    let rest_db = expander.gain_db();
    assert!((rest_db + 5.0).abs() < 1e-3, "{rest_db}");

    let mut opening = Vec::new();
    for _ in 0..second {
        step(&mut expander, loud);
        opening.push(expander.gain_db());
    }
    let attack = first(&opening, |g| g >= rest_db * (-1.0_f64).exp()) + 1;

    let mut closing = Vec::new();
    for _ in 0..3 * second {
        step(&mut expander, under);
        closing.push(expander.gain_db());
    }
    let release = first(&closing, |g| g <= rest_db * (1.0 - (-1.0_f64).exp())) + 1;
    // The target follows the detector down from -20 to -45 dBFS (20 ms
    // time constant) before it rests at -5 dB: the fall is the release
    // plus up to a few detector time constants.
    println!(
        "expander 2:1: -5.00 dB at -45 dBFS ({rest_db:.4}), attack {attack} samples to 63 % \
         (time {:.0}), release {release} samples to 63 % (time {:.0}); gain after 3 s {:.4} dB",
        samples(attack_ms),
        samples(release_ms),
        closing.last().unwrap()
    );
    assert!(
        (attack as f64 - samples(attack_ms)).abs() <= 1.0,
        "{attack}"
    );
    assert!(release as f64 >= samples(release_ms) - 1.0, "{release}");
    assert!(
        release as f64 <= samples(release_ms) + samples(100.0),
        "{release}"
    );
    assert!((closing.last().unwrap() - rest_db).abs() < 0.05);
}

#[test]
fn limiter_gain_recovers_with_its_release_time() {
    let release_ms = 100.0;
    let mut limiter = Limiter::new(
        5.0,
        LimiterParams {
            ceiling_db: -1.0,
            release_ms: release_ms as f32,
        },
    );
    limiter.prepare(mono());
    let lookahead = limiter.latency();
    let ceiling = 10.0_f64.powf(-1.0 / 20.0);
    let quiet = 0.1_f32;
    let loud = 2.0_f32;
    let burst = (0.1 * RATE) as usize;
    for _ in 0..burst {
        step(&mut limiter, quiet);
    }
    assert!((limiter.gain() - 1.0).abs() < 1e-12);
    for _ in 0..burst {
        step(&mut limiter, loud);
    }
    let held = ceiling / f64::from(loud);
    assert!((limiter.gain() - held).abs() < 1e-9, "{}", limiter.gain());
    let mut gains = Vec::new();
    for _ in 0..RATE as usize {
        step(&mut limiter, quiet);
        gains.push(limiter.gain());
    }
    // The last loud frame leaves the lookahead window `lookahead + 1`
    // frames after it entered; from there the held gain rises with the
    // release time constant, and the average over the window adds up to
    // `lookahead` samples.
    let window = lookahead + 1;
    assert!(gains[..window - 1].iter().all(|&g| (g - held).abs() < 1e-9));
    let recovered = first(&gains, |g| 1.0 - g <= (1.0 - held) * (-1.0_f64).exp()) + 1;
    let measured = recovered as f64 - (window - 1) as f64;
    println!(
        "limiter 5 ms lookahead: gain {held:.4} under a +6 dBFS burst for a -1 dB ceiling, \
         recovered to 37 % of the deficit {measured:.0} samples after the burst left the window \
         (release {:.0}, lookahead {lookahead}); gain after 1 s {:.6}",
        samples(release_ms),
        gains.last().unwrap()
    );
    assert!(measured >= samples(release_ms) - 1.0, "{measured}");
    assert!(
        measured <= samples(release_ms) + lookahead as f64,
        "{measured}"
    );
    assert!((gains.last().unwrap() - 1.0).abs() < 1e-3);
}
