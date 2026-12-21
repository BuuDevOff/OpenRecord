//! Delay, reverb, noise suppression and effect chains measured with
//! generated signals (ADR-0071).
//!
//! - delay: impulse responses exact to the sample and to the bit, echoes
//!   that decay for every feedback (clamped below 1), a time change that
//!   leaves no click;
//! - reverb: impulse tails that decay at every room size, a decay time
//!   that grows with the room, a tail that ends in exact zeros;
//! - noise suppression: steady noise attenuated between tone bursts, the
//!   bursts kept; reported latency equals the measured delay;
//! - chains: order matters, a bypassed slot passes its input bit for
//!   bit (one latency late), the dry side of a wet/dry mix is aligned
//!   with a latent effect, the chain's latency is the sum of its
//!   slots', and blocks longer than prepared give the same output.

#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use std::f64::consts::TAU;

use openrecord_audio::effects::biquad::{BandParams, FilterKind};
use openrecord_audio::effects::chain::{
    ChainEdit, ChainSpec, EffectChain, EffectConfig, EffectParams, SlotSpec,
};
use openrecord_audio::effects::compressor::CompressorParams;
use openrecord_audio::effects::delay::{Delay, DelayParams, MAX_FEEDBACK};
use openrecord_audio::effects::denoise::{Denoise, DenoiseParams};
use openrecord_audio::effects::limiter::LimiterParams;
use openrecord_audio::effects::reverb::{Reverb, ReverbParams};
use openrecord_audio::effects::{AudioBlockMut, Effect, ProcessSpec};

const RATE: u32 = 48_000;

fn spec(sample_rate: u32, channels: usize) -> ProcessSpec {
    ProcessSpec {
        sample_rate,
        channels,
        max_frames: 480,
    }
}

/// Process a planar signal of `channels` channels in blocks of `block`
/// frames.
fn run(effect: &mut dyn Effect, signal: &mut [f32], channels: usize, block: usize) {
    let frames = signal.len() / channels;
    let mut scratch = vec![0.0_f32; block * channels];
    let mut start = 0;
    while start < frames {
        let n = block.min(frames - start);
        let piece = &mut scratch[..n * channels];
        for c in 0..channels {
            piece[c * n..(c + 1) * n]
                .copy_from_slice(&signal[c * frames + start..c * frames + start + n]);
        }
        effect.process(&mut AudioBlockMut::new(piece, channels).unwrap());
        for c in 0..channels {
            signal[c * frames + start..c * frames + start + n]
                .copy_from_slice(&piece[c * n..(c + 1) * n]);
        }
        start += n;
    }
}

fn sine(frequency: f64, amplitude: f64, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|n| (amplitude * (TAU * frequency * n as f64 / f64::from(RATE)).sin()) as f32)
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

fn rms(signal: &[f32]) -> f64 {
    (signal
        .iter()
        .map(|&x| f64::from(x) * f64::from(x))
        .sum::<f64>()
        / signal.len() as f64)
        .sqrt()
}

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-300).log10()
}

/// Amplitude of the `frequency` component, by a single DFT bin.
fn tone_amplitude(signal: &[f32], frequency: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (n, &x) in signal.iter().enumerate() {
        let phase = TAU * frequency * n as f64 / f64::from(RATE);
        re += f64::from(x) * phase.cos();
        im += f64::from(x) * phase.sin();
    }
    2.0 * (re * re + im * im).sqrt() / signal.len() as f64
}

fn largest_step(signal: &[f32]) -> f64 {
    signal
        .windows(2)
        .map(|w| f64::from(w[1] - w[0]).abs())
        .fold(0.0, f64::max)
}

#[test]
fn delay_echoes_land_exactly_on_the_sample() {
    for (rate, time_ms, expected_tap) in [
        (48_000, 10.0, 480),
        (48_000, 1.0, 48),
        (48_000, 333.3, 15_998),
        (44_100, 10.0, 441),
        (96_000, 125.0, 12_000),
    ] {
        let mut delay = Delay::new(
            500.0,
            DelayParams {
                time_ms,
                feedback: 0.5,
                mix: 1.0,
            },
        );
        delay.prepare(spec(rate, 2));
        assert_eq!(delay.time_samples(), expected_tap);
        let frames = expected_tap * 5 + 100;
        let mut signal = vec![0.0_f32; 2 * frames];
        signal[0] = 1.0;
        signal[frames + 3] = -0.5;
        run(&mut delay, &mut signal, 2, 480);
        let (left, right) = signal.split_at(frames);
        for n in 0..frames {
            let echo = Some(n).filter(|&m| m > 0 && m % expected_tap == 0);
            let expected_left = echo.map_or(0.0, |m| {
                0.5_f32.powi(i32::try_from(m / expected_tap).unwrap() - 1)
            });
            assert_eq!(
                left[n].to_bits(),
                expected_left.to_bits(),
                "left {n} at {rate}"
            );
            let echo_r = n.checked_sub(3).filter(|&m| m > 0 && m % expected_tap == 0);
            let expected_right = echo_r.map_or(0.0, |m| {
                -0.5 * 0.5_f32.powi(i32::try_from(m / expected_tap).unwrap() - 1)
            });
            assert_eq!(
                right[n].to_bits(),
                expected_right.to_bits(),
                "right {n} at {rate}"
            );
        }
        println!(
            "delay {time_ms} ms at {rate} Hz: echoes at multiples of {expected_tap} samples, \
             bit-exact over {frames} frames"
        );
    }
}

