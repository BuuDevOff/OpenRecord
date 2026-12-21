//! Effects measured with generated signals (ADR-0071).
//!
//! - EQ: the magnitude response of every filter type, measured with
//!   sines at 44.1, 48 and 96 kHz, against the analog prototypes of the
//!   cookbook evaluated at the bilinear-warped frequency (computed here,
//!   independently of the production coefficients);
//! - compressor and expander: the static curve, measured with constant
//!   levels, against the formulas;
//! - limiter: no output sample above the ceiling over loud bursts,
//!   impulses, steps from silence, a reset and a ceiling lowered
//!   mid-burst (each frame held to the ceiling it entered with, so a
//!   loud frame already in the delay line is scaled, not clipped);
//! - gate: it opens and closes at its thresholds;
//! - every effect: reported latency equals the measured delay, parameter
//!   changes leave no click, and silence decays to exact zeros with no
//!   subnormal state.

#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]

use std::f64::consts::{PI, TAU};

use openrecord_audio::effects::biquad::{BandParams, FilterKind};
use openrecord_audio::effects::compressor::{Compressor, CompressorParams, Detector};
use openrecord_audio::effects::eq::ParametricEq;
use openrecord_audio::effects::gate::{Gate, GateMode, GateParams};
use openrecord_audio::effects::limiter::{Limiter, LimiterParams};
use openrecord_audio::effects::{AudioBlockMut, Effect, ProcessSpec};

fn spec(sample_rate: u32, channels: usize) -> ProcessSpec {
    ProcessSpec {
        sample_rate,
        channels,
        max_frames: sample_rate as usize / 100,
    }
}

/// Process a mono signal in blocks of `block` frames.
fn run(effect: &mut dyn Effect, signal: &mut [f32], block: usize) {
    for chunk in signal.chunks_mut(block) {
        effect.process(&mut AudioBlockMut::new(chunk, 1).unwrap());
    }
}

fn sine(frequency: f64, amplitude: f64, sample_rate: f64, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|n| (amplitude * (TAU * frequency * n as f64 / sample_rate).sin()) as f32)
        .collect()
}

/// A square wave: every sample is `±amplitude`.
fn square(amplitude: f64, period: usize, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|n| {
            if (n % period) < period / 2 {
                amplitude as f32
            } else {
                -amplitude as f32
            }
        })
        .collect()
}

/// Deterministic white noise in `-amplitude..amplitude`.
fn noise(amplitude: f64, frames: usize, seed: u64) -> Vec<f32> {
    let mut state = seed | 1;
    (0..frames)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let unit = (state >> 11) as f64 / (1_u64 << 53) as f64;
            (amplitude * (2.0 * unit - 1.0)) as f32
        })
        .collect()
}

fn db(x: f64) -> f64 {
    20.0 * x.log10()
}

fn peak(samples: &[f32]) -> f64 {
    samples
        .iter()
        .fold(0.0_f64, |m, s| m.max(f64::from(s.abs())))
}

/// Magnitude of the DFT bin at `frequency` (whole cycles expected).
fn bin(samples: &[f32], frequency: f64, sample_rate: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (n, s) in samples.iter().enumerate() {
        let phase = TAU * frequency * n as f64 / sample_rate;
        re += f64::from(*s) * phase.cos();
        im -= f64::from(*s) * phase.sin();
    }
    (re * re + im * im).sqrt()
}

/// Largest sample-to-sample step.
fn max_step(samples: &[f32]) -> f64 {
    samples
        .windows(2)
        .fold(0.0_f64, |m, w| m.max(f64::from((w[1] - w[0]).abs())))
}

// ---------------------------------------------------------------- EQ

#[derive(Clone, Copy)]
struct C(f64, f64);

impl C {
    fn add(self, o: Self) -> Self {
        Self(self.0 + o.0, self.1 + o.1)
    }
    fn mul(self, o: Self) -> Self {
        Self(self.0 * o.0 - self.1 * o.1, self.0 * o.1 + self.1 * o.0)
    }
    fn scale(self, k: f64) -> Self {
        Self(self.0 * k, self.1 * k)
    }
    fn abs(self) -> f64 {
        self.0.hypot(self.1)
    }
}

