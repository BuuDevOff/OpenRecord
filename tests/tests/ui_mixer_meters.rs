//! What the mixer's meters cost to draw, measured headless (ADR-0040,
//! ADR-0074).
//!
//! The shell runs over in-memory services, an in-memory audio routing (the
//! default one: Desktop Audio, the Master bus and six tracks) and meter
//! levels that hand out a precomputed set per tick, in a 1440 x 900
//! GPUI test window: drawn into memory, nothing on screen. Time is GPUI's
//! fake clock, advanced one meter tick at a time.
//!
//! A counting global allocator gives the allocations of each render of
//! the mixer's strips (`View::MixerPanel`, through the render probe) and
//! of each whole frame. The test checks that every render while the
//! meters move allocates exactly the same, whatever the meters read: no
//! text is formatted and no element is added for a peak, an RMS level, a
//! hold mark or a lit clipping indicator. It also checks that still meters draw
//! nothing.
//!
//! `cargo test -p openrecord-tests --test ui_mixer_meters -- --nocapture`

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use gpui::{px, size, TestAppContext, VisualTestContext, Window};
use openrecord_application::in_memory::{
    InMemoryAudioRoutingRepository, NoAudioMeters, UnavailablePresetCodec,
};
use openrecord_application::ports::audio_engine::{MeterTarget, SourceKey, MAX_METER_CHANNELS};
use openrecord_application::ports::audio_meters::{AudioMeterLevels, MeterLevels};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_domain::audio_routing::{default_document, AudioRoutingState};
use openrecord_ui::probe::{self, Allocations, Snapshot, View};
use openrecord_ui::{AudioServices, Shell, ThemeSettings, UiServices};

struct CountingAllocator;

thread_local! {
    // Const-initialised and without a destructor: reading or writing them
    // never allocates, so the allocator can use them.
    static COUNT: Cell<u64> = const { Cell::new(0) };
    static BYTES: Cell<u64> = const { Cell::new(0) };
}

/// Count one allocation of `size` bytes on this thread.
fn count(size: usize) {
    let bytes = u64::try_from(size).unwrap_or(u64::MAX);
    let _ = COUNT.try_with(|count| count.set(count.get() + 1));
    let _ = BYTES.try_with(|total| total.set(total.get().saturating_add(bytes)));
}

/// The allocations counted on this thread so far: GPUI's test executor
/// runs every task on the test thread.
fn this_thread() -> Allocations {
    Allocations {
        count: COUNT.try_with(Cell::get).unwrap_or(0),
        bytes: BYTES.try_with(Cell::get).unwrap_or(0),
    }
}

// SAFETY: every method forwards to the system allocator with the same
// arguments, so its contract is the system allocator's. Counting only
// touches const thread-locals, which never allocate.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        // SAFETY: forwarded unchanged; the caller upholds `alloc`'s contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        // SAFETY: forwarded unchanged; the caller upholds the contract.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` came from this allocator, which got it from
        // `System` with the same layout.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count(new_size);
        // SAFETY: `ptr` came from `System` with `layout`; the caller
        // upholds `realloc`'s contract for `new_size`.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

/// One tick of the mixer's meter loop (30 per second), rounded up.
const TICK: Duration = Duration::from_micros(33_334);
/// Ticks measured while the meters move.
const MOVING_TICKS: usize = 120;

/// Meter levels that hand out one precomputed set per read, then the
/// last one again: reading allocates nothing.
struct ScriptedLevels {
    script: Vec<Vec<MeterLevels>>,
    next: AtomicUsize,
}

impl std::fmt::Debug for ScriptedLevels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScriptedLevels")
            .field("ticks", &self.script.len())
            .finish_non_exhaustive()
    }
}

impl AudioMeterLevels for ScriptedLevels {
    fn levels(&self, out: &mut Vec<MeterLevels>) {
        out.clear();
        let at = self.next.fetch_add(1, Ordering::Relaxed);
        if let Some(levels) = self.script.get(at.min(self.script.len().saturating_sub(1))) {
            out.extend_from_slice(levels);
        }
    }

    fn clear_clip(&self, _target: MeterTarget) -> bool {
        false
    }

    fn clear_all_clips(&self) {}
}

/// Stereo levels of `target` at block `blocks`: the hold 2 dB over the
/// peak, the RMS 6 dB under, `clipped` latching the left channel.
fn reading(target: MeterTarget, left: f32, right: f32, clipped: bool, blocks: u64) -> MeterLevels {
    let mut levels = MeterLevels {
        target,
        channels: 2,
        peak_dbfs: [f32::NEG_INFINITY; MAX_METER_CHANNELS],
        hold_dbfs: [f32::NEG_INFINITY; MAX_METER_CHANNELS],
        rms_dbfs: [f32::NEG_INFINITY; MAX_METER_CHANNELS],
        clip_mask: u8::from(clipped),
        blocks,
    };
    levels.peak_dbfs[..2].copy_from_slice(&[left, right]);
    levels.hold_dbfs[..2].copy_from_slice(&[left + 2.0, right + 2.0]);
    levels.rms_dbfs[..2].copy_from_slice(&[left - 6.0, right - 6.0]);
    levels
}