#[test]
fn delay_echoes_decay_for_every_feedback_below_one() {
    for feedback in [0.0_f32, 0.5, 0.9, MAX_FEEDBACK, 1.0, 4.0] {
        let mut delay = Delay::new(
            100.0,
            DelayParams {
                time_ms: 50.0,
                feedback,
                mix: 1.0,
            },
        );
        delay.prepare(spec(RATE, 1));
        let used = delay.params().feedback;
        assert!(used < 1.0, "feedback {feedback} used as {used}");
        // 60 s: 1,200 echoes.
        let frames = 60 * RATE as usize;
        let mut signal = vec![0.0_f32; frames];
        signal[0] = 1.0;
        run(&mut delay, &mut signal, 1, 480);
        let tap = 2400;
        let mut previous = f32::INFINITY;
        for k in 1..frames / tap {
            let echo = signal[k * tap].abs();
            assert!(echo <= previous, "feedback {feedback}: echo {k} grew");
            previous = echo;
        }
        let last = signal[frames - 1200 * 4..]
            .iter()
            .fold(0.0_f32, |a, &x| a.max(x.abs()));
        println!(
            "delay feedback {feedback} (used {used}): echo 1 {:.4}, echo 100 {:.3e}, \
             peak of the last 0.1 s {last:.3e}",
            signal[tap],
            signal[100 * tap]
        );
        assert!(f64::from(last) <= f64::from(used).powi(1100) + 1e-30);
    }
}

#[test]
fn delay_time_change_crossfades_without_click() {
    let mut delay = Delay::new(
        1000.0,
        DelayParams {
            time_ms: 100.0,
            feedback: 0.3,
            mix: 0.5,
        },
    );
    delay.prepare(spec(RATE, 1));
    let mut signal = sine(1000.0, 0.2, 2 * RATE as usize);
    let input_step = largest_step(&signal);
    let change = RATE as usize;
    run(&mut delay, &mut signal[..change], 1, 480);
    delay.set_params(DelayParams {
        time_ms: 250.3,
        feedback: 0.3,
        mix: 0.5,
    });
    run(&mut delay, &mut signal[change..], 1, 480);
    let before = largest_step(&signal[change - 4800..change]);
    let during = largest_step(&signal[change..=change + 960]);
    let after = largest_step(&signal[change + 24_000..]);
    println!(
        "delay 100 -> 250.3 ms: largest step {during:.5} during, {before:.5} before, \
         {after:.5} after, input step {input_step:.5}"
    );
    assert!(during <= before.max(after) * 1.02);
    assert_eq!(delay.time_samples(), 12_014);
}

/// Energy of `signal` in windows of `window` frames, in dB.
fn window_db(signal: &[f32], window: usize) -> Vec<f64> {
    signal
        .chunks(window)
        .map(|w| 10.0 * (w.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>() + 1e-300).log10())
        .collect()
}

/// Seconds for the energy of an impulse response to fall 60 dB below its
/// loudest 50 ms window.
fn decay_60(signal: &[f32]) -> f64 {
    let windows = window_db(signal, 2400);
    let peak = windows.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let last = windows.iter().rposition(|&e| e > peak - 60.0).unwrap_or(0);
    (last + 1) as f64 * 0.05
}

#[test]
fn reverb_tails_decay_and_end_in_exact_zeros() {
    let mut previous_t60 = 0.0;
    for room in [0.0_f32, 0.5, 0.8, 1.0] {
        let mut reverb = Reverb::new(ReverbParams {
            room_size: room,
            damping: 0.5,
            mix: 1.0,
        });
        reverb.prepare(spec(RATE, 2));
        let frames = 60 * RATE as usize;
        let mut signal = vec![0.0_f32; 2 * frames];
        signal[0] = 1.0;
        signal[frames] = 1.0;
        run(&mut reverb, &mut signal, 2, 480);
        let left = &signal[..frames];
        let t60 = decay_60(left);
        // After the build-up (the longest comb, 1,757 samples), every
        // second holds less energy than the one before.
        let seconds = window_db(left, RATE as usize);
        for k in 1..seconds.len() {
            assert!(
                seconds[k] <= seconds[k - 1] || seconds[k] < -600.0,
                "room {room}: second {k} louder than {}",
                k - 1
            );
        }
        let silent_from = left.iter().rposition(|&x| x != 0.0).map_or(0, |p| p + 1);
        println!(
            "reverb room {room}: feedback {:.3}, 60 dB decay {t60:.2} s, first second {:.1} dB, \
             second 10 {:.1} dB, exact zeros from {:.2} s, state normal {}",
            ReverbParams {
                room_size: room,
                ..ReverbParams::default()
            }
            .feedback(),
            seconds[0],
            seconds[10],
            silent_from as f64 / f64::from(RATE),
            reverb.state_is_normal()
        );
        assert!(t60 > previous_t60, "room {room}: {t60} s");
        previous_t60 = t60;
        assert!(reverb.state_is_normal());
        if room < 1.0 {
            assert!(silent_from < frames, "room {room}: the tail never ended");
            assert!(reverb.is_silent());
        } else {
            // Feedback 0.98: exact zeros take longer than the run, but
            // the last second is far below the first.
            assert!(seconds[59] < seconds[0] - 200.0, "{}", seconds[59]);
        }
    }
}