/// |H| of the cookbook's analog prototype at the frequency the bilinear
/// transform maps `frequency` to: `s = j·tan(πf/fs)/tan(πf0/fs)`.
fn analytic_db(band: BandParams, frequency: f64, sample_rate: f64) -> f64 {
    let f0 = f64::from(band.frequency_hz);
    let q = f64::from(band.q);
    let a = 10.0_f64.powf(f64::from(band.gain_db) / 40.0);
    let w = (PI * frequency / sample_rate).tan() / (PI * f0 / sample_rate).tan();
    let s = C(0.0, w);
    let s2 = s.mul(s);
    let one = C(1.0, 0.0);
    let (num, den) = match band.kind {
        FilterKind::LowPass => (one, s2.add(s.scale(1.0 / q)).add(one)),
        FilterKind::HighPass => (s2, s2.add(s.scale(1.0 / q)).add(one)),
        FilterKind::Peaking => (
            s2.add(s.scale(a / q)).add(one),
            s2.add(s.scale(1.0 / (a * q))).add(one),
        ),
        FilterKind::LowShelf => (
            s2.add(s.scale(a.sqrt() / q)).add(C(a, 0.0)).scale(a),
            s2.scale(a).add(s.scale(a.sqrt() / q)).add(one),
        ),
        FilterKind::HighShelf => (
            s2.scale(a).add(s.scale(a.sqrt() / q)).add(one).scale(a),
            s2.add(s.scale(a.sqrt() / q)).add(C(a, 0.0)),
        ),
    };
    db(num.abs() / den.abs())
}

/// Gain of `band` at `frequency`, measured with a sine: one second to
/// settle, then the bin of one second of output over the input's.
fn measured_db(band: BandParams, frequency: f64, sample_rate: u32) -> f64 {
    let rate = f64::from(sample_rate);
    let frames = sample_rate as usize;
    let input = sine(frequency, 0.25, rate, 2 * frames);
    let mut output = input.clone();
    let mut eq = ParametricEq::with_bands(&[band]);
    eq.prepare(spec(sample_rate, 1));
    run(&mut eq, &mut output, frames / 100);
    db(bin(&output[frames..], frequency, rate) / bin(&input[frames..], frequency, rate))
}

#[test]
fn eq_magnitude_matches_the_analytic_response_within_half_a_db() {
    let bands = [
        BandParams::new(FilterKind::LowPass, 1000.0, 0.707, 0.0),
        BandParams::new(FilterKind::LowPass, 200.0, 4.0, 0.0),
        BandParams::new(FilterKind::HighPass, 100.0, 0.707, 0.0),
        BandParams::new(FilterKind::HighPass, 30.0, 0.5, 0.0),
        BandParams::new(FilterKind::LowShelf, 200.0, 0.707, 9.0),
        BandParams::new(FilterKind::HighShelf, 5000.0, 0.9, -6.0),
        BandParams::new(FilterKind::Peaking, 1000.0, 2.0, 12.0),
        BandParams::new(FilterKind::Peaking, 3000.0, 0.5, -9.0),
        BandParams::new(FilterKind::Peaking, 60.0, 4.0, 6.0),
    ];
    let ratios = [0.25, 0.5, 0.8, 1.0, 1.25, 2.0, 4.0];
    let mut worst = 0.0_f64;
    let mut points = 0;
    for sample_rate in [44_100_u32, 48_000, 96_000] {
        let rate = f64::from(sample_rate);
        for band in bands {
            for ratio in ratios {
                let frequency = (f64::from(band.frequency_hz) * ratio).round();
                if !(10.0..0.45 * rate).contains(&frequency) {
                    continue;
                }
                let measured = measured_db(band, frequency, sample_rate);
                let expected = analytic_db(band, frequency, rate);
                let error = (measured - expected).abs();
                worst = worst.max(error);
                points += 1;
                assert!(
                    error < 0.5,
                    "{band:?} at {frequency} Hz, {sample_rate} Hz: measured {measured:.3} dB, \
                     analytic {expected:.3} dB"
                );
                // Anchors that do not depend on the prototype algebra.
                #[allow(clippy::float_cmp)]
                if ratio == 1.0 {
                    let anchor = match band.kind {
                        FilterKind::LowPass | FilterKind::HighPass => db(f64::from(band.q)),
                        FilterKind::Peaking => f64::from(band.gain_db),
                        FilterKind::LowShelf | FilterKind::HighShelf => {
                            f64::from(band.gain_db) / 2.0
                        }
                    };
                    assert!(
                        (measured - anchor).abs() < 0.5,
                        "{band:?} at f0, {sample_rate} Hz: {measured:.3} dB, anchor {anchor:.3} dB"
                    );
                }
            }
        }
    }
    println!("eq: {points} points at 44.1/48/96 kHz, worst error {worst:.2e} dB");
}

#[test]
fn eq_bands_in_series_add_their_responses() {
    let low = BandParams::new(FilterKind::LowShelf, 150.0, 0.707, 6.0);
    let bell = BandParams::new(FilterKind::Peaking, 2000.0, 1.0, -4.0);
    let mut worst = 0.0_f64;
    for frequency in [50.0, 150.0, 700.0, 2000.0, 9000.0] {
        let input = sine(frequency, 0.25, 48_000.0, 96_000);
        let mut output = input.clone();
        let mut eq = ParametricEq::with_bands(&[low, bell]);
        eq.prepare(ProcessSpec::engine());
        run(&mut eq, &mut output, 480);
        let measured = db(bin(&output[48_000..], frequency, 48_000.0)
            / bin(&input[48_000..], frequency, 48_000.0));
        let expected =
            analytic_db(low, frequency, 48_000.0) + analytic_db(bell, frequency, 48_000.0);
        worst = worst.max((measured - expected).abs());
    }
    println!("eq series: worst error {worst:.2e} dB");
    assert!(worst < 0.5);
}

