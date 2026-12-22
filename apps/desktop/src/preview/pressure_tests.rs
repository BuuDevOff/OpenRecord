//! The previews draw less often while the program pipeline loses frames
//! (TASK.md 4.9, ADR-0106), over fake totals and a clock the test moves:
//! no pipeline, GPU or window. Draw requests of an unchanged scene come
//! one preview frame (33 ms) apart, as the preview's loop sends them.

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering};

use openrecord_application::ports::compositor::{CompositorError, Scene};
use openrecord_application::ports::program::PreviewRenderer;
use openrecord_application::services::program_output::{
    ProgramLauncher, ProgramPipeline, ProgramRate,
};
use openrecord_media_core::{MediaClock, Timestamp, VideoFrame};
use openrecord_muxing::Muxer;

use super::*;
use crate::preview::around;
use crate::sound::{AppAudio, AudioEncoders};

/// Media time set by the test, in milliseconds.
#[derive(Debug, Default)]
struct Clock(AtomicI64);

impl Clock {
    fn advance_ms(&self, ms: i64) {
        self.0.fetch_add(ms, Ordering::SeqCst);
    }

    fn now_ms(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

impl MediaClock for Clock {
    fn now(&self) -> Timestamp {
        Timestamp::new(self.now_ms(), 1_000)
    }
}

/// Counts the requests that reach the drawing, which takes no time.
#[derive(Default)]
struct Drawing(AtomicUsize);

impl PreviewRenderer for Drawing {
    fn render(
        &self,
        _scene: &Scene,
        _sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CompositorError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(vec![0; (width * height * 4) as usize])
    }
}

/// The running pipeline's totals, set by the test, and how often they
/// were read.
#[derive(Default)]
struct Pipeline {
    running: AtomicBool,
    delivered: AtomicU64,
    lost: AtomicU64,
    reads: AtomicUsize,
}

impl Pipeline {
    /// One preview frame's worth of the pipeline: `delivered` frames to
    /// the encoder and `lost` on the way.
    fn runs(&self, delivered: u64, lost: u64) {
        self.running.store(true, Ordering::SeqCst);
        self.delivered.fetch_add(delivered, Ordering::SeqCst);
        self.lost.fetch_add(lost, Ordering::SeqCst);
    }
}

struct Rig {
    clock: Arc<Clock>,
    drawing: Arc<Drawing>,
    pipeline: Arc<Pipeline>,
    load: Arc<ProgramLoad>,
    preview: Arc<dyn PreviewRenderer>,
}

fn rig() -> Rig {
    let clock = Arc::new(Clock::default());
    let drawing = Arc::new(Drawing::default());
    let pipeline = Arc::new(Pipeline::default());
    let load = Arc::new(ProgramLoad::new());
    let preview = around(Arc::clone(&drawing) as _, Arc::clone(&clock) as _, &load);
    Rig {
        clock,
        drawing,
        pipeline,
        load,
        preview,
    }
}

impl Rig {
    /// Hand the load the fake pipeline.
    fn watch(&self) {
        let pipeline = Arc::clone(&self.pipeline);
        self.load.watch_totals(Box::new(move || {
            pipeline.reads.fetch_add(1, Ordering::SeqCst);
            pipeline.running.load(Ordering::SeqCst).then(|| {
                (
                    pipeline.delivered.load(Ordering::SeqCst),
                    pipeline.lost.load(Ordering::SeqCst),
                )
            })
        }));
    }

    /// `count` requests one frame apart while the pipeline delivers and
    /// loses `per_frame` frames each; how many were drawn.
    fn requests(&self, count: usize, per_frame: Option<(u64, u64)>) -> usize {
        let before = self.drawing.0.load(Ordering::SeqCst);
        let scene = Scene {
            background: [0, 0, 0],
            layers: Vec::new(),
        };
        for _ in 0..count {
            if let Some((delivered, lost)) = per_frame {
                self.pipeline.runs(delivered, lost);
            }
            self.preview.render(&scene, &[], 4, 4).unwrap();
            self.clock.advance_ms(33);
        }
        self.drawing.0.load(Ordering::SeqCst) - before
    }
}

#[test]
fn the_previews_draw_every_frame_while_the_pipeline_keeps_every_frame() {
    let rig = rig();
    rig.watch();
    assert_eq!(rig.requests(60, Some((1, 0))), 60);
    assert_eq!(rig.load.signal().get(), PreviewPressure::Normal);
}

#[test]
fn the_previews_draw_at_their_slowest_while_the_pipeline_loses_frames() {
    let rig = rig();
    rig.watch();
    // One frame in ten lost: over the gauge's 5 %, from the second read.
    rig.requests(9, Some((9, 1)));
    assert_eq!(rig.load.signal().get(), PreviewPressure::Critical);
    let drawn = rig.requests(40, Some((9, 1)));
    // One request in four, the throttle's slowest, give or take one.
    assert!((9..=11).contains(&drawn), "drawn {drawn} of 40");

    // The pipeline stops: the next read lets the previews draw every
    // frame again.
    rig.pipeline.running.store(false, Ordering::SeqCst);
    rig.clock.advance_ms(300);
    assert_eq!(rig.requests(20, None), 20);
    assert_eq!(rig.load.signal().get(), PreviewPressure::Normal);
}

#[test]
fn nothing_is_read_before_a_program_is_handed_over_and_reads_are_spaced() {
    let rig = rig();
    assert!(!rig.load.watching());
    assert_eq!(rig.requests(30, Some((1, 1))), 30, "no pressure without it");
    assert_eq!(rig.pipeline.reads.load(Ordering::SeqCst), 0);

    rig.watch();
    let start = rig.clock.now_ms();
    rig.requests(30, Some((1, 0)));
    let span = u64::try_from(rig.clock.now_ms() - start).unwrap();
    let most = 1 + span / u64::try_from(READ_EVERY.as_millis()).unwrap();
    let reads = rig.pipeline.reads.load(Ordering::SeqCst) as u64;
    assert!((2..=most).contains(&reads), "{reads} reads in {span} ms");
}

/// Starts nothing.
struct NoPipeline;

impl ProgramLauncher for NoPipeline {
    fn setup(&self) -> Result<String, String> {
        Err("Nothing to capture in a test.".to_owned())
    }

    fn launch(&self, _rate: ProgramRate) -> Result<ProgramPipeline, String> {
        Err("Nothing to capture in a test.".to_owned())
    }
}

#[test]
fn the_app_hands_its_program_to_the_previews_and_no_pipeline_is_no_pressure() {
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::new(NoPipeline),
        Arc::new(Muxer::default()),
    ));
    let load = ProgramLoad::new();
    load.watch(&outputs);
    assert!(load.watching());
    load.signal().set(PreviewPressure::Critical);
    load.update(Duration::from_secs(1));
    assert_eq!(load.signal().get(), PreviewPressure::Normal);

    // What the composition root does with the program it streams from.
    let mut services = openrecord_ui::UiServices::in_memory();
    let audio = Arc::new(AppAudio::still_starting(AudioEncoders::platform()));
    crate::stats::with_media_meters(&mut services, &audio, &outputs, None);
    assert!(program_load().watching());
}