#[test]
fn reverb_stays_bounded_under_loud_noise_at_the_largest_room() {
    let mut reverb = Reverb::new(ReverbParams {
        room_size: 1.0,
        damping: 0.0,
        mix: 1.0,
    });
    reverb.prepare(spec(RATE, 2));
    let frames = 30 * RATE as usize;
    let mut signal = noise(1.0, 2 * frames, 7);
    // Ten seconds of full-scale noise, then silence.
    for c in 0..2 {
        signal[c * frames + 10 * RATE as usize..(c + 1) * frames].fill(0.0);
    }
    run(&mut reverb, &mut signal, 2, 480);
    let r = RATE as usize;
    let peak = signal.iter().fold(0.0_f32, |a, &x| a.max(x.abs()));
    // A loop gain below 1 makes the reverb a stable linear system: under
    // steady noise its level settles instead of growing.
    let early = db(rms(&signal[3 * r..5 * r]));
    let late = db(rms(&signal[8 * r..10 * r]));
    let tail = db(rms(&signal[frames - r..frames]));
    println!(
        "reverb room 1, damping 0, 10 s of full-scale noise: output {early:.2} dBFS RMS over \
         3-5 s, {late:.2} dBFS over 8-10 s, peak {peak:.3}; last second (20 s after) {tail:.1} \
         dBFS"
    );
    assert!(late < early + 0.5);
    assert!(peak.is_finite());
    assert!(tail < late - 60.0);
}

/// Tone bursts (1 kHz, 0.25, 300 ms on with 10 ms raised-cosine fades,
/// 300 ms off) over steady noise. The fades keep the bursts' edges from
/// being broadband clicks, which the suppressor would rightly pass.
fn bursts_over_noise(frames: usize, noise_amplitude: f64) -> (Vec<f32>, Vec<f32>) {
    let tone = sine(1000.0, 0.25, frames);
    let period = 28_800;
    let fade = 480.0;
    let gated: Vec<f32> = tone
        .iter()
        .enumerate()
        .map(|(n, &x)| {
            let t = (n % period) as f64;
            let on = (period / 2) as f64;
            let envelope = if t >= on {
                0.0
            } else {
                let edge = t.min(on - t);
                if edge < fade {
                    0.5 - 0.5 * (std::f64::consts::PI * edge / fade).cos()
                } else {
                    1.0
                }
            };
            (f64::from(x) * envelope) as f32
        })
        .collect();
    let hiss = noise(noise_amplitude, frames, 11);
    let mixed = gated.iter().zip(&hiss).map(|(a, b)| a + b).collect();
    (mixed, hiss)
}

#[test]
fn noise_suppression_reaches_its_reduction_on_steady_noise() {
    let frames = 12 * RATE as usize;
    // Uniform noise of amplitude 0.01: about -45 dBFS RMS.
    let hiss = noise(0.01, frames, 11);
    for reduction in [12.0_f32, 20.0, 30.0] {
        let mut denoise = Denoise::new(DenoiseParams {
            reduction_db: reduction,
            sensitivity_db: 6.0,
        });
        denoise.prepare(spec(RATE, 1));
        let mut output = hiss.clone();
        run(&mut denoise, &mut output, 1, 480);
        let seconds: Vec<f64> = (0..12)
            .map(|s| {
                let w = s * RATE as usize..(s + 1) * RATE as usize;
                db(rms(&output[w.clone()]) / rms(&hiss[w]))
            })
            .collect();
        let settled = db(rms(&output[3 * RATE as usize..]) / rms(&hiss[3 * RATE as usize..]));
        println!(
            "denoise reduction {reduction} dB on noise only: first second {:.1} dB, second \
             second {:.1} dB, from 3 s on {settled:.1} dB",
            seconds[0], seconds[1]
        );
        assert!(settled < -f64::from(reduction) + 2.0, "{settled}");
        assert!(settled > -f64::from(reduction) - 0.5, "{settled}");
        assert!(denoise.state_is_normal());
    }
}

#[test]
fn noise_suppression_removes_noise_between_bursts_and_keeps_the_bursts() {
    let frames = 12 * RATE as usize;
    let (input, hiss) = bursts_over_noise(frames, 0.01);
    let period = 28_800;
    for reduction in [12.0_f32, 20.0, 30.0] {
        let mut denoise = Denoise::new(DenoiseParams {
            reduction_db: reduction,
            sensitivity_db: 6.0,
        });
        denoise.prepare(spec(RATE, 1));
        let latency = denoise.latency();
        let mut output = input.clone();
        run(&mut denoise, &mut output, 1, 480);
        // The last 6 s: 10 periods. Bursts from 100 ms in to 50 ms
        // before they end; gaps from `after` past a burst's end (the
        // gains of the bins a burst opened fall with a 50 ms time
        // constant) to 20 ms before the next one (a frame that holds a
        // burst's onset spreads a little of it over the whole frame);
        // all shifted by the latency.
        let first = frames - 10 * period;
        let gap_drop = |after: usize| {
            let (mut gap_in, mut gap_out) = (0.0, 0.0);
            for p in 0..10 {
                let start = first + p * period + period / 2 + after;
                let end = first + (p + 1) * period - 960;
                gap_in += rms(&hiss[start..end]).powi(2);
                gap_out += rms(&output[start + latency..(end + latency).min(frames)]).powi(2);
            }
            10.0 * (gap_in / gap_out).log10()
        };
        let (mut tone_in, mut tone_out) = (0.0, 0.0);
        for p in 0..10 {
            let burst = first + p * period + 4800..first + p * period + period / 2 - 2400;
            tone_in += tone_amplitude(&input[burst.clone()], 1000.0);
            tone_out += tone_amplitude(&output[burst.start + latency..burst.end + latency], 1000.0);
        }
        let near = gap_drop(4800);
        let far = gap_drop(9600);
        let tone_change = db(tone_out / tone_in);
        println!(
            "denoise reduction {reduction} dB, 1 kHz bursts over noise: noise between bursts \
             {near:.1} dB less from 100 ms after a burst, {far:.1} dB less from 200 ms; bursts \
             {tone_change:+.3} dB"
        );
        assert!(far > f64::from(reduction) * 0.85, "{far}");
        assert!(near > f64::from(reduction) * 0.5, "{near}");
        assert!(tone_change.abs() < 0.5, "{tone_change}");
        assert!(denoise.state_is_normal());
    }
}

