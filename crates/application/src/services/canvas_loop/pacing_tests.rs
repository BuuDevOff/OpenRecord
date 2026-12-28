//! The pacer under irregular capture timestamps, and the live meter of a
//! running canvas loop (TASK.md 4.9, ADR-0132). Every clock here is fake:
//! the pacer takes the media time as an argument, and the loop reads a
//! [`ManualMediaClock`].

use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::bounded;
use openrecord_media_core::{
    ColorSpace, FrameRate, ManualMediaClock, PixelFormat, Timestamp, VideoFrame,
};

use super::{
    CanvasLoop, CanvasLoopExit, CanvasPacer, Paced, PacingConfig, PacingMeter, PacingMode,
    PacingStats,
};
use crate::cancellation::cancellation_pair;
use crate::ports::capture::{CaptureSourceId, CapturedVideoFrame};
use crate::ports::compositor::{CanvasFormat, CompositorError, FrameConverter};

const MILLI: i64 = 1_000_000;

/// A 2×2 captured frame stamped `nanos` after the media epoch, its pixels
/// all `value`.
fn frame(nanos: i64, value: u8) -> CapturedVideoFrame {
    let pts = Timestamp::from_nanos(nanos);
    CapturedVideoFrame {
        frame: VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: 2,
            height: 2,
            stride: 8,
            data: Arc::from(vec![value; 16].into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts,
        },
        source: CaptureSourceId::new("test"),
        capture_pts: pts,
        dropped_since_last: 0,
    }
}

fn pts_of(decision: &Paced) -> Timestamp {
    match decision {
        Paced::New { pts, .. } | Paced::Repeat { pts } => *pts,
    }
}

/// Fixed linear congruential sequence.
fn next(state: &mut u64) -> u64 {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    *state >> 33
}

/// A value in `[low, high]` from the sequence.
fn between(state: &mut u64, low: i64, high: i64) -> i64 {
    let span = u64::try_from(high - low + 1).unwrap();
    low + i64::try_from(next(state) % span).unwrap()
}

/// A source with irregular timestamps: jitter of up to 40 % of a slot,
/// bursts of frames a few milliseconds apart, stalls of up to two
/// seconds, steps back of up to four slots, and rare jumps of up to 15 s
/// during which the canvas thread is held up and does not tick. Each
/// frame arrives up to 20 ms after its stamp, never before an earlier
/// arrival; otherwise the canvas ticks once a slot on a media clock that
/// follows the arrivals, as the canvas thread does while its input is
/// empty. Returns every decision and the final counters.
fn irregular_run(config: PacingConfig, seed: u64, frames: usize) -> (Vec<Paced>, PacingStats) {
    let slot = i64::try_from(config.rate.frame_duration().unwrap().as_nanos()).unwrap();
    let mut state = seed;
    let mut pacer = CanvasPacer::new(config);
    let mut out = Vec::new();
    let mut stamp = 1_000 * MILLI;
    let mut clock = stamp;
    for index in 0..frames {
        let mut held_up = false;
        if index > 0 {
            stamp += match next(&mut state) % 100 {
                0..=69 => slot + between(&mut state, -4, 4) * slot / 10,
                70..=79 => between(&mut state, 0, 3) * MILLI,
                80..=89 => between(&mut state, 300, 2_000) * MILLI,
                90..=96 => -between(&mut state, 1, 4) * slot,
                _ => {
                    held_up = true;
                    between(&mut state, 5_000, 15_000) * MILLI
                }
            };
        }
        let arrival = (stamp + between(&mut state, 0, 20) * MILLI).max(clock);
        while !held_up && clock + slot < arrival {
            clock += slot;
            pacer.on_tick(Timestamp::from_nanos(clock), &mut out);
        }
        clock = arrival;
        pacer.on_frame(frame(stamp, u8::try_from(index % 251).unwrap()), &mut out);
        pacer.on_tick(Timestamp::from_nanos(clock), &mut out);
    }
    pacer.finish(&mut out);
    (out, pacer.stats())
}

