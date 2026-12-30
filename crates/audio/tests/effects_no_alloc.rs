//! Effects allocate and free nothing while they process (ADR-0071).
//!
//! The counting allocator of `no_alloc.rs`, in its own test binary:
//! every allocation and deallocation made by the test thread while it is
//! armed is counted. `prepare` runs disarmed, as it does on the control
//! thread. Armed: 10,000 stereo blocks (100 s at 48 kHz) through an EQ,
//! a compressor, a limiter, a gate and an expander, with a parameter
//! change every 10 blocks (EQ gains, frequencies, filter types and bands
//! turned on and off; detector, threshold, ratio and makeup of the
//! compressor; ceiling and release of the limiter; gate thresholds and
//! modes) and a `reset` every 1,000 blocks. The same blocks go through a
//! delay, a reverb, a noise suppressor and an effect chain (EQ, limiter,
//! delay, reverb, suppressor and an effect a plugin makes), with their parameters changed every 10
//! blocks (delay times, which crossfade between taps; feedback; room
//! size; reduction) and chain edits (bypass on and off, wet/dry,
//! parameters).

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]
#![allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::backtrace::Backtrace;
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use openrecord_application::ports::plugin_effects::{EffectBlock, PluginEffects};
use openrecord_application::ports::plugin_sounds::{PluginSoundRefusal, PluginSoundSource};
use openrecord_audio::effects::biquad::{BandParams, FilterKind};
use openrecord_audio::effects::chain::{
    ChainEdit, ChainSpec, EffectChain, EffectConfig, EffectParams,
};
use openrecord_audio::effects::compressor::{Compressor, CompressorParams, Detector};
use openrecord_audio::effects::delay::{Delay, DelayParams};
use openrecord_audio::effects::denoise::{Denoise, DenoiseParams};
use openrecord_audio::effects::eq::ParametricEq;
use openrecord_audio::effects::gate::{Gate, GateMode, GateParams};
use openrecord_audio::effects::limiter::{Limiter, LimiterParams};
use openrecord_audio::effects::plugin::PluginLinks;
use openrecord_audio::effects::reverb::{Reverb, ReverbParams};
use openrecord_audio::effects::{AudioBlockMut, Effect, ProcessSpec};
use openrecord_domain::audio_routing::PluginEffect;
use openrecord_domain::plugin::PluginId;

/// A plugin that halves what it is given, on the thread of the effect.
#[derive(Debug)]
struct Halves;

impl PluginEffects for Halves {
    fn effects(&self) -> Vec<PluginSoundSource> {
        Vec::new()
    }

    fn process(
        &self,
        _: &PluginId,
        _: u32,
        block: EffectBlock<'_>,
        _: Duration,
    ) -> Result<(), PluginSoundRefusal> {
        for sample in block.samples {
            *sample *= 0.5;
        }
        Ok(())
    }

    fn end(&self, _: &PluginId, _: u32) {}

    fn count_late(&self, _: &PluginId, _: u64) {}
}

struct CountingAllocator;

static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
static DEALLOCATIONS: AtomicU64 = AtomicU64::new(0);
static FIRST_SEEN: Mutex<Option<String>> = Mutex::new(None);

thread_local! {
    // Const-initialised and without a destructor: reading it never
    // allocates, so the allocator can consult it.
    static ARMED: Cell<bool> = const { Cell::new(false) };
}

fn armed() -> bool {
    ARMED.try_with(Cell::get).unwrap_or(false)
}

fn arm(on: bool) {
    ARMED.with(|armed| armed.set(on));
}

/// Count an armed allocation or deallocation and keep the backtrace of
/// the first one, taken disarmed.
fn record(counter: &AtomicU64, what: &str, layout: Layout) {
    counter.fetch_add(1, Ordering::Relaxed);
    arm(false);
    if let Ok(mut first) = FIRST_SEEN.try_lock() {
        if first.is_none() {
            *first = Some(format!(
                "{what} of {} bytes at:\n{}",
                layout.size(),
                Backtrace::force_capture()
            ));
        }
    }
    arm(true);
}

// SAFETY: every method forwards to the system allocator with the same
// arguments, so its contract is the system allocator's. Counting touches
// atomics and a const thread-local, which never allocate; the backtrace
// `record` keeps is taken disarmed.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if armed() {
            record(&ALLOCATIONS, "allocation", layout);
        }
        // SAFETY: forwarded unchanged; the caller upholds `alloc`'s contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if armed() {
            record(&ALLOCATIONS, "zeroed allocation", layout);
        }
        // SAFETY: forwarded unchanged; the caller upholds the contract.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if armed() {
            record(&DEALLOCATIONS, "deallocation", layout);
        }
        // SAFETY: `ptr` came from this allocator, which got it from
        // `System` with the same layout.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if armed() {
            DEALLOCATIONS.fetch_add(1, Ordering::Relaxed);
            record(&ALLOCATIONS, "reallocation", layout);
        }
        // SAFETY: `ptr` came from `System` with `layout`; the caller
        // upholds `realloc`'s contract for `new_size`.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