// ------------------------------------------------------- compressor

/// The static curve of the compressor (output level for input level),
/// soft knee as in Giannoulis, Massberg and Reiss (2012).
fn compressor_curve(x: f64, threshold: f64, ratio: f64, knee: f64) -> f64 {
    let d = x - threshold;
    if 2.0 * d < -knee {
        x
    } else if knee > 0.0 && 2.0 * d.abs() <= knee {
        x + (1.0 / ratio - 1.0) * (d + knee / 2.0).powi(2) / (2.0 * knee)
    } else {
        threshold + d / ratio
    }
}

/// Output level of a settled effect for a constant input level: one
/// second to settle, then the peak of the last 100 ms.
fn settled_db(effect: &mut dyn Effect, signal: &[f32]) -> f64 {
    let mut output = signal.to_vec();
    effect.reset();
    run(effect, &mut output, 480);
    db(peak(&output[output.len() - 4800..]))
}

#[test]
fn compressor_static_curve_is_within_half_a_db() {
    let mut worst = 0.0_f64;
    for (detector, knee, makeup) in [
        (Detector::Peak, 6.0, 0.0),
        (Detector::Rms, 6.0, 4.0),
        (Detector::Peak, 0.0, 0.0),
        (Detector::Rms, 12.0, 0.0),
    ] {
        let params = CompressorParams {
            detector,
            threshold_db: -20.0,
            ratio: 4.0,
            knee_db: knee,
            attack_ms: 5.0,
            release_ms: 100.0,
            makeup_db: makeup,
        };
        let mut compressor = Compressor::new(params);
        compressor.prepare(ProcessSpec {
            channels: 1,
            ..ProcessSpec::engine()
        });
        for step in 0..=20 {
            let level = -40.0 + 2.0 * f64::from(step);
            let signal = square(10.0_f64.powf(level / 20.0), 100, 48_000);
            let measured = settled_db(&mut compressor, &signal);
            let expected = compressor_curve(level, -20.0, 4.0, f64::from(knee)) + f64::from(makeup);
            let error = (measured - expected).abs();
            worst = worst.max(error);
            assert!(
                error < 0.5,
                "{detector:?} knee {knee}: in {level} dB, out {measured:.3} dB, \
                 curve {expected:.3} dB"
            );
        }
    }
    println!("compressor: 84 levels, worst error {worst:.2e} dB");
}

#[test]
fn an_rms_compressor_reads_a_sine_three_db_below_its_peak() {
    let mut compressor = Compressor::new(CompressorParams {
        detector: Detector::Rms,
        threshold_db: -30.0,
        ratio: 3.0,
        knee_db: 0.0,
        attack_ms: 10.0,
        release_ms: 200.0,
        makeup_db: 0.0,
    });
    compressor.prepare(ProcessSpec {
        channels: 1,
        ..ProcessSpec::engine()
    });
    let mut worst = 0.0_f64;
    for peak_db in [-20.0, -12.0, -6.0] {
        let signal = sine(1000.0, 10.0_f64.powf(peak_db / 20.0), 48_000.0, 48_000);
        let measured = settled_db(&mut compressor, &signal);
        let rms = peak_db - 3.0103;
        let expected = peak_db + compressor_curve(rms, -30.0, 3.0, 0.0) - rms;
        worst = worst.max((measured - expected).abs());
    }
    println!("rms compressor on sines: worst error {worst:.2e} dB");
    assert!(worst < 0.5);
}

// ---------------------------------------------------------- limiter

/// Run a stereo signal (`left`, `right`) through the limiter and check
/// every output sample against `ceiling(n)` (a gain). Returns the output
/// peak.
fn limit_stereo(
    limiter: &mut Limiter,
    left: &[f32],
    right: &[f32],
    ceiling: &dyn Fn(usize) -> f64,
    changes: &[(usize, LimiterParams)],
) -> f64 {
    let mut buffer = vec![0.0_f32; 2 * 480];
    let mut out_peak = 0.0_f64;
    for (index, start) in (0..left.len()).step_by(480).enumerate() {
        for (at, params) in changes {
            if *at == index * 480 {
                limiter.set_params(*params);
            }
        }
        let frames = 480.min(left.len() - start);
        buffer[..frames].copy_from_slice(&left[start..start + frames]);
        buffer[frames..2 * frames].copy_from_slice(&right[start..start + frames]);
        let mut block = AudioBlockMut::new(&mut buffer[..2 * frames], 2).unwrap();
        limiter.process(&mut block);
        for n in 0..frames {
            let limit = ceiling(start + n);
            for c in 0..2 {
                let y = f64::from(block.get(c, n).abs());
                assert!(
                    y <= limit,
                    "sample {} channel {c}: {y} above the ceiling {limit}",
                    start + n
                );
                out_peak = out_peak.max(y);
            }
        }
    }
    out_peak
}