#[test]
fn noise_suppression_learns_noise_that_follows_silence() {
    // A source that starts silent (no device stream yet, a muted input,
    // a gate before the suppressor) must not teach the noise floor zero.
    // The noise starts on a hop boundary (2 s) or 16 and 31 samples into
    // a hop (the frame where it starts teaches the first floor, as the
    // first frame after a reset does, ADR-0111), or later in the hop:
    // 100 and 224 (one block) samples in (that frame is skipped).
    let r = RATE as usize;
    let hiss = noise(0.01, 8 * r, 11);
    for (label, silence) in [
        ("one block", 480),
        ("2 s", 2 * r),
        ("2 s and 16 samples", 2 * r + 16),
        ("2 s and 31 samples", 2 * r + 31),
        ("2 s and 100 samples", 2 * r + 100),
    ] {
        let mut denoise = Denoise::new(DenoiseParams {
            reduction_db: 20.0,
            sensitivity_db: 6.0,
        });
        denoise.prepare(spec(RATE, 1));
        let latency = denoise.latency();
        let mut signal = vec![0.0_f32; silence];
        signal.extend_from_slice(&hiss);
        run(&mut denoise, &mut signal, 1, 480);
        // Output `silence + n + latency` is input noise sample `n`.
        let window = |from: usize, to: usize| {
            db(
                rms(&signal[silence + from + latency..silence + to + latency])
                    / rms(&hiss[from..to]),
            )
        };
        let first = window(0, r);
        let second = window(r, 2 * r);
        let third = window(2 * r, 3 * r);
        let settled =
            db(rms(&signal[silence + 4 * r + latency..]) / rms(&hiss[4 * r..8 * r - latency]));
        println!(
            "denoise reduction 20 dB, noise after {label} of silence: first second {first:.1} dB, \
             second {second:.1} dB, third {third:.1} dB, from 4 s {settled:.1} dB"
        );
        assert!(settled < -18.0, "{label}: {settled}");
        // A floor learnt from a frame the noise fills partly starts
        // lower and rises at 5 dB/s: at 31 samples in, 2 dB less than on
        // a hop boundary in the third second (-14.9 against -16.9 dB).
        assert!(third < -14.0, "{label}: {third}");
        assert!(denoise.state_is_normal());
    }
}

#[test]
fn noise_suppression_keeps_its_noise_floor_through_a_mute() {
    // Noise, half a second of digital silence, the same noise again.
    let r = RATE as usize;
    let hiss = noise(0.01, 8 * r, 13);
    let mut signal = hiss.clone();
    signal[4 * r..4 * r + r / 2].fill(0.0);
    let input = signal.clone();
    let mut denoise = Denoise::new(DenoiseParams {
        reduction_db: 20.0,
        sensitivity_db: 6.0,
    });
    denoise.prepare(spec(RATE, 1));
    let latency = denoise.latency();
    run(&mut denoise, &mut signal, 1, 480);
    let before = db(rms(&signal[3 * r + latency..4 * r]) / rms(&input[3 * r..4 * r - latency]));
    // From 1 s after the noise comes back.
    let back = 4 * r + r / 2 + r;
    let after = db(rms(&signal[back + latency..]) / rms(&input[back..8 * r - latency]));
    println!(
        "denoise reduction 20 dB, 0.5 s mute in steady noise: {before:.1} dB before it, {after:.1} \
         dB from 1 s after it"
    );
    assert!(before < -18.0, "{before}");
    assert!(after < -18.0, "{after}");
}

#[test]
fn noise_suppression_latency_equals_the_measured_delay() {
    for rate in [44_100, 48_000, 96_000] {
        let mut denoise = Denoise::new(DenoiseParams {
            reduction_db: 0.0,
            sensitivity_db: 6.0,
        });
        denoise.prepare(spec(rate, 1));
        let frames = 8192;
        let mut signal = vec![0.0_f32; frames];
        signal[1000] = 0.5;
        run(&mut denoise, &mut signal, 1, 480);
        let peak = signal
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
            .map(|(n, _)| n)
            .unwrap();
        println!(
            "denoise at {rate} Hz: latency {} samples, measured {}, peak {:.7}",
            denoise.latency(),
            peak - 1000,
            signal[peak]
        );
        assert_eq!(peak - 1000, denoise.latency());
        assert!((signal[peak] - 0.5).abs() < 1e-6);
    }
}

fn eq_boost() -> EffectConfig {
    EffectConfig::eq(&[BandParams::new(FilterKind::Peaking, 1000.0, 1.0, 12.0)])
}

fn compressor() -> EffectConfig {
    EffectConfig::Compressor(CompressorParams {
        threshold_db: -20.0,
        ratio: 4.0,
        knee_db: 0.0,
        ..CompressorParams::default()
    })
}

fn chain(spec_of: &ChainSpec, channels: usize) -> EffectChain {
    let mut chain = EffectChain::new(spec_of);
    chain.prepare(spec(RATE, channels));
    chain
}

