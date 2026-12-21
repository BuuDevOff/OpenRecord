//! Robustness of the whole engine on simulated devices (TASK 6.11, 6.1u):
//! digital silence, signals far over full scale, channel isolation, a
//! sample-rate change in the middle of a session, failing and vanishing
//! devices, and an engine rebuilt from its plan after a crash.
//!
//! Every test runs the production configuration (drift correction on,
//! so every source goes through the resampler) unless it says otherwise,
//! over [`robust::Harness`]: hand-built devices whose waves are functions
//! of the media-clock capture time, so the expected output is known
//! exactly. Run with `--nocapture` to see the measured figures.

#[path = "support/robust.rs"]
mod robust;

use openrecord_application::ports::audio::StreamEnd;
use openrecord_application::ports::audio_engine::{
    AudioEnginePort, GraphPlan, MeterReading, MeterTarget, NodeKey, NodeKind, SourceKey,
    SourceStatus, TapConfig, TapId,
};
use openrecord_application::ports::capture::CapturedAudioFrame;
use openrecord_audio::effects::biquad::{BandParams, FilterKind};
use openrecord_audio::effects::chain::{ChainSpec, EffectConfig};
use openrecord_audio::effects::compressor::CompressorParams;
use openrecord_audio::effects::delay::DelayParams;
use openrecord_audio::effects::denoise::DenoiseParams;
use openrecord_audio::effects::gate::GateParams;
use openrecord_audio::effects::limiter::LimiterParams;
use openrecord_audio::effects::reverb::ReverbParams;
use openrecord_audio::testing::fake_backend::default_format;
use openrecord_audio::testing::signal::goertzel_amplitude;
use openrecord_audio::AudioEngineConfig;
use openrecord_domain::audio_routing::{BusId, BusKind};
use openrecord_domain::ids::{AudioTrackId, DestinationId};
use openrecord_media_core::{ChannelLayout, MediaClock};
use robust::{link, node, pts_seconds, Harness, Spec, Wave, BLOCK, ENGINE_RATE};

const A: SourceKey = SourceKey(1);
const B: SourceKey = SourceKey(2);
const C: SourceKey = SourceKey(3);
const MASTER: NodeKey = NodeKey::Bus(BusId::from_raw(100));
const SURROUND: NodeKey = NodeKey::Bus(BusId::from_raw(101));
const T1: AudioTrackId = AudioTrackId::from_raw(1);
const T2: AudioTrackId = AudioTrackId::from_raw(2);
const T3: AudioTrackId = AudioTrackId::from_raw(3);
const STREAM: DestinationId = DestinationId::from_raw(7);

fn input(key: SourceKey) -> NodeKey {
    NodeKey::Input(key)
}

fn track(id: AudioTrackId) -> NodeKey {
    NodeKey::Track(id)
}

/// Every effect the engine has, on one chain.
fn every_effect() -> ChainSpec {
    ChainSpec::of(&[
        EffectConfig::eq(&[BandParams::new(FilterKind::Peaking, 900.0, 1.0, 6.0)]),
        EffectConfig::Compressor(CompressorParams::default()),
        EffectConfig::Gate(GateParams::default()),
        EffectConfig::Limiter {
            lookahead_ms: 5.0,
            params: LimiterParams::default(),
        },
        EffectConfig::Delay {
            max_time_ms: 500.0,
            params: DelayParams::default(),
        },
        EffectConfig::Reverb(ReverbParams::default()),
        EffectConfig::Denoise(DenoiseParams::default()),
    ])
}

/// Three inputs (one panned and boosted), a stereo Master bus, a 5.1
/// submix, a stereo, a mono and a 5.1 track, and a destination mix.
fn wide_graph() -> GraphPlan {
    let mut boosted = node(input(A), NodeKind::Input, ChannelLayout::Stereo, 2.0);
    boosted.pan = -0.4;
    GraphPlan {
        nodes: vec![
            boosted,
            node(input(B), NodeKind::Input, ChannelLayout::Stereo, 1.0),
            node(input(C), NodeKind::Input, ChannelLayout::Stereo, 0.7),
            node(
                MASTER,
                NodeKind::Bus(BusKind::Master),
                ChannelLayout::Stereo,
                0.8,
            ),
            node(
                SURROUND,
                NodeKind::Bus(BusKind::Submix),
                ChannelLayout::FivePointOne,
                1.0,
            ),
            node(track(T1), NodeKind::Track, ChannelLayout::Stereo, 1.0),
            node(track(T2), NodeKind::Track, ChannelLayout::Mono, 1.5),
            node(track(T3), NodeKind::Track, ChannelLayout::FivePointOne, 1.0),
            node(
                NodeKey::Destination(STREAM),
                NodeKind::Destination,
                ChannelLayout::Stereo,
                1.0,
            ),
        ],
        connections: vec![
            link(input(A), MASTER, 1.0),
            link(input(B), MASTER, 0.5),
            link(input(C), MASTER, 1.0),
            link(input(A), SURROUND, 1.0),
            link(input(C), SURROUND, 0.5),
            link(MASTER, track(T1), 1.0),
            link(input(B), track(T2), 2.0),
            link(SURROUND, track(T3), 1.0),
            link(MASTER, NodeKey::Destination(STREAM), 0.5),
        ],
    }
}