/// `count` as an `f32`, for the small counts of the script.
fn small(count: usize) -> f32 {
    f32::from(u16::try_from(count).expect("a small count"))
}

/// The levels of tick `tick`: Desktop Audio, the Master and Track 1
/// swing between -48 and 0 dBFS out of step, the Master's clip latches
/// for ten ticks of every 40, the block count moves three blocks a tick;
/// then everything holds still at the end, and the meters drop to the
/// floor once their blocks stop.
fn script(input: SourceKey, track: MeterTarget) -> Vec<Vec<MeterLevels>> {
    (0..MOVING_TICKS)
        .map(|tick| {
            let phase = small(tick % 24) / 24.0;
            let swing = |offset: f32| -48.0 * ((phase + offset) % 1.0);
            let clipped = (20..30).contains(&(tick % 40));
            let blocks = 3 * tick as u64 + 3;
            vec![
                reading(
                    MeterTarget::Source(input),
                    swing(0.0),
                    swing(0.3),
                    false,
                    blocks,
                ),
                reading(MeterTarget::Master, swing(0.5), swing(0.7), clipped, blocks),
                reading(track, swing(0.2), swing(0.9), false, blocks),
            ]
        })
        .collect()
}

#[test]
fn the_mixer_draws_moving_meters_with_the_same_allocations_every_frame() {
    assert!(
        probe::set_allocation_meter(this_thread),
        "the allocation meter is installed once, by this test"
    );
    let document = default_document();
    let input = SourceKey(document.inputs[0].id.get());
    let track = MeterTarget::Track(document.tracks[0].id);
    let routing = Arc::new(
        AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::with(AudioRoutingState {
                document,
                presets: Vec::new(),
                effect_presets: Vec::new(),
            })),
            Arc::new(UnavailablePresetCodec),
        )
        .expect("the routing opens"),
    );
    let meters = Arc::new(ScriptedLevels {
        script: script(input, track),
        next: AtomicUsize::new(usize::MAX / 2),
    });
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        audio: AudioServices {
            routing: Some(routing),
            meters: Arc::new(NoAudioMeters),
            levels: Arc::clone(&meters) as Arc<dyn AudioMeterLevels>,
            unavailable: String::new(),
            preset_files: Arc::new(openrecord_application::in_memory::UnavailableEffectPresetFiles),
        },
        ..UiServices::in_memory()
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |window, cx| {
        Shell::new(ThemeSettings::default(), window, cx)
    });
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    // Settle, with the source handing out its last (still) readings.
    tick(&mut cx, 90);

    // Still meters: nothing is drawn.
    let still = measure(|| tick(&mut cx, 30));
    assert_eq!(
        still.renders(View::MixerPanel),
        0,
        "still meters redraw nothing"
    );
    assert_eq!(still.renders(View::Shell), 0);

    // Moving meters, from the first reading of the script.
    meters.next.store(0, Ordering::Relaxed);
    let mut per_render: Vec<Allocations> = Vec::with_capacity(MOVING_TICKS);
    let mut per_frame: Vec<u64> = Vec::with_capacity(MOVING_TICKS);
    let mut renders = 0;
    for _ in 0..MOVING_TICKS {
        let before = Snapshot::now();
        let start = this_thread();
        tick(&mut cx, 1);
        let end = this_thread();
        let counted = Snapshot::now().since(&before);
        renders += counted.renders(View::MixerPanel);
        if counted.renders(View::MixerPanel) == 1 && counted.measured(View::MixerPanel) == 1 {
            per_render.push(counted.allocations(View::MixerPanel));
            per_frame.push(end.count - start.count);
        }
    }
    let first = per_render.first().copied().expect("the meters drew");
    let counts: Vec<u64> = per_render.iter().map(|made| made.count).collect();
    let bytes: Vec<u64> = per_render.iter().map(|made| made.bytes).collect();
    per_frame.sort_unstable();
    println!(
        "{} mixer renders over {MOVING_TICKS} ticks of moving meters; MixerPanel render(): \
         {} to {} allocations, {} to {} bytes per render; whole window per tick: \
         median {}, max {} allocations",
        renders,
        counts.iter().min().copied().unwrap_or(0),
        counts.iter().max().copied().unwrap_or(0),
        bytes.iter().min().copied().unwrap_or(0),
        bytes.iter().max().copied().unwrap_or(0),
        per_frame[per_frame.len() / 2],
        per_frame[per_frame.len() - 1],
    );
    assert!(
        per_render.len() >= MOVING_TICKS * 9 / 10,
        "moving meters redraw the mixer nearly every tick: {}",
        per_render.len()
    );
    let mut distinct: Vec<(u64, u64)> = per_render
        .iter()
        .map(|made| (made.count, made.bytes))
        .collect();
    distinct.sort_unstable();
    distinct.dedup();
    assert!(
        per_render.iter().all(|made| *made == first),
        "every render of moving meters allocates the same; (allocations, bytes) seen: {distinct:?}"
    );
    app.quit();
}

/// Let `count` meter ticks go by, each followed by a frame.
fn tick(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(TICK);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

/// What `act` made the views render.
fn measure(act: impl FnOnce()) -> Snapshot {
    let start = Snapshot::now();
    act();
    Snapshot::now().since(&start)
}