const BLOCKS: usize = 10_000;
const FRAMES: usize = 480;

/// The change number `k` of the effects added with chains (real time:
/// values only).
fn change_more(
    k: usize,
    delay: &mut Delay,
    reverb: &mut Reverb,
    denoise: &mut Denoise,
    chain: &mut EffectChain,
) {
    let f = k as f32;
    delay.set_params(DelayParams {
        time_ms: 20.0 + 30.0 * (f % 9.0),
        feedback: 0.1 * (f % 10.0),
        mix: 0.5,
    });
    reverb.set_params(ReverbParams {
        room_size: 0.1 * (f % 11.0),
        damping: 0.2 * (f % 5.0),
        mix: 0.3,
    });
    denoise.set_params(DenoiseParams {
        reduction_db: 3.0 * (f % 10.0),
        sensitivity_db: f % 12.0,
    });
    let slot = k % 5;
    let edit = match k % 4 {
        0 => ChainEdit::Bypass {
            slot,
            bypass: (k / 4).is_multiple_of(3),
        },
        1 => ChainEdit::Mix {
            slot,
            mix: 0.1 * (f % 11.0),
        },
        2 => ChainEdit::Params {
            slot: 2,
            params: EffectParams::Delay(DelayParams {
                time_ms: 10.0 + 25.0 * (f % 7.0),
                feedback: 0.4,
                mix: 0.4,
            }),
        },
        _ => ChainEdit::Params {
            slot: 0,
            params: EffectParams::EqBand {
                index: k % 3,
                band: Some(BandParams::new(
                    FilterKind::Peaking,
                    500.0 + 100.0 * (f % 9.0),
                    1.0,
                    4.0,
                )),
            },
        },
    };
    assert!(chain.edit(edit));
}

/// The parameter change number `k` (real time: values only).
fn change(
    k: usize,
    eq: &mut ParametricEq,
    compressor: &mut Compressor,
    limiter: &mut Limiter,
    gate: &mut Gate,
    expander: &mut Gate,
) {
    let f = k as f32;
    let kinds = [
        FilterKind::Peaking,
        FilterKind::LowShelf,
        FilterKind::HighShelf,
        FilterKind::LowPass,
        FilterKind::HighPass,
    ];
    eq.set_band(
        0,
        Some(BandParams::new(
            FilterKind::Peaking,
            200.0 + 50.0 * (f % 7.0),
            1.0,
            -6.0 + (f % 13.0),
        )),
    );
    eq.set_band(1, Some(BandParams::new(kinds[k % 5], 2000.0, 0.8, 3.0)));
    eq.set_band(
        2,
        if k.is_multiple_of(3) {
            None
        } else {
            Some(BandParams::new(FilterKind::HighPass, 40.0, 0.707, 0.0))
        },
    );
    compressor.set_params(CompressorParams {
        detector: if k.is_multiple_of(2) {
            Detector::Peak
        } else {
            Detector::Rms
        },
        threshold_db: -30.0 + (f % 20.0),
        ratio: 1.5 + (f % 6.0),
        knee_db: f % 12.0,
        attack_ms: 1.0 + (f % 10.0),
        release_ms: 50.0 + 10.0 * (f % 10.0),
        makeup_db: f % 6.0,
    });
    limiter.set_params(LimiterParams {
        ceiling_db: -1.0 - (f % 6.0),
        release_ms: 20.0 + 10.0 * (f % 5.0),
    });
    gate.set_params(GateParams {
        threshold_db: -50.0 + (f % 30.0),
        ..GateParams::default()
    });
    expander.set_params(GateParams {
        mode: if k.is_multiple_of(4) {
            GateMode::Gate
        } else {
            GateMode::Expander {
                ratio: 1.0 + (f % 4.0),
            }
        },
        threshold_db: -45.0,
        range_db: 40.0,
        ..GateParams::default()
    });
}