/// Three sources over every kind of endpoint: 48 kHz loopback, 44.1 kHz
/// microphone 150 ppm fast with jittered timestamps, 96 kHz 5.1 loopback.
fn wide_specs(waves: &[Wave]) -> [Spec; 3] {
    [
        Spec::loopback("a48", waves),
        Spec::capture("b44", 44_100, 150.0, waves).with_jitter(500_000, 7),
        Spec {
            channels: 6,
            ..Spec::loopback("c96", waves).at_rate(96_000)
        },
    ]
}

fn wide_nodes() -> Vec<NodeKey> {
    wide_graph().nodes.iter().map(|n| n.key).collect()
}

fn wide_taps() -> [TapId; 5] {
    [
        TapId::Master,
        TapId::Track(T1),
        TapId::Track(T2),
        TapId::Track(T3),
        TapId::Destination(STREAM),
    ]
}

/// Samples of an interleaved `f32` tap frame.
fn tap_samples(frame: &CapturedAudioFrame) -> Vec<f32> {
    frame
        .frame
        .data
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect()
}

fn reading(readings: &[MeterReading], target: MeterTarget) -> MeterReading {
    *readings
        .iter()
        .find(|r| r.target == target)
        .unwrap_or_else(|| panic!("no meter for {target:?}"))
}

/// Not +0.0, bit for bit (a -0.0 counts as a difference).
fn non_zero_bits(samples: &[f32]) -> usize {
    samples.iter().filter(|s| s.to_bits() != 0).count()
}

#[test]
fn digital_silence_stays_bit_exact_zero_on_every_node_and_tap() {
    let specs = wide_specs(&[Wave::Silence]);
    let mut h = Harness::new(&AudioEngineConfig::default(), &specs);
    let sources = [specs[0].plan(1), specs[1].plan(2), specs[2].plan(3)];
    h.apply(&sources, &wide_graph());
    // Effects with make-up gain, lookahead, feedback and spectral
    // processing on the Master bus and the mono track.
    h.engine
        .set_effect_chain(MASTER, Some(every_effect()))
        .unwrap();
    h.engine
        .set_effect_chain(track(T2), Some(every_effect()))
        .unwrap();
    let taps: Vec<_> = wide_taps()
        .into_iter()
        .map(|tap| {
            h.engine
                .open_tap(tap, TapConfig { queue_blocks: 2000 })
                .unwrap()
        })
        .collect();
    h.run(300);
    for tap in &taps {
        while tap.frames.try_recv().is_ok() {}
    }

    let mut blocks = 0;
    for _ in 0..1000 {
        h.step();
        for key in wide_nodes() {
            for channel in h.output(key) {
                assert_eq!(non_zero_bits(&channel), 0, "{key:?} is not +0.0");
            }
        }
        blocks += 1;
    }
    let mut frames = 0;
    for tap in &taps {
        for frame in tap.frames.try_iter() {
            assert_eq!(non_zero_bits(&tap_samples(&frame)), 0, "tap {:?}", tap.tap);
            frames += 1;
        }
    }
    assert_eq!(frames, 5 * blocks);
    for key in [A, B, C] {
        let source = h.source(key);
        assert_eq!(source.status, SourceStatus::Running, "{source:?}");
        assert!(source.sync.corrected, "{source:?}");
        assert!(source.frames > 0, "{source:?}");
    }
    let mut readings = Vec::new();
    h.engine.meters().read(&mut readings);
    for r in &readings {
        assert_eq!(r.clipped_samples, 0, "{r:?}");
        for channel in 0..usize::from(r.channels) {
            assert_eq!(r.peak_dbfs[channel], f32::NEG_INFINITY, "{r:?}");
        }
    }
    println!("{blocks} blocks on 9 nodes and {frames} tap frames: every sample +0.0");
}