#[test]
fn chain_order_matters() {
    let input = sine(1000.0, 0.1, RATE as usize);
    let mut eq_first = input.clone();
    run(
        &mut chain(&ChainSpec::of(&[eq_boost(), compressor()]), 1),
        &mut eq_first,
        1,
        480,
    );
    let mut compressor_first = input.clone();
    run(
        &mut chain(&ChainSpec::of(&[compressor(), eq_boost()]), 1),
        &mut compressor_first,
        1,
        480,
    );
    let tail = RATE as usize / 2..;
    let a = db(tone_amplitude(&eq_first[tail.clone()], 1000.0));
    let b = db(tone_amplitude(&compressor_first[tail], 1000.0));
    println!(
        "-20 dBFS 1 kHz: EQ (+12 dB) then compressor (-20 dB, 4:1) {a:.2} dBFS, compressor then \
         EQ {b:.2} dBFS"
    );
    // EQ first: -8 dBFS peak goes in, 12 dB over the threshold, 3 dB out
    // over it. Compressor first: -20 dBFS stays, then +12 dB.
    assert!((a - -17.0).abs() < 0.5, "{a}");
    assert!((b - -8.0).abs() < 0.5, "{b}");
}

fn bypassed(effects: &[EffectConfig]) -> ChainSpec {
    ChainSpec {
        slots: effects
            .iter()
            .map(|&effect| SlotSpec {
                effect,
                bypass: true,
                mix: 1.0,
            })
            .collect(),
    }
}

#[test]
fn a_bypassed_slot_passes_its_input_bit_for_bit() {
    let frames = 2 * RATE as usize;
    let input = noise(0.9, 2 * frames, 3);
    // Zero-latency effects: the input itself.
    let mut signal = input.clone();
    let mut zero = chain(
        &bypassed(&[
            eq_boost(),
            compressor(),
            EffectConfig::Reverb(ReverbParams::default()),
            EffectConfig::Delay {
                max_time_ms: 500.0,
                params: DelayParams::default(),
            },
        ]),
        2,
    );
    run(&mut zero, &mut signal, 2, 480);
    assert_eq!(zero.latency(), 0);
    assert!(signal
        .iter()
        .zip(&input)
        .all(|(a, b)| a.to_bits() == b.to_bits()));

    // A limiter (5 ms) and the suppressor: the input, 240 + 512 samples
    // late.
    let mut signal = input.clone();
    let mut latent = chain(
        &bypassed(&[
            EffectConfig::Limiter {
                lookahead_ms: 5.0,
                params: LimiterParams::default(),
            },
            EffectConfig::Denoise(DenoiseParams::default()),
        ]),
        2,
    );
    run(&mut latent, &mut signal, 2, 480);
    let latency = latent.latency();
    assert_eq!(latency, 752);
    for c in 0..2 {
        let (out, inp) = (
            &signal[c * frames..(c + 1) * frames],
            &input[c * frames..(c + 1) * frames],
        );
        assert!(out[..latency].iter().all(|&x| x.to_bits() == 0));
        assert!(out[latency..]
            .iter()
            .zip(inp)
            .all(|(a, b)| a.to_bits() == b.to_bits()));
    }
    println!(
        "bypass: 4 zero-latency effects bit-exact over {frames} stereo frames; limiter and \
         suppressor bit-exact {latency} samples late"
    );
}

#[test]
fn bypass_switched_at_run_time_fades_then_passes_bit_for_bit() {
    let frames = RATE as usize;
    let input = sine(440.0, 0.9, frames);
    let mut chain = chain(
        &ChainSpec::of(&[
            EffectConfig::Limiter {
                lookahead_ms: 5.0,
                params: LimiterParams {
                    ceiling_db: -6.0,
                    ..LimiterParams::default()
                },
            },
            EffectConfig::Reverb(ReverbParams::default()),
        ]),
        1,
    );
    let latency = chain.latency();
    let mut signal = input.clone();
    let switch = frames / 2;
    run(&mut chain, &mut signal[..switch], 1, 480);
    for slot in 0..2 {
        assert!(chain.edit(ChainEdit::Bypass { slot, bypass: true }));
    }
    run(&mut chain, &mut signal[switch..], 1, 480);
    let before = largest_step(&signal[switch - 4800..switch]);
    let during = largest_step(&signal[switch..=switch + 960]);
    let settled = switch + 960;
    let exact = signal[settled..]
        .iter()
        .zip(&input[settled - latency..])
        .all(|(a, b)| a.to_bits() == b.to_bits());
    let after = largest_step(&signal[settled..]);
    println!(
        "bypass on at run time: largest step {during:.5} during the fade, {before:.5} before, \
         {after:.5} after; bit-exact {latency} samples late after 20 ms: {exact}"
    );
    assert!(exact);
    assert!(during <= before.max(after) * 1.02);
    // Back on: the effects were reset, then fade in.
    assert!(chain.edit(ChainEdit::Bypass {
        slot: 0,
        bypass: false
    }));
    assert!(!chain.edit(ChainEdit::Bypass {
        slot: 7,
        bypass: false
    }));
    assert!(!chain.edit(ChainEdit::Params {
        slot: 0,
        params: EffectParams::Reverb(ReverbParams::default()),
    }));
}

#[test]
fn wet_dry_mix_lines_the_dry_signal_up_with_a_latent_effect() {
    // A limiter far below its ceiling is a pure delay; mixed 50/50 with
    // a dry signal aligned to it, an impulse stays one impulse.
    let mut spec_of = ChainSpec::of(&[
        EffectConfig::Limiter {
            lookahead_ms: 5.0,
            params: LimiterParams {
                ceiling_db: 0.0,
                ..LimiterParams::default()
            },
        },
        EffectConfig::Denoise(DenoiseParams {
            reduction_db: 0.0,
            sensitivity_db: 6.0,
        }),
    ]);
    spec_of.slots[0].mix = 0.5;
    spec_of.slots[1].mix = 0.3;
    let mut chain = chain(&spec_of, 1);
    let mut signal = vec![0.0_f32; 4800];
    signal[100] = 0.5;
    run(&mut chain, &mut signal, 1, 480);
    let latency = chain.latency();
    let others = signal
        .iter()
        .enumerate()
        .filter(|&(n, _)| n != 100 + latency)
        .fold(0.0_f32, |a, (_, &x)| a.max(x.abs()));
    println!(
        "wet/dry 0.5 and 0.3 over a limiter and a suppressor: impulse at {} (latency {latency}), \
         {:.7}; largest other sample {others:.2e}",
        100 + latency,
        signal[100 + latency]
    );
    assert_eq!(latency, 240 + 512);
    assert!((signal[100 + latency] - 0.5).abs() < 1e-6);
    assert!(others < 1e-6);
}