#[test]
fn the_limiter_never_exceeds_its_ceiling_over_loud_bursts() {
    let ceiling = 10.0_f64.powf(-1.0 / 20.0);
    let mut limiter = Limiter::new(
        5.0,
        LimiterParams {
            ceiling_db: -1.0,
            release_ms: 80.0,
        },
    );
    limiter.prepare(ProcessSpec::engine());

    // Bursts of noise and sines up to +18 dBFS, separated by silence and
    // quiet passages, with a full-scale step from silence and impulses.
    let mut left = Vec::new();
    let mut right = Vec::new();
    for (k, amplitude) in [0.5, 2.0, 8.0, 1.2, 4.0].iter().enumerate() {
        left.extend(vec![0.0; 4800]);
        right.extend(vec![0.0; 4800]);
        left.extend(noise(*amplitude, 9600, k as u64 + 1));
        right.extend(sine(997.0, amplitude * 0.7, 48_000.0, 9600));
        left.extend(sine(60.0, *amplitude, 48_000.0, 9600));
        right.extend(noise(*amplitude, 9600, k as u64 + 11));
    }
    left.extend(vec![1.0; 4800]);
    right.extend(vec![-1.0; 4800]);
    for n in 0..4800 {
        let impulse = if n % 700 == 0 { 10.0 } else { 0.0 };
        left.push(impulse);
        right.push(-impulse * 0.5);
    }
    let total = left.len();
    let out_peak = limit_stereo(&mut limiter, &left, &right, &|_| ceiling, &[]);
    println!(
        "limiter: {total} frames, input peak {:.2} dB, output peak {:.4} dB, ceiling -1 dB, \
         clamped samples {}, largest clamp {:.3e}",
        db(peak(&left).max(peak(&right))),
        db(out_peak),
        limiter.backstop_samples(),
        limiter.backstop_excess()
    );
    // The gain alone holds the ceiling; the clamp only absorbs rounding.
    assert!(limiter.backstop_excess() < 1e-9);

    // After a reset the first samples are still held.
    limiter.reset();
    let step = vec![4.0_f32; 4800];
    limit_stereo(&mut limiter, &step, &step, &|_| ceiling, &[]);
    assert!(limiter.backstop_excess() < 1e-9);
}

#[test]
fn a_ceiling_lowered_mid_burst_is_never_exceeded() {
    let mut limiter = Limiter::new(5.0, LimiterParams::default());
    limiter.prepare(ProcessSpec::engine());
    let latency = limiter.latency();
    let left = noise(3.0, 48_000, 7);
    let right = sine(440.0, 3.0, 48_000.0, 48_000);
    // From -1 dB to -12 dB at input frame 24 000: the ramp lasts 20 ms.
    // A frame is held to the ceiling in force when it entered, so the
    // output at `n` is held to the ceiling of input frame `n - latency`
    // (ADR-0111).
    let high = 10.0_f64.powf(-1.0 / 20.0);
    let changes = [(
        24_000,
        LimiterParams {
            ceiling_db: -12.0,
            release_ms: 100.0,
        },
    )];
    let entered = |n: usize| {
        if n < 24_000 {
            high
        } else {
            let t = ((n - 24_000 + 1) as f64 / 960.0).min(1.0);
            10.0_f64.powf((-1.0 - 11.0 * t) / 20.0) * (1.0 + 1e-12)
        }
    };
    let ceiling = |n: usize| entered(n.saturating_sub(latency));
    let out_peak = limit_stereo(&mut limiter, &left, &right, &ceiling, &changes);
    println!(
        "limiter ceiling change: output peak {:.4} dB, clamped samples {}, largest clamp {:.3e}",
        db(out_peak),
        limiter.backstop_samples(),
        limiter.backstop_excess()
    );
    assert!(out_peak <= high);
    assert!(limiter.backstop_excess() < 1e-9);

    // A loud frame already in the delay line when the ceiling is
    // lowered, followed by quiet: it leaves at the ceiling it entered
    // with, scaled by the gain like its neighbours, not clipped.
    let mut limiter = Limiter::new(5.0, LimiterParams::default());
    limiter.prepare(ProcessSpec::engine());
    let mut left = sine(440.0, 0.01, 48_000.0, 48_000);
    left[23_990] = 4.0;
    let right = left.clone();
    let mut output = left.clone();
    run(&mut limiter, &mut output[..24_000], 480);
    limiter.set_params(changes[0].1);
    run(&mut limiter, &mut output[24_000..], 480);
    let loud = f64::from(output[23_990 + latency]);
    println!(
        "limiter ceiling change with a loud frame in flight: that frame leaves at {:.4} dB \
         (entered at -1 dB), clamped samples {}, largest clamp {:.3e}",
        db(loud.abs()),
        limiter.backstop_samples(),
        limiter.backstop_excess(),
    );
    assert!(limiter.backstop_excess() < 1e-9);
    assert!(loud <= high && loud > high * (1.0 - 1e-6), "{loud}");
    // The stereo run checks every sample against its entry ceiling.
    let mut limiter = Limiter::new(5.0, LimiterParams::default());
    limiter.prepare(ProcessSpec::engine());
    limit_stereo(&mut limiter, &left, &right, &ceiling, &changes);
    assert!(limiter.backstop_excess() < 1e-9);
}