#[test]
fn after_a_tone_ends_every_node_returns_to_bit_exact_zero() {
    // Every source plays a 1 kHz tone for 3 s, then digital silence.
    let specs = wide_specs(&[Wave::Burst {
        freq: 1000.0,
        amplitude: 0.5,
        until_s: 3.0,
    }]);
    let mut h = Harness::new(&AudioEngineConfig::default(), &specs);
    let sources = [specs[0].plan(1), specs[1].plan(2), specs[2].plan(3)];
    h.apply(&sources, &wide_graph());
    // Effects with a finite memory (no delay or reverb feedback) on the
    // Master bus.
    h.engine
        .set_effect_chain(
            MASTER,
            Some(ChainSpec::of(&[
                EffectConfig::eq(&[BandParams::new(FilterKind::Peaking, 900.0, 1.0, 6.0)]),
                EffectConfig::Compressor(CompressorParams::default()),
                EffectConfig::Limiter {
                    lookahead_ms: 5.0,
                    params: LimiterParams::default(),
                },
            ])),
        )
        .unwrap();
    let mut loud = false;
    let mut last_non_zero = None;
    // 20 s: the tone, then 17 s of silence.
    for _ in 0..2000 {
        let pts = h.step();
        let mut any = false;
        for key in wide_nodes() {
            for channel in h.output(key) {
                any |= non_zero_bits(&channel) > 0;
            }
        }
        loud |= any;
        if any {
            last_non_zero = Some(pts);
        }
    }
    assert!(loud, "the tone reached the graph");
    #[allow(clippy::cast_possible_wrap)]
    let block = BLOCK as i64;
    let tail_s = pts_seconds(last_non_zero.unwrap() + block, h.origin_ns) - 3.0;
    println!(
        "every node is +0.0 from {:.1} ms after the tone ends",
        tail_s * 1e3
    );
    // The resampler's sinc, the EQ's poles and the limiter's lookahead
    // ring on for a moment; nothing stays above zero for a second.
    assert!(tail_s < 1.0, "{tail_s}");
}

#[test]
#[allow(clippy::too_many_lines)]
fn a_signal_far_over_full_scale_passes_unchanged_is_flagged_and_never_wraps() {
    // +12 dBFS into a +6 dB fader (+18 dBFS), and a sine of amplitude
    // one million on its own track.
    let specs = [
        Spec::loopback(
            "hot",
            &[Wave::Sine {
                freq: 1000.0,
                amplitude: 4.0,
            }],
        ),
        Spec::capture(
            "huge",
            44_100,
            -80.0,
            &[Wave::Sine {
                freq: 440.0,
                amplitude: 1.0e6,
            }],
        ),
    ];
    let mut h = Harness::new(&AudioEngineConfig::default(), &specs);
    let graph = GraphPlan {
        nodes: vec![
            node(input(A), NodeKind::Input, ChannelLayout::Stereo, 2.0),
            node(input(B), NodeKind::Input, ChannelLayout::Stereo, 1.0),
            node(track(T1), NodeKind::Track, ChannelLayout::Stereo, 1.0),
            node(track(T2), NodeKind::Track, ChannelLayout::Mono, 1.0),
        ],
        connections: vec![
            link(input(A), track(T1), 1.0),
            link(input(B), track(T2), 1.0),
        ],
    };
    h.apply(&[specs[0].plan(1), specs[1].plan(2)], &graph);
    let tap = h
        .engine
        .open_tap(TapId::Track(T1), TapConfig { queue_blocks: 1000 })
        .unwrap();
    h.run(200);
    while tap.frames.try_recv().is_ok() {}
    let meters = h.engine.meters();
    let mut readings = Vec::new();
    meters.read(&mut readings);

    let (mut peak, mut huge_peak) = (0.0_f32, 0.0_f32);
    let (mut clipped, mut sign_checked) = (0_u64, 0_u64);
    let mut track_samples = Vec::new();
    for _ in 0..500 {
        let pts = h.step();
        let hot = h.output(track(T1));
        let huge = h.output(track(T2));
        for n in 0..BLOCK {
            #[allow(clippy::cast_possible_wrap)]
            let seconds = pts_seconds(pts + n as i64, h.origin_ns);
            let ideal = Wave::Sine {
                freq: 1000.0,
                amplitude: 8.0,
            }
            .sine_at(seconds);
            for channel in &hot {
                let sample = channel[n];
                assert!(sample.is_finite());
                peak = peak.max(sample.abs());
                clipped += u64::from(sample.abs() >= 1.0);
                // Far from the zero crossings, the sign is the tone's:
                // a wrapped sample would come out with the other sign.
                if ideal.abs() > 2.0 {
                    assert_eq!(
                        sample.is_sign_positive(),
                        ideal > 0.0,
                        "sample {sample} where the tone is {ideal}"
                    );
                    sign_checked += 1;
                }
            }
            assert!(huge[0][n].is_finite());
            huge_peak = huge_peak.max(huge[0][n].abs());
        }
        track_samples.extend(hot[0].iter().zip(&hot[1]).flat_map(|(l, r)| [*l, *r]));
    }
    meters.read(&mut readings);
    let hot_meter = reading(&readings, MeterTarget::Track(T1));
    let input_meter = reading(&readings, MeterTarget::Source(A));
    let huge_meter = reading(&readings, MeterTarget::Track(T2));
    println!(
        "hot track: peak {peak} ({:?} dBFS), {clipped} samples at or over full scale",
        hot_meter.peak_dbfs
    );
    println!(
        "huge track: peak {huge_peak}, meter {:?}",
        huge_meter.peak_dbfs
    );
    // +18.06 dBFS, through the resampler (drift correction on).
    assert!((peak - 8.0).abs() < 0.01, "{peak}");
    assert!(
        (hot_meter.peak_dbfs[0] - 18.06).abs() < 0.02,
        "{hot_meter:?}"
    );
    assert!(
        (input_meter.peak_dbfs[0] - 18.06).abs() < 0.02,
        "{input_meter:?}"
    );
    assert_eq!(hot_meter.clipped_samples, clipped);
    assert_eq!(hot_meter.blocks, 500);
    assert!(sign_checked > 100_000, "{sign_checked}");
    // A mono track of a stereo source: both sides at half, summed.
    assert!((huge_peak / 1.0e6 - 1.0).abs() < 1e-3, "{huge_peak}");
    assert!(
        (huge_meter.peak_dbfs[0] - 120.0).abs() < 0.01,
        "{huge_meter:?}"
    );
    // The tap carries the same samples as the node, over full scale.
    let tapped: Vec<f32> = tap
        .frames
        .try_iter()
        .flat_map(|f| tap_samples(&f))
        .collect();
    assert_eq!(tapped, track_samples);
}