#[test]
fn irregular_timestamps_keep_a_strict_grid_and_every_frame_is_counted() {
    let ntsc = FrameRate {
        num: 30_000,
        den: 1_001,
    };
    let mut runs = 0;
    for rate in [FrameRate::FPS_30, FrameRate::FPS_60, ntsc] {
        for mode in [PacingMode::NewestInSlot, PacingMode::OnArrival] {
            for repeat_after in [None, Some(Duration::from_millis(50))] {
                for seed in 1..=4_u64 {
                    let config = PacingConfig {
                        rate,
                        repeat_after,
                        mode,
                    };
                    let (out, stats) = irregular_run(config, seed * 0x9E37_79B9, 600);
                    let what = format!("{config:?}, seed {seed}");
                    let first = pts_of(&out[0]);
                    assert!(matches!(out[0], Paced::New { .. }), "{what}");
                    let den = i64::from(rate.den);
                    let mut previous: Option<i64> = None;
                    for decision in &out {
                        let pts = pts_of(decision);
                        assert_eq!(pts.time_base_hz, rate.num, "{what}");
                        let offset = pts.ticks - first.ticks;
                        assert_eq!(offset % den, 0, "{what}: off the grid at {pts:?}");
                        if let Some(previous) = previous {
                            assert!(offset > previous, "{what}: not increasing at {pts:?}");
                        }
                        previous = Some(offset);
                    }
                    let new = out
                        .iter()
                        .filter(|decision| matches!(decision, Paced::New { .. }))
                        .count() as u64;
                    let repeats = out.len() as u64 - new;
                    assert_eq!(new, stats.frames_presented, "{what}");
                    assert_eq!(repeats, stats.repeats, "{what}");
                    // Nothing is pending after `finish`: every frame was
                    // presented, superseded or late.
                    assert_eq!(
                        stats.frames_in,
                        stats.frames_presented + stats.frames_superseded + stats.frames_late,
                        "{what}"
                    );
                    assert!(stats.frames_late_same_slot <= stats.frames_late, "{what}");
                    assert!(
                        stats.frames_late > 0,
                        "{what}: the steps back were not seen"
                    );
                    match mode {
                        PacingMode::OnArrival => assert_eq!(stats.frames_superseded, 0, "{what}"),
                        PacingMode::NewestInSlot => {
                            assert_eq!(stats.frames_late_same_slot, 0, "{what}");
                            assert!(stats.frames_superseded > 0, "{what}: no burst seen");
                        }
                    }
                    let slots = u64::try_from(previous.unwrap() / den + 1).unwrap();
                    if repeat_after.is_some() {
                        // Every slot of the grid was filled or counted.
                        assert_eq!(
                            slots,
                            stats.frames_presented + stats.repeats + stats.slots_skipped,
                            "{what}"
                        );
                        assert!(stats.slots_skipped > 0, "{what}: no jump seen");
                        assert!(stats.frames_lost() >= stats.slots_skipped, "{what}");
                    } else {
                        assert_eq!((stats.repeats, stats.slots_skipped), (0, 0), "{what}");
                        assert!(slots >= stats.frames_presented, "{what}");
                    }
                    runs += 1;
                }
            }
        }
    }
    assert_eq!(runs, 48);
}

#[test]
fn a_source_clock_stepping_back_is_counted_late_until_it_passes_the_last_frame() {
    let slot = 1_000 * MILLI / 30;
    let at = |slot_index: i64| 1_000 * MILLI + slot_index * slot;
    let mut pacer = CanvasPacer::new(PacingConfig {
        rate: FrameRate::FPS_30,
        repeat_after: Some(Duration::from_millis(50)),
        mode: PacingMode::NewestInSlot,
    });
    let mut out = Vec::new();
    for index in 0..3 {
        pacer.on_frame(frame(at(index), 1), &mut out);
    }
    // The source's clock steps back 600 ms: 25 frames stamped before the
    // slots already over arrive one slot apart from 1100 ms on. The last
    // four are stamped after the last frame shown: each takes the slot
    // that is next when it comes.
    for index in 0..25 {
        pacer.on_frame(frame(400 * MILLI + index * slot, 2), &mut out);
        pacer.on_tick(
            Timestamp::from_nanos(1_100 * MILLI + index * slot),
            &mut out,
        );
    }
    // At 2010 ms the slots up to 28 (1933 ms, over at 1950 + 33/2 ms
    // with the 50 ms grace) are over.
    pacer.on_tick(Timestamp::from_nanos(2_010 * MILLI), &mut out);
    let stats = pacer.stats();
    assert_eq!(stats.frames_late, 21);
    assert_eq!(stats.frames_presented, 7);
    assert_eq!(stats.repeats, 22);
    assert_eq!(stats.frames_lost(), 21);
    // The source catches up with the grid again; the seven slots before
    // its frame are filled (at most eight at once).
    pacer.on_frame(frame(at(36), 3), &mut out);
    pacer.finish(&mut out);
    let slots: Vec<(i64, Option<u8>)> = out
        .iter()
        .map(|decision| {
            let slot_index = pts_of(decision).ticks - 30;
            match decision {
                Paced::New { frame, .. } => {
                    let VideoFrame::Cpu { data, .. } = &frame.frame else {
                        unreachable!()
                    };
                    (slot_index, Some(data[0]))
                }
                Paced::Repeat { .. } => (slot_index, None),
            }
        })
        .collect();
    let mut expected = vec![(0, Some(1)), (1, Some(1)), (2, Some(1))];
    expected.extend((3..36).map(|slot| (slot, (21..25).contains(&slot).then_some(2))));
    expected.push((36, Some(3)));
    assert_eq!(slots, expected);
    let stats = pacer.stats();
    assert_eq!(
        (stats.frames_in, stats.frames_presented, stats.repeats),
        (29, 8, 29)
    );
    assert_eq!(stats.slots_skipped, 0);
}