#[test]
#[allow(clippy::too_many_lines)]
fn ten_thousand_blocks_of_effects_allocate_and_free_nothing() {
    // The counter works: an armed allocation is seen.
    arm(true);
    drop(std::hint::black_box(vec![0_u8; 16]));
    arm(false);
    assert_eq!(ALLOCATIONS.swap(0, Ordering::Relaxed), 1);
    assert_eq!(DEALLOCATIONS.swap(0, Ordering::Relaxed), 1);
    assert!(FIRST_SEEN.lock().unwrap().take().is_some());

    // Control side, disarmed: build and prepare.
    let spec = ProcessSpec::engine();
    let mut eq =
        ParametricEq::with_bands(&[BandParams::new(FilterKind::Peaking, 1000.0, 1.0, 3.0)]);
    let mut compressor = Compressor::new(CompressorParams::default());
    let mut limiter = Limiter::new(5.0, LimiterParams::default());
    let mut gate = Gate::new(GateParams::default());
    let mut expander = Gate::new(GateParams {
        mode: GateMode::Expander { ratio: 2.0 },
        ..GateParams::default()
    });
    let mut delay = Delay::new(500.0, DelayParams::default());
    let mut reverb = Reverb::new(ReverbParams::default());
    let mut denoise = Denoise::new(DenoiseParams::default());
    let halved = PluginEffect::new(&PluginId::parse("org.example.half").unwrap());
    let plugins = PluginLinks {
        plugins: Arc::new(Halves),
        ..PluginLinks::default()
    };
    let chained = ChainSpec::of(&[
        EffectConfig::eq(&[BandParams::new(FilterKind::LowShelf, 120.0, 0.7, 3.0)]),
        EffectConfig::Limiter {
            lookahead_ms: 3.0,
            params: LimiterParams::default(),
        },
        EffectConfig::Delay {
            max_time_ms: 300.0,
            params: DelayParams::default(),
        },
        EffectConfig::Reverb(ReverbParams::default()),
        EffectConfig::Denoise(DenoiseParams::default()),
        EffectConfig::Plugin(halved),
    ]);
    let mut chain = EffectChain::with_plugins(&chained, &plugins);
    for effect in [
        &mut eq as &mut dyn Effect,
        &mut compressor,
        &mut limiter,
        &mut gate,
        &mut expander,
        &mut delay,
        &mut reverb,
        &mut denoise,
        &mut chain,
    ] {
        effect.prepare(spec);
    }
    let mut second = vec![0.0_f32; 2 * FRAMES];
    let mut second_energy = 0.0_f64;
    let mut buffer = vec![0.0_f32; 2 * FRAMES];
    let mut phase = 0.0_f64;
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut changes = 0;
    let mut out_peak = 0.0_f32;

    arm(true);
    for block in 0..BLOCKS {
        if block % 10 == 0 {
            changes += 1;
            change(
                changes,
                &mut eq,
                &mut compressor,
                &mut limiter,
                &mut gate,
                &mut expander,
            );
            change_more(changes, &mut delay, &mut reverb, &mut denoise, &mut chain);
        }
        if block % 1000 == 999 {
            for effect in [
                &mut eq as &mut dyn Effect,
                &mut compressor,
                &mut limiter,
                &mut gate,
                &mut expander,
                &mut delay,
                &mut reverb,
                &mut denoise,
                &mut chain,
            ] {
                effect.reset();
            }
        }
        // A tone whose level moves through every threshold, plus noise
        // bursts up to +12 dBFS.
        let level = 10.0_f64.powf((-70.0 + 82.0 * ((block % 200) as f64 / 200.0)) / 20.0);
        for n in 0..FRAMES {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let noise = (seed >> 11) as f64 / (1_u64 << 53) as f64 - 0.5;
            phase += std::f64::consts::TAU * 440.0 / 48_000.0;
            let x = level * (phase.sin() + 0.5 * noise);
            buffer[n] = x as f32;
            buffer[FRAMES + n] = (x * 0.8) as f32;
        }
        second.copy_from_slice(&buffer);
        if let Some(mut audio) = AudioBlockMut::new(&mut second, 2) {
            for effect in [
                &mut delay as &mut dyn Effect,
                &mut reverb,
                &mut denoise,
                &mut chain,
            ] {
                effect.process(&mut audio);
            }
        }
        second_energy += second.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>();
        let Some(mut audio) = AudioBlockMut::new(&mut buffer, 2) else {
            continue;
        };
        for effect in [
            &mut eq as &mut dyn Effect,
            &mut compressor,
            &mut limiter,
            &mut gate,
            &mut expander,
        ] {
            effect.process(&mut audio);
        }
        for s in &buffer {
            out_peak = out_peak.max(s.abs());
        }
    }
    arm(false);

    let allocations = ALLOCATIONS.load(Ordering::Relaxed);
    let deallocations = DEALLOCATIONS.load(Ordering::Relaxed);
    println!(
        "effect blocks: {BLOCKS}, parameter changes: {changes}, allocations: {allocations}, \
         deallocations: {deallocations}, output peak {out_peak:.4}, delay/reverb/suppressor/chain \
         path RMS {:.4}",
        (second_energy / (2 * FRAMES * BLOCKS) as f64).sqrt()
    );
    let first = FIRST_SEEN.lock().unwrap().take().unwrap_or_default();
    assert_eq!(
        allocations, 0,
        "allocations while processing; the first {first}"
    );
    assert_eq!(
        deallocations, 0,
        "deallocations while processing; the first {first}"
    );
    assert!(changes >= 1000);
    // The limiter held its ceiling (at most -1 dBFS) through all of it.
    assert!(f64::from(out_peak) <= 10.0_f64.powf(-1.0 / 20.0));
}