/// Left only at 48 kHz (balance 0.6 to the right), right only from a
/// 44.1 kHz microphone 200 ppm slow; `mute` silences one of them.
fn isolation_rig(mute: Option<SourceKey>) -> Harness {
    let left = Wave::Sine {
        freq: 1000.0,
        amplitude: 0.5,
    };
    let right = Wave::Sine {
        freq: 1500.0,
        amplitude: 0.5,
    };
    let quiet = |key, wave| {
        if mute == Some(key) {
            Wave::Silence
        } else {
            wave
        }
    };
    let specs = [
        Spec::loopback("left", &[quiet(A, left), Wave::Silence]),
        Spec::capture("right", 44_100, -200.0, &[Wave::Silence, quiet(B, right)])
            .with_jitter(500_000, 11),
    ];
    let h = Harness::new(&AudioEngineConfig::default(), &specs);
    let mut panned = node(input(A), NodeKind::Input, ChannelLayout::Stereo, 1.0);
    panned.pan = 0.6;
    let graph = GraphPlan {
        nodes: vec![
            panned,
            node(input(B), NodeKind::Input, ChannelLayout::Stereo, 1.0),
            node(
                MASTER,
                NodeKind::Bus(BusKind::Master),
                ChannelLayout::Stereo,
                1.0,
            ),
            node(track(T1), NodeKind::Track, ChannelLayout::Stereo, 1.0),
            node(track(T2), NodeKind::Track, ChannelLayout::Stereo, 1.0),
        ],
        connections: vec![
            link(input(A), MASTER, 1.0),
            link(input(B), MASTER, 1.0),
            link(input(A), track(T1), 1.0),
            link(input(B), track(T2), 1.0),
        ],
    };
    h.apply(&[specs[0].plan(1), specs[1].plan(2)], &graph);
    // An EQ and a compressor on each track: per-channel processing with
    // memory and a level detector.
    let chain = ChainSpec::of(&[
        EffectConfig::eq(&[BandParams::new(FilterKind::Peaking, 1200.0, 0.7, 4.0)]),
        EffectConfig::Compressor(CompressorParams::default()),
    ]);
    h.engine
        .set_effect_chain(track(T1), Some(chain.clone()))
        .unwrap();
    h.engine.set_effect_chain(track(T2), Some(chain)).unwrap();
    h
}