#[test]
fn a_slot_mix_blends_the_effect_with_the_dry_signal() {
    let mut spec_of = ChainSpec::of(&[EffectConfig::Delay {
        max_time_ms: 100.0,
        params: DelayParams {
            time_ms: 10.0,
            feedback: 0.0,
            mix: 1.0,
        },
    }]);
    spec_of.slots[0].mix = 0.25;
    let mut chain = chain(&spec_of, 1);
    let mut signal = vec![0.0_f32; 1000];
    signal[0] = 1.0;
    run(&mut chain, &mut signal, 1, 480);
    assert_eq!(signal[0].to_bits(), 0.75_f32.to_bits());
    assert_eq!(signal[480].to_bits(), 0.25_f32.to_bits());
    assert_eq!(signal.iter().filter(|&&x| x != 0.0).count(), 2);
}

#[test]
fn blocks_longer_than_prepared_give_the_same_output() {
    let frames = 48_000;
    let input = noise(0.5, 2 * frames, 5);
    let spec_of = ChainSpec::of(&[
        eq_boost(),
        compressor(),
        EffectConfig::Delay {
            max_time_ms: 300.0,
            params: DelayParams::default(),
        },
        EffectConfig::Reverb(ReverbParams::default()),
        EffectConfig::Denoise(DenoiseParams::default()),
        EffectConfig::Limiter {
            lookahead_ms: 5.0,
            params: LimiterParams::default(),
        },
    ]);
    let mut small = input.clone();
    run(&mut chain(&spec_of, 2), &mut small, 2, 480);
    let mut large = input.clone();
    run(&mut chain(&spec_of, 2), &mut large, 2, 4000);
    assert!(small
        .iter()
        .zip(&large)
        .all(|(a, b)| a.to_bits() == b.to_bits()));
}

#[test]
fn bypass_switched_off_fades_the_effect_back_in_without_click() {
    let frames = RATE as usize;
    let input = sine(440.0, 0.9, frames);
    let mut spec_of = ChainSpec::of(&[EffectConfig::Limiter {
        lookahead_ms: 5.0,
        params: LimiterParams {
            ceiling_db: -6.0,
            ..LimiterParams::default()
        },
    }]);
    spec_of.slots[0].bypass = true;
    let mut chain = chain(&spec_of, 1);
    let mut signal = input.clone();
    // The first sample the reset limiter lets out is the input at the
    // switch: put it on a crest of the sine.
    let switch = frames / 2 + 27;
    run(&mut chain, &mut signal[..switch], 1, 480);
    assert!(chain.edit(ChainEdit::Bypass {
        slot: 0,
        bypass: false
    }));
    run(&mut chain, &mut signal[switch..], 1, 480);
    let latency = chain.latency();
    let before = largest_step(&signal[switch - 4800..switch]);
    let during = largest_step(&signal[switch..=switch + latency + 960]);
    let after = largest_step(&signal[switch + 4800..]);
    println!(
        "bypass off at run time (limiter, -6 dB, 5 ms): largest step {during:.5} while it comes \
         back, {before:.5} before (bypassed), {after:.5} after"
    );
    assert!(during <= before.max(after) * 1.02);
}

#[test]
fn bypass_toggled_twice_before_the_effect_returned_waits_for_it_again() {
    // A suppressor with no reduction is the input one frame late, like
    // the slot's dry line: whichever side the output comes from, it is
    // the input `latency` samples late.
    let frames = RATE as usize;
    let input = sine(440.0, 0.9, frames);
    let mut spec_of = ChainSpec::of(&[EffectConfig::Denoise(DenoiseParams {
        reduction_db: 0.0,
        sensitivity_db: 6.0,
    })]);
    spec_of.slots[0].bypass = true;
    let mut chain = chain(&spec_of, 1);
    let latency = chain.latency();
    let mut signal = input.clone();
    // On, off and on again, 100 samples apart: well inside the wait for
    // the effect's latency after the first switch.
    let switch = frames / 2;
    let edits = [(switch, false), (switch + 100, true), (switch + 200, false)];
    let mut start = 0;
    for (at, bypass) in edits {
        run(&mut chain, &mut signal[start..at], 1, 480);
        assert!(chain.edit(ChainEdit::Bypass { slot: 0, bypass }));
        start = at;
    }
    run(&mut chain, &mut signal[start..], 1, 480);
    let deviation = signal[latency..]
        .iter()
        .zip(&input)
        .map(|(a, b)| f64::from(a - b).abs())
        .fold(0.0, f64::max);
    let during = largest_step(&signal[switch..switch + 4800]);
    let before = largest_step(&signal[switch - 4800..switch]);
    println!(
        "bypass on, off and on 100 samples apart (suppressor, no reduction): largest deviation \
         from the input {latency} samples late {deviation:.2e}; largest step {during:.5} after the \
         switches, {before:.5} before"
    );
    assert!(deviation < 1e-5, "{deviation}");
}