#[test]
fn frames_lost_counts_late_frames_and_skipped_slots_but_not_policy() {
    let stats = PacingStats {
        frames_in: 100,
        frames_presented: 80,
        frames_superseded: 6,
        frames_late: 14,
        frames_late_same_slot: 9,
        repeats: 12,
        slots_skipped: 3,
    };
    assert_eq!(stats.frames_lost(), 5 + 3);
    let saturated = PacingStats {
        frames_late: u64::MAX,
        slots_skipped: u64::MAX,
        ..PacingStats::default()
    };
    assert_eq!(saturated.frames_lost(), u64::MAX);
}

/// A canvas that hands frames on unchanged.
#[derive(Debug)]
struct PassThrough;

impl FrameConverter for PassThrough {
    fn canvas(&self) -> CanvasFormat {
        CanvasFormat {
            width: 2,
            height: 2,
            pixel_format: PixelFormat::Bgra8,
            color_space: ColorSpace::SRGB,
        }
    }

    fn convert(&mut self, frame: &VideoFrame) -> Result<VideoFrame, CompositorError> {
        Ok(frame.clone())
    }
}

/// Wait until `done` holds for the meter, at most 10 s.
fn wait_for(meter: &PacingMeter, what: &str, done: impl Fn(&PacingStats) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done(&meter.snapshot()) {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn the_meter_follows_a_running_canvas_and_ends_equal_to_its_report() {
    let clock = Arc::new(ManualMediaClock::new());
    clock.advance(Duration::from_secs(1));
    let (input_tx, input) = bounded(16);
    let (output, output_rx) = bounded(64);
    let (_canceller, cancel) = cancellation_pair();
    let meter = Arc::new(PacingMeter::new());
    let slot = 1_000 * MILLI / 30;
    let handle = CanvasLoop {
        converter: Box::new(PassThrough),
        pacing: PacingConfig {
            rate: FrameRate::FPS_30,
            repeat_after: Some(Duration::from_millis(50)),
            mode: PacingMode::NewestInSlot,
        },
        clock: clock.clone(),
        input,
        output,
        cancel,
    }
    .spawn_metered("test-canvas", Arc::clone(&meter))
    .unwrap();

    for index in 0..3 {
        input_tx
            .send(frame(1_000 * MILLI + index * slot, 1))
            .unwrap();
    }
    // The third frame waits in its slot for a newer one.
    wait_for(&meter, "three frames in", |stats| stats.frames_in == 3);
    assert_eq!(meter.snapshot().frames_presented, 2);
    // A frame of a slot already presented is lost, and seen at once.
    input_tx.send(frame(1_000 * MILLI, 2)).unwrap();
    wait_for(&meter, "the late frame", |stats| stats.frames_late == 1);
    assert_eq!(meter.snapshot().frames_lost(), 1);
    // The source goes quiet; the media clock moves 300 ms on. The pending
    // frame is presented and the slots over by the grace are repeated.
    clock.advance(Duration::from_millis(300));
    wait_for(&meter, "repeats", |stats| stats.repeats >= 5);
    let live = meter.snapshot();
    assert_eq!(live.frames_presented, 3);
    // Never ahead of what was sent: every frame counted is in the queue.
    assert!(output_rx.len() as u64 >= live.frames_presented + live.repeats);

    drop(input_tx);
    let report = handle.join().unwrap();
    assert!(matches!(report.exit, CanvasLoopExit::InputClosed));
    assert_eq!(meter.snapshot(), report.pacing);
    assert_eq!(
        output_rx.len() as u64,
        report.pacing.frames_presented + report.pacing.repeats
    );
}