#[test]
fn each_channel_and_each_source_stays_isolated() {
    // Three engines in lockstep: both sources, A silenced, B silenced.
    // Same devices, same jitter, so whatever differs is crosstalk.
    let mut both = isolation_rig(None);
    let mut without_a = isolation_rig(Some(A));
    let mut without_b = isolation_rig(Some(B));
    let mut t1 = Vec::new();
    let mut t2 = Vec::new();
    for block in 0..500 {
        both.step();
        without_a.step();
        without_b.step();
        if block < 300 {
            continue;
        }
        let (a, b) = (both.output(track(T1)), both.output(track(T2)));
        // The silent side of each track is exactly zero.
        assert_eq!(non_zero_bits(&a[1]), 0, "right side of the left-only track");
        assert_eq!(non_zero_bits(&b[0]), 0, "left side of the right-only track");
        // Each track is bit for bit what it is without the other source.
        assert_eq!(a, without_b.output(track(T1)), "A's track hears B");
        assert_eq!(b, without_a.output(track(T2)), "B's track hears A");
        // Each side of the Master bus is its one source's side alone.
        let master = both.output(MASTER);
        assert_eq!(master[0], both.output(input(A))[0]);
        assert_eq!(master[1], both.output(input(B))[1]);
        assert_eq!(master[0], without_b.output(MASTER)[0]);
        assert_eq!(master[1], without_a.output(MASTER)[1]);
        t1.extend_from_slice(&a[0]);
        t2.extend_from_slice(&b[1]);
    }
    let level = |samples: &[f32], freq: f64| goertzel_amplitude(samples, freq, 48_000);
    println!(
        "track 1 left: 1 kHz at {:.4}, 1.5 kHz at {:.2e}; track 2 right: 1.5 kHz at {:.4}, \
         1 kHz at {:.2e} (leakage of the track's own tone in a 2 s window)",
        level(&t1, 1000.0),
        level(&t1, 1500.0),
        level(&t2, 1500.0),
        level(&t2, 1000.0)
    );
    assert!(level(&t1, 1000.0) > 0.1);
    assert!(level(&t2, 1500.0) > 0.1);
}

/// Left channel of `key` in the last block, with the pts of each sample.
fn left_with_pts(h: &Harness, key: NodeKey, pts: i64, out: &mut Vec<(i64, f32)>) {
    let block = h.output(key);
    #[allow(clippy::cast_possible_wrap)]
    out.extend(
        block[0]
            .iter()
            .enumerate()
            .map(|(n, s)| (pts + n as i64, *s)),
    );
}

fn rms(values: impl Iterator<Item = f64>) -> f64 {
    let (sum, count) = values.fold((0.0, 0_u32), |(s, c), v| (s + v * v, c + 1));
    (sum / f64::from(count.max(1))).sqrt()
}