// ------------------------------------------------------------- gate

#[test]
fn the_gate_opens_and_closes_at_its_thresholds() {
    let params = GateParams {
        mode: GateMode::Gate,
        threshold_db: -40.0,
        hysteresis_db: 6.0,
        range_db: 80.0,
        attack_ms: 1.0,
        hold_ms: 50.0,
        release_ms: 50.0,
    };
    let mut gate = Gate::new(params);
    gate.prepare(ProcessSpec {
        channels: 1,
        ..ProcessSpec::engine()
    });
    // A 1 kHz sine whose level rises from -70 to -10 dBFS in 3 s, stays
    // 0.5 s, and falls back in 3 s (20 dB/s).
    let rate = 48_000.0;
    let level = |n: usize| {
        let t = n as f64 / rate;
        if t < 3.0 {
            -70.0 + 20.0 * t
        } else if t < 3.5 {
            -10.0
        } else {
            -10.0 - 20.0 * (t - 3.5)
        }
    };
    let total = (6.5 * rate) as usize;
    let mut opened = None;
    let mut closed = None;
    let mut gain_open = None;
    let mut gain_closed_before = None;
    for n in 0..total {
        let x = 10.0_f64.powf(level(n) / 20.0) * (TAU * 1000.0 * n as f64 / rate).sin();
        let mut sample = [x as f32];
        gate.process(&mut AudioBlockMut::new(&mut sample, 1).unwrap());
        if n == 48_000 {
            gain_closed_before = Some(gate.gain_db());
        }
        if n == (3.25 * rate) as usize {
            gain_open = Some(gate.gain_db());
        }
        if opened.is_none() && gate.is_open() {
            opened = Some(n);
        }
        if opened.is_some() && closed.is_none() && !gate.is_open() {
            closed = Some(n);
        }
    }
    let opened = opened.expect("the gate opened");
    let closed = closed.expect("the gate closed");
    let hold = (0.05 * rate) as usize;
    let open_level = level(opened);
    let close_level = level(closed - hold);
    println!(
        "gate: opened at {open_level:.3} dBFS (threshold -40), closed at {close_level:.3} dBFS \
         (threshold -46) after the 50 ms hold; gain closed {:.1} dB, open {:.4} dB",
        gain_closed_before.unwrap(),
        gain_open.unwrap()
    );
    assert!((open_level + 40.0).abs() < 0.5);
    assert!((close_level + 46.0).abs() < 0.5);
    assert!((gain_closed_before.unwrap() + 80.0).abs() < 0.01);
    assert!(gain_open.unwrap().abs() < 0.01);
}

#[test]
fn the_expander_static_curve_is_within_half_a_db() {
    let mut expander = Gate::new(GateParams {
        mode: GateMode::Expander { ratio: 2.0 },
        threshold_db: -40.0,
        hysteresis_db: 0.0,
        range_db: 30.0,
        attack_ms: 2.0,
        hold_ms: 10.0,
        release_ms: 50.0,
    });
    expander.prepare(ProcessSpec {
        channels: 1,
        ..ProcessSpec::engine()
    });
    let mut worst = 0.0_f64;
    for step in 0..=12 {
        let level = -80.0 + 5.0 * f64::from(step);
        let signal = square(10.0_f64.powf(level / 20.0), 100, 48_000);
        let measured = settled_db(&mut expander, &signal);
        let expected = if level >= -40.0 {
            level
        } else {
            level + ((level + 40.0) * (2.0 - 1.0)).max(-30.0)
        };
        let error = (measured - expected).abs();
        worst = worst.max(error);
        assert!(
            error < 0.5,
            "in {level} dB: out {measured:.3} dB, curve {expected:.3} dB"
        );
    }
    println!("expander: 13 levels, worst error {worst:.2e} dB");
}

// --------------------------------------------------------- latency