#[test]
fn edits_the_running_chain_cannot_apply_are_refused() {
    use openrecord_audio::effects::chain::MAX_SLOTS;
    use openrecord_audio::effects::eq::MAX_BANDS;

    // A spec longer than a chain runs: its extra slots take no edit.
    let mut long = ChainSpec::of(&vec![eq_boost(); MAX_SLOTS + 2]);
    let mut running = chain(&long, 1);
    assert_eq!(running.slots().len(), MAX_SLOTS);
    for slot in [MAX_SLOTS, MAX_SLOTS + 1] {
        for edit in [
            ChainEdit::Bypass { slot, bypass: true },
            ChainEdit::Mix { slot, mix: 0.5 },
        ] {
            assert!(!long.apply(edit), "{edit:?}");
            assert!(!running.edit(edit), "{edit:?}");
        }
    }
    assert!(long.apply(ChainEdit::Mix {
        slot: MAX_SLOTS - 1,
        mix: 0.5
    }));
    // An EQ band past the last one is no band.
    let band = |index| ChainEdit::Params {
        slot: 0,
        params: EffectParams::EqBand {
            index,
            band: Some(BandParams::new(FilterKind::Peaking, 500.0, 1.0, 3.0)),
        },
    };
    assert!(!long.apply(band(MAX_BANDS)));
    assert!(!running.edit(band(MAX_BANDS)));
    assert!(long.apply(band(MAX_BANDS - 1)));
    assert!(running.edit(band(MAX_BANDS - 1)));
}

#[test]
fn noise_suppression_keeps_a_tone_that_comes_first() {
    // Tone bursts over noise from the first sample, and after 2 s of
    // digital silence: the floor is learnt from the first frame, which
    // holds half a frame of the sound, so the first burst loses a little;
    // later bursts are kept. A source that starts silent is treated as
    // one that starts with sound: the same output, bit for bit, 2 s later
    // (ADR-0111).
    let r = RATE as usize;
    let period = 28_800;
    let mut from_start: Option<Vec<f32>> = None;
    for (label, lead) in [
        ("from sample 0", 0),
        ("after 2 s of silence", 2 * r),
        ("after 2 s and 31 samples of silence", 2 * r + 31),
        ("after 2 s and 100 samples of silence", 2 * r + 100),
        ("after 2 s and 200 samples of silence", 2 * r + 200),
    ] {
        let (bursts, _) = bursts_over_noise(6 * r, 0.01);
        let mut input = vec![0.0_f32; lead];
        input.extend_from_slice(&bursts);
        let mut denoise = Denoise::new(DenoiseParams {
            reduction_db: 20.0,
            sensitivity_db: 6.0,
        });
        denoise.prepare(spec(RATE, 1));
        let latency = denoise.latency();
        let mut output = input.clone();
        run(&mut denoise, &mut output, 1, 480);
        let change = |from: usize, to: usize| {
            let tone_in = tone_amplitude(&input[lead + from..lead + to], 1000.0);
            let tone_out =
                tone_amplitude(&output[lead + from + latency..lead + to + latency], 1000.0);
            db(tone_out / tone_in)
        };
        let first = [change(0, 2400), change(2400, 7200), change(4800, 12_000)];
        let fourth = change(3 * period + 4800, 3 * period + 12_000);
        println!(
            "denoise reduction 20 dB, 1 kHz bursts over noise {label}: first burst {:+.2} dB over \
             0-50 ms, {:+.2} dB over 50-150 ms, {:+.2} dB over 100-250 ms; fourth burst {fourth:+.2} dB",
            first[0], first[1], first[2]
        );
        // From 100 and 200 samples into a hop the frame where the sound
        // starts is skipped, and the next one, which holds the start of
        // the sound in its older half, teaches the first floor, a little
        // of the burst with it (a known limit).
        let first_limit = if lead % 256 < 32 { 0.5 } else { 1.5 };
        assert!(
            first.iter().all(|c| c.abs() < first_limit),
            "{label}: {first:?}"
        );
        assert!(fourth.abs() < 0.5, "{label}: {fourth}");
        assert!(output[..lead].iter().all(|&x| x == 0.0), "{label}");
        match &from_start {
            None => from_start = Some(output),
            Some(reference) if lead % 256 == 0 => {
                let same = reference
                    .iter()
                    .zip(&output[lead..])
                    .all(|(a, b)| a.to_bits() == b.to_bits());
                assert!(same, "{label}: not the output from sample 0, delayed");
            }
            Some(_) => {}
        }
    }
}

#[test]
fn noise_suppression_after_silence_keeps_the_floor_it_had_learnt() {
    // Noise, 1 s of digital silence, then a tone burst over the same
    // noise: the floor learnt before the silence is kept, so the burst
    // passes and the noise after it is reduced at once.
    let r = RATE as usize;
    let hiss = noise(0.01, 6 * r, 21);
    let tone = sine(1000.0, 0.25, r / 2);
    let mut input = hiss.clone();
    input[3 * r..4 * r].fill(0.0);
    for (n, x) in tone.iter().enumerate() {
        input[4 * r + n] += x;
    }
    let mut denoise = Denoise::new(DenoiseParams {
        reduction_db: 20.0,
        sensitivity_db: 6.0,
    });
    denoise.prepare(spec(RATE, 1));
    let latency = denoise.latency();
    let mut output = input.clone();
    run(&mut denoise, &mut output, 1, 480);
    let burst = 4 * r + 2400..4 * r + r / 2 - 2400;
    let tone_change = db(tone_amplitude(
        &output[burst.start + latency..burst.end + latency],
        1000.0,
    ) / tone_amplitude(&input[burst.clone()], 1000.0));
    let after = 4 * r + r / 2 + 4800..6 * r - latency;
    let noise_change =
        db(rms(&output[after.start + latency..after.end + latency]) / rms(&hiss[after.clone()]));
    println!(
        "denoise reduction 20 dB, a burst 1 s after a mute in steady noise: burst \
         {tone_change:+.3} dB, noise after it {noise_change:.1} dB"
    );
    assert!(tone_change.abs() < 0.5, "{tone_change}");
    assert!(noise_change < -15.0, "{noise_change}");
    assert!(denoise.state_is_normal());
}