/// One input into one stereo track at unity.
fn one_track_graph() -> GraphPlan {
    GraphPlan {
        nodes: vec![
            node(input(A), NodeKind::Input, ChannelLayout::Stereo, 1.0),
            node(track(T1), NodeKind::Track, ChannelLayout::Stereo, 1.0),
        ],
        connections: vec![link(input(A), track(T1), 1.0)],
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn a_sample_rate_change_mid_session_resamples_without_a_glitch_beyond_the_reopen_gap() {
    let tone = Wave::Sine {
        freq: 440.0,
        amplitude: 0.5,
    };
    let spec = Spec::loopback("speakers", &[tone]);
    let mut h = Harness::new(&AudioEngineConfig::default(), std::slice::from_ref(&spec));
    h.apply(&[spec.plan(1)], &one_track_graph());
    let tap = h
        .engine
        .open_tap(TapId::Track(T1), TapConfig { queue_blocks: 2000 })
        .unwrap();
    let mut out = Vec::new();
    let mut changes = Vec::new();
    // 3 s at 48 kHz, 3 s at 44.1 kHz, 3 s at 96 kHz 5.1, 3 s at 48 kHz.
    let formats = [(44_100, 2), (96_000, 6), (48_000, 2)];
    for phase in 0..=formats.len() {
        if phase > 0 {
            let (rate, channels) = formats[phase - 1];
            changes.push((h.clock.now().ticks, rate));
            h.backend
                .set_format("speakers", default_format(rate, channels));
        }
        for _ in 0..300 {
            let pts = h.step();
            left_with_pts(&h, track(T1), pts, &mut out);
        }
    }
    let source = h.source(A);
    assert_eq!(source.reopens, 3, "{source:?}");
    assert_eq!(source.format.unwrap().sample_rate, 48_000);

    // A 5.1 device without a channel mask puts the tone on every channel;
    // the downmix to the stereo input gives 1 + 0.707 + 0.707.
    let gain_at = |pts: i64| {
        #[allow(clippy::cast_precision_loss)]
        let ns = pts as f64 * 1e9 / ENGINE_RATE;
        #[allow(clippy::cast_precision_loss)]
        let in_51 = ns >= changes[1].0 as f64 && ns < changes[2].0 as f64;
        if in_51 {
            1.0 + std::f64::consts::SQRT_2
        } else {
            1.0
        }
    };
    let error = |(pts, sample): (i64, f32)| {
        f64::from(sample) - gain_at(pts) * tone.sine_at(pts_seconds(pts, h.origin_ns))
    };
    let first = out[0].0;
    let at = |seconds: f64| {
        #[allow(clippy::cast_possible_truncation)]
        let pts = first + (seconds * ENGINE_RATE) as i64;
        usize::try_from(pts - first).unwrap()
    };
    let steady = rms(out[at(1.0)..at(2.9)].iter().copied().map(error));
    println!("steady error before any change: RMS {steady:.2e}");
    assert!(steady < 1e-4, "{steady}");

    let tone_step = 0.5 * std::f64::consts::TAU * 440.0 / ENGINE_RATE;
    for (index, (change_ns, rate)) in changes.iter().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let at_s = (*change_ns as f64 * 1e-9) - (first as f64 / ENGINE_RATE);
        let window = &out[at(at_s - 0.2)..at(at_s + 2.9)];
        // Audible: more than -20 dB of the tone off the expected wave.
        let audible: Vec<usize> = window
            .iter()
            .enumerate()
            .filter(|(_, s)| error(**s).abs() > 0.05 * gain_at(s.0))
            .map(|(i, _)| i)
            .collect();
        let (start, end) = (audible[0], *audible.last().unwrap());
        let silent = window[start..=end]
            .iter()
            .filter(|(_, s)| *s == 0.0)
            .count();
        // Settled: within 1e-3 of the expected wave (0.7 µs of timing at
        // 440 Hz) from then on.
        let settled = window
            .iter()
            .rposition(|s| error(*s).abs() > 1e-3 * gain_at(s.0))
            .map_or(0, |i| i + 1);
        let peak = window
            .iter()
            .map(|(p, s)| f64::from(s.abs()) / gain_at(*p))
            .fold(0.0, f64::max);
        let step = window
            .windows(2)
            .map(|w| (f64::from(w[1].1) - f64::from(w[0].1)).abs() / gain_at(w[1].0))
            .fold(0.0, f64::max);
        let after = rms(window[at(at_s + 1.5) - at(at_s - 0.2)..]
            .iter()
            .copied()
            .map(|s| error(s) / gain_at(s.0)));
        #[allow(clippy::cast_precision_loss)]
        let ms = |samples: usize| samples as f64 / 48.0;
        println!(
            "change {} to {rate} Hz: audible for {:.1} ms, {:.1} ms of it silent; within 1e-3 \
             of the wave {:.0} ms after the gap; peak {peak:.4} of the 0.5 tone; largest \
             step {:.2} times the tone's own; error 1.5 s on {after:.2e} RMS",
            index + 1,
            ms(end - start + 1),
            ms(silent),
            ms(settled.saturating_sub(end)),
            step / tone_step
        );
        // The stream is reopened at the next control pass: what the
        // device did not deliver in between is silence, and only the two
        // edges of that silence are off the wave.
        assert!(ms(silent) <= 60.0, "change {}", index + 1);
        assert!(
            ms(end - start + 1) <= ms(silent) + 2.0,
            "change {}",
            index + 1
        );
        // No overshoot: the edges are cuts to and from silence (no fade),
        // never more than the tone itself.
        assert!(
            peak <= 0.5 * 1.01,
            "overshoot at change {}: {peak}",
            index + 1
        );
        assert!(step <= 0.5 + tone_step, "change {}: step {step}", index + 1);
        // The new stream's timing settles within a second.
        assert!(
            ms(settled.saturating_sub(end)) <= 1000.0,
            "change {}",
            index + 1
        );
        assert!(after < 1e-3, "change {}: {after}", index + 1);
    }

    // The track's tap never missed a block.
    let frames: Vec<_> = tap.frames.try_iter().collect();
    assert_eq!(frames.len(), 1200);
    for pair in frames.windows(2) {
        assert_eq!(pair[1].frame.pts.ticks, pair[0].frame.pts.ticks + 480);
    }
}

/// Two sources, each on its own track, both on the Master bus.
fn two_track_graph() -> GraphPlan {
    GraphPlan {
        nodes: vec![
            node(input(A), NodeKind::Input, ChannelLayout::Stereo, 1.0),
            node(input(B), NodeKind::Input, ChannelLayout::Stereo, 1.0),
            node(
                MASTER,
                NodeKind::Bus(BusKind::Master),
                ChannelLayout::Stereo,
                1.0,
            ),
            node(track(T1), NodeKind::Track, ChannelLayout::Stereo, 1.0),
            node(track(T2), NodeKind::Track, ChannelLayout::Stereo, 1.0),
        ],
        connections: vec![
            link(input(A), MASTER, 1.0),
            link(input(B), MASTER, 1.0),
            link(input(A), track(T1), 1.0),
            link(input(B), track(T2), 1.0),
        ],
    }
}

fn two_sources() -> [Spec; 2] {
    [
        Spec::loopback(
            "a",
            &[Wave::Sine {
                freq: 1000.0,
                amplitude: 0.5,
            }],
        ),
        Spec::capture(
            "b",
            44_100,
            50.0,
            &[Wave::Sine {
                freq: 440.0,
                amplitude: 0.25,
            }],
        )
        .with_jitter(500_000, 5),
    ]
}

fn two_source_rig() -> Harness {
    let specs = two_sources();
    let h = Harness::new(&AudioEngineConfig::default(), &specs);
    h.apply(&[specs[0].plan(1), specs[1].plan(2)], &two_track_graph());
    h
}

/// Level of the `freq` tone over the last `blocks` blocks of `samples`.
fn tail_level(samples: &[f32], blocks: usize, freq: f64) -> f64 {
    goertzel_amplitude(&samples[samples.len() - blocks * BLOCK..], freq, 48_000)
}

#[test]
fn a_failing_stream_is_reported_and_reopened_while_the_other_source_plays_on_unchanged() {
    // The same engine twice in lockstep; in one, A's stream fails and
    // its first three reopens fail too.
    let mut failing = two_source_rig();
    let mut calm = two_source_rig();
    let master = failing
        .engine
        .open_tap(TapId::Master, TapConfig { queue_blocks: 2000 })
        .unwrap();
    failing.run(300);
    calm.run(300);
    let generation = failing.engine.metrics().graph.generation_applied;

    let stream = failing
        .backend
        .running_streams()
        .into_iter()
        .find(|s| s.endpoint().as_str() == "a")
        .unwrap();
    // AUDCLNT_E_DEVICE_INVALIDATED.
    #[allow(clippy::cast_possible_wrap)]
    stream.end(StreamEnd::Failed(0x8889_0004_u32 as i32));
    failing.backend.fail_next_opens(3);
    let mut track_a = Vec::new();
    let mut seen_reconnecting = false;
    let mut recovered_after = None;
    let mut last_pts = None;
    for block in 0..1000 {
        let pts = failing.step();
        calm.step();
        if let Some(last) = last_pts {
            assert_eq!(pts, last + 480, "a block was skipped");
        }
        last_pts = Some(pts);
        // B's track and B's side of everything are untouched, bit for bit.
        assert_eq!(failing.output(track(T2)), calm.output(track(T2)));
        assert_eq!(failing.output(input(B)), calm.output(input(B)));
        track_a.extend_from_slice(&failing.output(track(T1))[0]);
        let status = failing.source(A).status;
        seen_reconnecting |= status == SourceStatus::Reconnecting;
        if seen_reconnecting && status == SourceStatus::Running && recovered_after.is_none() {
            recovered_after = Some(block);
        }
    }
    let a = failing.source(A);
    println!(
        "A reported reconnecting, running again after {} ms; open failures {}, reopens {}",
        recovered_after.unwrap() * 10,
        a.open_failures,
        a.reopens
    );
    assert!(seen_reconnecting);
    assert_eq!(a.status, SourceStatus::Running);
    assert_eq!(a.open_failures, 3, "{a:?}");
    assert_eq!(a.reopens, 1, "{a:?}");
    let b = failing.source(B);
    assert_eq!(
        (b.reopens, b.resyncs, b.underrun_blocks),
        (0, 0, 0),
        "{b:?}"
    );
    assert_eq!(
        failing.engine.metrics().graph.generation_applied,
        generation,
        "a failing stream does not rebuild the graph"
    );
    // A plays again at its level.
    let level = tail_level(&track_a, 100, 1000.0);
    assert!((level - 0.5).abs() < 0.005, "{level}");
    let frames: Vec<_> = master.frames.try_iter().collect();
    assert_eq!(frames.len(), 1300);
    for pair in frames.windows(2) {
        assert_eq!(pair[1].frame.pts.ticks, pair[0].frame.pts.ticks + 480);
    }
}

#[test]
fn every_device_gone_for_two_minutes_leaves_the_engine_running() {
    let mut h = two_source_rig();
    let master = h
        .engine
        .open_tap(TapId::Master, TapConfig { queue_blocks: 1000 })
        .unwrap();
    h.run(300);
    while master.frames.try_recv().is_ok() {}
    let blocks_before = h.engine.metrics().mixer.blocks;
    h.backend.remove_endpoint("a");
    h.backend.remove_endpoint("b");

    let mut frames = 0_usize;
    let mut last_tap_pts = None;
    let mut sounding = 0;
    for block in 0..12_000 {
        h.step();
        for frame in master.frames.try_iter() {
            if let Some(last) = last_tap_pts {
                assert_eq!(frame.frame.pts.ticks, last + 480);
            }
            last_tap_pts = Some(frame.frame.pts.ticks);
            frames += 1;
        }
        if h.output(MASTER).iter().flatten().any(|s| *s != 0.0) {
            // What the devices delivered before they left plays out.
            assert_eq!(block, sounding, "sound after a silent block");
            sounding += 1;
        }
    }
    let metrics = h.engine.metrics();
    for source in &metrics.sources {
        assert_eq!(source.status, SourceStatus::Reconnecting, "{source:?}");
    }
    println!(
        "two minutes without devices: {} blocks of sound played out, open failures {} and {}",
        sounding, metrics.sources[0].open_failures, metrics.sources[1].open_failures
    );
    assert!(sounding <= 5, "{sounding}");
    assert_eq!(frames, 12_000);
    assert_eq!(metrics.mixer.blocks - blocks_before, 12_000);

    h.restore("a");
    h.restore("b");
    let mut master_left = Vec::new();
    for _ in 0..500 {
        h.step();
        master_left.extend_from_slice(&h.output(MASTER)[0]);
    }
    for source in &h.engine.metrics().sources {
        assert_eq!(source.status, SourceStatus::Running, "{source:?}");
        assert_eq!(source.reopens, 1, "{source:?}");
    }
    let a = tail_level(&master_left, 200, 1000.0);
    let b = tail_level(&master_left, 200, 440.0);
    println!("back: 1 kHz at {a:.4}, 440 Hz at {b:.4}");
    assert!(
        (a - 0.5).abs() < 0.005 && (b - 0.25).abs() < 0.005,
        "{a} {b}"
    );
}

#[test]
fn an_engine_rebuilt_from_its_plan_after_a_crash_puts_every_sample_back_in_place() {
    // Drift correction off: 48 kHz sources pass through bit for bit, so
    // the expected mix is known to the last rounding.
    let config = AudioEngineConfig {
        drift_correction: false,
        ..AudioEngineConfig::default()
    };
    let (wa, wb) = (
        Wave::Sine {
            freq: 1000.0,
            amplitude: 0.5,
        },
        Wave::Sine {
            freq: 440.0,
            amplitude: 0.25,
        },
    );
    let specs = [Spec::loopback("a", &[wa]), Spec::loopback("b", &[wb])];
    let sources = [specs[0].plan(1), specs[1].plan(2)];
    let check = |h: &Harness, pts: i64| -> f64 {
        let master = h.output(MASTER);
        let mut worst = 0.0_f64;
        for (n, sample) in master[0].iter().enumerate() {
            #[allow(clippy::cast_possible_wrap)]
            let seconds = pts_seconds(pts + n as i64, h.origin_ns);
            #[allow(clippy::cast_possible_truncation)]
            let (a, b) = (wa.sine_at(seconds) as f32, wb.sine_at(seconds) as f32);
            worst = worst.max(f64::from((sample - (a + b)).abs()));
        }
        worst
    };
    let mut first = Harness::new(&config, &specs);
    first.apply(&sources, &two_track_graph());
    first.run(100);
    let mut worst = 0.0_f64;
    for _ in 0..100 {
        let pts = first.step();
        worst = worst.max(check(&first, pts));
    }
    let crashed_at = first.clock.now().ticks;
    drop(first);

    // The app comes back 4.37 s later and applies the saved plan again.
    let mut second = Harness::new_at(&config, &specs, crashed_at + 4_370_000_000);
    second.apply(&sources, &two_track_graph());
    let mut in_place_after = None;
    for block in 0..300 {
        let pts = second.step();
        let error = check(&second, pts);
        if block >= 100 {
            worst = worst.max(error);
        } else if error < 1e-6 && in_place_after.is_none() {
            in_place_after = Some(block);
        }
    }
    println!(
        "worst error against the expected mix before the crash and after the restart: \
         {worst:.2e}; the restarted engine is on the timeline from block {}",
        in_place_after.unwrap()
    );
    assert!(worst < 1e-6, "{worst}");
}