fn effects_under_test() -> Vec<(&'static str, Box<dyn Effect>)> {
    vec![
        (
            "eq",
            Box::new(ParametricEq::with_bands(&[
                BandParams::new(FilterKind::Peaking, 1000.0, 1.0, 6.0),
                BandParams::new(FilterKind::HighShelf, 8000.0, 0.707, -3.0),
            ])),
        ),
        (
            "compressor",
            Box::new(Compressor::new(CompressorParams::default())),
        ),
        (
            "limiter",
            Box::new(Limiter::new(5.0, LimiterParams::default())),
        ),
        (
            "gate",
            Box::new(Gate::new(GateParams {
                threshold_db: -60.0,
                attack_ms: 0.0,
                ..GateParams::default()
            })),
        ),
    ]
}

#[test]
fn reported_latency_equals_the_measured_delay() {
    for (name, mut effect) in effects_under_test() {
        effect.prepare(ProcessSpec {
            channels: 1,
            ..ProcessSpec::engine()
        });
        // An impulse at -30 dBFS: below every threshold and ceiling.
        let mut signal = vec![0.0_f32; 4800];
        signal[100] = 0.03;
        run(effect.as_mut(), &mut signal, 480);
        let delay = signal
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
            .map(|(n, _)| n - 100)
            .unwrap();
        println!(
            "{name}: latency {} samples, measured {delay}",
            effect.latency()
        );
        assert_eq!(delay, effect.latency(), "{name}");
    }

    // Below its ceiling the limiter is a pure delay, bit for bit.
    let mut limiter = Limiter::new(5.0, LimiterParams::default());
    limiter.prepare(ProcessSpec {
        channels: 1,
        ..ProcessSpec::engine()
    });
    let input = noise(0.5, 9600, 3);
    let mut output = input.clone();
    run(&mut limiter, &mut output, 480);
    let latency = limiter.latency();
    assert_eq!(latency, 240);
    assert_eq!(output[latency..], input[..input.len() - latency]);
    assert!(output[..latency].iter().all(|s| *s == 0.0));
}

// ------------------------------------------------------ smoothing

/// Process `signal` with `effect`, calling `change` before frame `at`.
fn with_change<E: Effect>(
    effect: &mut E,
    signal: &[f32],
    at: usize,
    change: impl FnOnce(&mut E),
) -> Vec<f32> {
    let mut output = signal.to_vec();
    let (before, after) = output.split_at_mut(at);
    run(effect, before, 480);
    change(effect);
    run(effect, after, 480);
    output
}