#[test]
fn a_non_finite_sample_is_silenced_before_it_reaches_an_effect() {
    let frames = RATE as usize / 2;
    let input = sine(440.0, 0.5, frames);
    let spec_of = ChainSpec::of(&[
        eq_boost(),
        compressor(),
        EffectConfig::Reverb(ReverbParams::default()),
    ]);
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut broken = input.clone();
        broken[1000] = bad;
        let mut silenced = input.clone();
        silenced[1000] = 0.0;
        run(&mut chain(&spec_of, 1), &mut broken, 1, 480);
        run(&mut chain(&spec_of, 1), &mut silenced, 1, 480);
        assert!(broken.iter().all(|x| x.is_finite()), "{bad}");
        // Exactly as if the sample had been silence.
        assert!(
            broken
                .iter()
                .zip(&silenced)
                .all(|(a, b)| a.to_bits() == b.to_bits()),
            "{bad}"
        );
    }
}

#[test]
fn an_effect_that_overflows_is_silenced_before_the_next_one() {
    // A 1 kHz burst near the largest f32 through two +12 dB EQs: the first
    // EQ's output overflows to infinity. Without silencing between slots,
    // the second EQ would keep a NaN in its state for good.
    let frames = 2 * RATE as usize;
    let clean = sine(1000.0, 0.1, frames);
    let loud = sine(1000.0, 3.0e38, frames);
    let mut signal = clean.clone();
    signal[4800..4900].copy_from_slice(&loud[4800..4900]);
    let spec_of = ChainSpec::of(&[eq_boost(), eq_boost()]);
    run(&mut chain(&spec_of, 1), &mut signal, 1, 480);
    let mut reference = clean.clone();
    run(&mut chain(&spec_of, 1), &mut reference, 1, 480);
    assert!(signal.iter().all(|x| x.is_finite()));
    let tail = RATE as usize..;
    let (out, expected) = (
        db(tone_amplitude(&signal[tail.clone()], 1000.0)),
        db(tone_amplitude(&reference[tail], 1000.0)),
    );
    println!("after an overflow in the first of two EQs: {out:.3} dBFS, {expected:.3} without it");
    assert!((out - expected).abs() < 0.01, "{out} against {expected}");
}

fn limiter_5ms() -> EffectConfig {
    EffectConfig::Limiter {
        lookahead_ms: 5.0,
        params: LimiterParams::default(),
    }
}

#[test]
fn a_replacing_chain_fades_in_over_the_one_it_replaces() {
    // A boosting EQ (no latency) replaced by a limiter that a 0.5 tone
    // does not engage (240 samples of lookahead), at block 10.
    let old_spec = ChainSpec::of(&[eq_boost()]);
    let new_spec = ChainSpec::of(&[limiter_5ms()]);
    let signal = sine(440.0, 0.5, 48_000);
    let switch = 4800;
    let (hold, length) = (240, 960);

    let mut old_alone = signal.clone();
    run(&mut chain(&old_spec, 1), &mut old_alone, 1, 480);
    let mut new_alone = signal[switch..].to_vec();
    run(&mut chain(&new_spec, 1), &mut new_alone, 1, 480);

    let mut output = signal.clone();
    let mut old = chain(&old_spec, 1);
    run(&mut old, &mut output[..switch], 1, 480);
    let mut new = chain(&new_spec, 1);
    assert!(new.fade_in(Some(Box::new(old))).is_none());
    let mut collected = Vec::new();
    for (k, piece) in output[switch..].chunks_mut(480).enumerate() {
        new.process(&mut AudioBlockMut::new(piece, 1).unwrap());
        if new.take_replaced().is_some() {
            collected.push(k);
        }
    }
    // The fade ends in block 2 (samples 960 to 1439 hold its end at
    // 1200); the replaced chain is handed back after it, once.
    assert_eq!(collected, [2]);
    assert!(!new.is_fading_in());

    let after = &output[switch..];
    // The replaced chain alone, bit for bit, for the new one's latency.
    assert!(after[..hold]
        .iter()
        .zip(&old_alone[switch..switch + hold])
        .all(|(a, b)| a.to_bits() == b.to_bits()));
    // The new chain alone, bit for bit, from the block after the fade.
    assert!(after[1440..]
        .iter()
        .zip(&new_alone[1440..])
        .all(|(a, b)| a.to_bits() == b.to_bits()));
    // No click: the fade steps no further than the louder tone does.
    let tone = largest_step(&old_alone);
    let fade = largest_step(&output[switch - 1..=switch + hold + length]);
    println!(
        "EQ replaced by a limiter: {hold} samples of the EQ, then a {length}-sample fade; largest \
         step {fade:.5} (the EQ's tone {tone:.5}); bit-exact on both sides"
    );
    assert!(fade <= 1.5 * tone, "{fade} against {tone}");

    // A chain for another channel count, or not prepared, does not fade.
    let mut stereo = chain(&new_spec, 2);
    assert!(stereo
        .fade_in(Some(Box::new(chain(&old_spec, 1))))
        .is_some());
    assert!(!stereo.is_fading_in());
    let mut unprepared = EffectChain::new(&new_spec);
    assert!(unprepared
        .fade_in(Some(Box::new(chain(&old_spec, 1))))
        .is_some());
    assert!(!unprepared.is_fading_in());
}