fn mono() -> ProcessSpec {
    ProcessSpec {
        channels: 1,
        ..ProcessSpec::engine()
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn parameter_changes_leave_no_click() {
    let rate = 48_000.0;
    let at = 24_012; // a crest of the 1 kHz sine: the worst place to jump
                     // Largest step before the change, during it, and once settled.
    let window = |out: &[f32]| {
        (
            max_step(&out[at - 4800..at]),
            max_step(&out[at..at + 9600]),
            max_step(&out[at + 24_000..]),
        )
    };
    let signal = sine(1000.0, 0.2, rate, 72_000);

    // EQ: a peaking band from 0 to +12 dB on its own center frequency.
    let flat = BandParams::new(FilterKind::Peaking, 1000.0, 1.0, 0.0);
    let boost = BandParams::new(FilterKind::Peaking, 1000.0, 1.0, 12.0);
    let mut eq = ParametricEq::with_bands(&[flat]);
    eq.prepare(mono());
    let output = with_change(&mut eq, &signal, at, |eq| eq.set_band(0, Some(boost)));
    let (_, during, settled) = window(&output);
    // Negative control: the same change without smoothing, spliced from
    // two settled runs.
    let mut boosted = signal.clone();
    let mut eq_boosted = ParametricEq::with_bands(&[boost]);
    eq_boosted.prepare(mono());
    run(&mut eq_boosted, &mut boosted, 480);
    let mut spliced = output.clone();
    spliced[..at].copy_from_slice(&run_settled(flat, &signal)[..at]);
    spliced[at..].copy_from_slice(&boosted[at..]);
    let jump = max_step(&spliced[at - 2..at + 2]);
    println!(
        "eq gain 0 -> +12 dB: largest step {during:.5} during the change, {settled:.5} settled, \
         {jump:.5} unsmoothed"
    );
    assert!(during <= settled * 1.02);
    assert!(jump > settled * 3.0);

    // EQ: a low pass replaced by a peaking band (crossfade).
    let mut eq =
        ParametricEq::with_bands(&[BandParams::new(FilterKind::LowPass, 3000.0, 0.707, 0.0)]);
    eq.prepare(mono());
    let output = with_change(&mut eq, &signal, at, |eq| {
        eq.set_band(
            0,
            Some(BandParams::new(FilterKind::Peaking, 1000.0, 1.0, 6.0)),
        );
    });
    let (steady, during, settled) = window(&output);
    println!(
        "eq type change: largest step {during:.5} during, {steady:.5} before, {settled:.5} after"
    );
    assert!(during <= steady.max(settled) * 1.05);

    // Compressor: makeup from 0 to +12 dB below the threshold.
    let below = CompressorParams {
        threshold_db: -6.0,
        ..CompressorParams::default()
    };
    let mut compressor = Compressor::new(below);
    compressor.prepare(mono());
    let output = with_change(&mut compressor, &signal, at, |c| {
        c.set_params(CompressorParams {
            makeup_db: 12.0,
            ..below
        });
    });
    let (steady, during, settled) = window(&output);
    println!(
        "compressor makeup +12 dB: largest step {during:.5} during, {steady:.5} before, \
         {settled:.5} after"
    );
    assert!(during <= settled * 1.02);

    // Compressor: a threshold drop that starts compressing.
    let mut compressor = Compressor::new(below);
    compressor.prepare(mono());
    let output = with_change(&mut compressor, &signal, at, |c| {
        c.set_params(CompressorParams {
            threshold_db: -40.0,
            ..below
        });
    });
    let (steady, during, settled) = window(&output);
    println!(
        "compressor threshold -6 -> -40 dB: largest step {during:.5} during, {steady:.5} before, \
         {settled:.5} after"
    );
    assert!(during <= steady * 1.02);

    // Limiter: ceiling from -1 to -20 dB on a sine at -6 dBFS.
    let loud = sine(1000.0, 0.5, rate, 72_000);
    let mut limiter = Limiter::new(5.0, LimiterParams::default());
    limiter.prepare(mono());
    let output = with_change(&mut limiter, &loud, at, |l| {
        l.set_params(LimiterParams {
            ceiling_db: -20.0,
            release_ms: 100.0,
        });
    });
    let (steady, during, settled) = window(&output);
    println!(
        "limiter ceiling -1 -> -20 dB: largest step {during:.5} during, {steady:.5} before, \
         {settled:.5} after, clamped samples {}, largest clamp {:.3e}",
        limiter.backstop_samples(),
        limiter.backstop_excess()
    );
    assert!(during <= steady * 1.02);
    assert!(limiter.backstop_excess() < 1e-9);

    // Gate: threshold raised above the signal, which closes it.
    let open = GateParams {
        threshold_db: -40.0,
        ..GateParams::default()
    };
    let mut gate = Gate::new(open);
    gate.prepare(mono());
    let output = with_change(&mut gate, &signal, at, |g| {
        g.set_params(GateParams {
            threshold_db: -6.0,
            ..open
        });
    });
    let (steady, during, settled) = window(&output);
    println!(
        "gate threshold -40 -> -6 dB: largest step {during:.5} during, {steady:.5} before, \
         {settled:.7} after"
    );
    assert!(during <= steady * 1.02);
    assert!(settled < steady * 1e-3);
}

#[test]
fn eq_frequency_and_q_changes_leave_no_click() {
    let rate = 48_000.0;
    let at = 24_012;
    let signal = sine(1000.0, 0.2, rate, 72_000);
    // The step of the input sine at its crest: a low pass of Q 0.7 has
    // no resonance, so no settled cutoff can make the output step larger.
    let input_step = max_step(&signal);
    for (from, to) in [
        (200.0, 23_520.0),
        (23_520.0, 200.0),
        (200.0, 3000.0),
        // Out of range: the design clamps it to 0.49 fs.
        (200.0, 1.0e9),
        (1.0e9, 200.0),
    ] {
        let mut eq =
            ParametricEq::with_bands(&[BandParams::new(FilterKind::LowPass, from, 0.7, 0.0)]);
        eq.prepare(mono());
        let output = with_change(&mut eq, &signal, at, |eq| {
            eq.set_band(0, Some(BandParams::new(FilterKind::LowPass, to, 0.7, 0.0)));
        });
        let during = max_step(&output[at..at + 9600]);
        println!(
            "eq low pass {from} -> {to} Hz: largest step {during:.5} during, input step \
             {input_step:.5} ({:.3}x)",
            during / input_step
        );
        assert!(during <= input_step * 1.10, "{from} -> {to} Hz");
    }

    // Q of a +12 dB peaking band on the sine: the gain at the center does
    // not depend on Q, so the step stays where it is.
    let wide = BandParams::new(FilterKind::Peaking, 1000.0, 0.5, 12.0);
    let narrow = BandParams::new(FilterKind::Peaking, 1000.0, 8.0, 12.0);
    let mut eq = ParametricEq::with_bands(&[wide]);
    eq.prepare(mono());
    let output = with_change(&mut eq, &signal, at, |eq| eq.set_band(0, Some(narrow)));
    let settled = max_step(&run_settled(narrow, &signal)[at..]);
    let during = max_step(&output[at..at + 9600]);
    println!("eq peaking Q 0.5 -> 8: largest step {during:.5} during, {settled:.5} settled");
    assert!(during <= settled * 1.02);
}

#[test]
fn compressor_ratio_knee_and_gate_range_changes_leave_no_click() {
    let rate = 48_000.0;
    let at = 24_012;
    let signal = sine(1000.0, 0.2, rate, 72_000);
    let window = |out: &[f32]| {
        (
            max_step(&out[at - 4800..at]),
            max_step(&out[at..at + 9600]),
            max_step(&out[at + 24_000..]),
        )
    };

    // Compressor, on a sine whose peak is 6 dB over its threshold (inside
    // the widest knee): ratio 2 -> 10, then knee 0 -> 24 dB.
    let gentle = CompressorParams {
        threshold_db: -20.0,
        ratio: 2.0,
        knee_db: 0.0,
        ..CompressorParams::default()
    };
    for (name, to) in [
        (
            "ratio 2 -> 10",
            CompressorParams {
                ratio: 10.0,
                ..gentle
            },
        ),
        (
            "knee 0 -> 24 dB",
            CompressorParams {
                knee_db: 24.0,
                ..gentle
            },
        ),
    ] {
        let mut compressor = Compressor::new(gentle);
        compressor.prepare(mono());
        let output = with_change(&mut compressor, &signal, at, |c| c.set_params(to));
        let (steady, during, settled) = window(&output);
        println!(
            "compressor {name}: largest step {during:.5} during, {steady:.5} before, \
             {settled:.5} after"
        );
        assert!(during <= steady.max(settled) * 1.02, "{name}");
    }

    // A closed gate whose range goes from 80 to 20 dB.
    let closed = GateParams {
        threshold_db: -6.0,
        ..GateParams::default()
    };
    let mut gate = Gate::new(closed);
    gate.prepare(mono());
    let output = with_change(&mut gate, &signal, at, |g| {
        g.set_params(GateParams {
            range_db: 20.0,
            ..closed
        });
    });
    let (steady, during, settled) = window(&output);
    println!(
        "gate range 80 -> 20 dB: largest step {during:.7} during, {steady:.7} before, \
         {settled:.7} after"
    );
    assert!(during <= steady.max(settled) * 1.02);
}

/// `signal` through a settled single-band equalizer.
fn run_settled(band: BandParams, signal: &[f32]) -> Vec<f32> {
    let mut eq = ParametricEq::with_bands(&[band]);
    eq.prepare(mono());
    let mut output = signal.to_vec();
    run(&mut eq, &mut output, 480);
    output
}

// -------------------------------------------------------- denormals

#[test]
fn silence_decays_to_exact_zeros_without_subnormals() {
    for (name, mut effect) in effects_under_test() {
        effect.prepare(ProcessSpec::engine());
        let burst = noise(0.8, 24_000, 5);
        let mut buffer = vec![0.0_f32; 960];
        let blocks = 100 * 30; // 0.5 s of noise, then silence: 30 s in all
        let mut subnormal = 0_u64;
        let mut last_nonzero = 0;
        for block in 0..blocks {
            for n in 0..480 {
                let sample = burst.get(block * 480 + n).copied().unwrap_or(0.0);
                buffer[n] = sample;
                buffer[480 + n] = -sample;
            }
            let mut audio = AudioBlockMut::new(&mut buffer, 2).unwrap();
            effect.process(&mut audio);
            for s in &buffer {
                if s.is_subnormal() {
                    subnormal += 1;
                }
                if *s != 0.0 {
                    last_nonzero = block;
                }
            }
        }
        println!(
            "{name}: subnormal outputs {subnormal}, last non-zero block {last_nonzero} of {blocks} \
             (silence from block 50)"
        );
        assert_eq!(subnormal, 0, "{name}");
        assert!(
            last_nonzero < blocks - 100,
            "{name} never reached exact zero"
        );
    }

    // Recursive state, checked directly.
    let mut eq = ParametricEq::with_bands(&[BandParams::new(FilterKind::LowPass, 30.0, 12.0, 0.0)]);
    let mut compressor = Compressor::new(CompressorParams {
        detector: Detector::Rms,
        release_ms: 2000.0,
        ..CompressorParams::default()
    });
    let mut gate = Gate::new(GateParams::default());
    eq.prepare(ProcessSpec::engine());
    compressor.prepare(ProcessSpec::engine());
    gate.prepare(ProcessSpec::engine());
    let mut buffer = noise(0.9, 960, 9);
    for block in 0..3000 {
        if block >= 1 {
            // Silence in (the block holds the last output).
            buffer.fill(0.0);
        }
        for effect in [&mut eq as &mut dyn Effect, &mut compressor, &mut gate] {
            effect.process(&mut AudioBlockMut::new(&mut buffer, 2).unwrap());
        }
        assert!(eq.state_is_normal() && compressor.state_is_normal() && gate.state_is_normal());
    }
    assert!(buffer.iter().all(|s| *s == 0.0));
}
