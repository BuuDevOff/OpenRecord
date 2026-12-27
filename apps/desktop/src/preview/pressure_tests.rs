//! The previews draw less often while the program pipeline loses frames
//! (TASK.md 4.9, ADR-0106), over fake totals and a clock the test moves:
//! no pipeline, GPU or window. Draw requests of an unchanged scene come
//! one preview frame (33 ms) apart, as the preview's loop sends them.

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

use async_trait::async_trait;
use crossbeam_channel::Sender;
use openrecord_application::ports::capture::{
    CaptureError, CaptureEvent, CaptureSourceId, CapturedVideoFrame, PermissionKind,
    PermissionState, VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult,
    VideoCapturePort, VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_application::ports::compositor::{
    CompositorError, LayerFilter, Scene, SceneFilterer,
};
use openrecord_application::ports::program::{PreviewRenderer, ProgramPreview, StillImageLoader};
use openrecord_application::services::program_output::{
    ProgramLauncher, ProgramPipeline, ProgramRate,
};
use openrecord_application::services::program_preview::{
    PreviewConfig, PreviewPorts, ProgramPreviewService,
};
use openrecord_application::services::scene::SceneService;
use openrecord_application::ApplicationError;
use openrecord_compositor::CpuSceneFilterer;
use openrecord_domain::scene::{ColorCorrection, SourceFilter};
use openrecord_domain::source::{CaptureTarget, SourceKind};
use openrecord_media_core::{ColorSpace, MediaClock, PixelFormat, Timestamp, VideoFrame};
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
    // Said by the preview as it starts.
    preview.paced_at(Duration::from_millis(33));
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

const DISPLAY: &str = "display:one";

/// One display, whose pictures the test sends.
#[derive(Default)]
struct Display(Mutex<Option<OpenedDisplay>>);

/// The frame sender of the capture opened, and its event sender, kept so
/// that the capture does not end.
type OpenedDisplay = (Sender<CapturedVideoFrame>, Sender<CaptureEvent>);

/// A capture that starts and stops nothing.
#[derive(Debug)]
struct Session(VideoCaptureSourceDescriptor);

impl VideoCaptureSession for Session {
    fn start(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.0
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot::default()
    }
}

#[async_trait]
impl VideoCapturePort for Display {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![VideoCaptureSourceDescriptor {
            id: CaptureSourceId::new(DISPLAY),
            kind: VideoSourceKind::Display,
            display_name: "Display one".to_owned(),
            native_resolution: None,
            max_frame_rate: None,
            supports_hdr: false,
            has_audio: false,
        }])
    }

    async fn permission_state(
        &self,
        _kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        Ok(PermissionState::Granted)
    }

    async fn open(
        &self,
        source: &VideoCaptureSourceDescriptor,
        _config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        let (sender, frames) = crossbeam_channel::bounded(4);
        let (events_sender, events) = crossbeam_channel::bounded(4);
        *self.0.lock().unwrap() = Some((sender, events_sender));
        Ok(VideoCaptureOpenResult {
            session: Box::new(Session(source.clone())),
            frames,
            events,
        })
    }
}

impl Display {
    fn opened(&self) -> bool {
        self.0.lock().unwrap().is_some()
    }

    /// A 4 x 4 picture all of `shade`.
    fn shows(&self, shade: u8) {
        let pts = Timestamp::from_nanos(0);
        let frame = CapturedVideoFrame {
            frame: VideoFrame::Cpu {
                format: PixelFormat::Bgra8,
                width: 4,
                height: 4,
                stride: 16,
                data: Arc::from([shade; 64]),
                color_space: ColorSpace::SRGB,
                pts,
            },
            source: CaptureSourceId::new(DISPLAY),
            capture_pts: pts,
            dropped_since_last: 0,
        };
        self.0
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .0
            .send(frame)
            .unwrap();
    }
}

/// Refuses every image: the scene has none.
struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _path: &std::path::Path) -> Result<VideoFrame, String> {
        Err("No images here.".to_owned())
    }
}

/// The shade of the last source of each frame drawn, a filtered copy when
/// there is one.
#[derive(Default)]
struct Shades(Mutex<Vec<u8>>);

impl PreviewRenderer for Shades {
    fn render(
        &self,
        _scene: &Scene,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CompositorError> {
        if let Some(VideoFrame::Cpu { data, .. }) = sources.last() {
            self.0.lock().unwrap().push(data[0]);
        }
        Ok(vec![0; (width * height * 4) as usize])
    }
}

/// Counts what the preview asks of the renderer inside.
struct Asked {
    inner: Arc<dyn PreviewRenderer>,
    asks: Arc<AtomicUsize>,
}

impl PreviewRenderer for Asked {
    fn paced_at(&self, interval: Duration) {
        self.inner.paced_at(interval);
    }

    fn admits(&self, changed: bool) -> bool {
        let admitted = self.inner.admits(changed);
        self.asks.fetch_add(1, Ordering::SeqCst);
        admitted
    }

    fn render(
        &self,
        scene: &Scene,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CompositorError> {
        self.inner.render(scene, sources, width, height)
    }
}

/// Counts the scenes the filters of the app are run on.
struct CountedFilters {
    filters: CpuSceneFilterer,
    runs: AtomicUsize,
}

impl SceneFilterer for CountedFilters {
    fn filter_scene(
        &self,
        scene: &Scene,
        filters: &[Vec<LayerFilter>],
        sources: &[VideoFrame],
    ) -> Result<(Scene, Vec<VideoFrame>), CompositorError> {
        self.runs.fetch_add(1, Ordering::SeqCst);
        self.filters.filter_scene(scene, filters, sources)
    }
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn under_load_the_last_picture_of_a_source_is_drawn_and_only_it_is_filtered() {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let display = SourceKind::Display {
        target: Some(CaptureTarget {
            key: DISPLAY.to_owned(),
            label: "Display one".to_owned(),
        }),
        cursor: false,
    };
    let (_, item) = scenes.add_source(scene, display, None).unwrap();
    // The image itself comes out of the filter, as another buffer.
    let filter = SourceFilter::ColorCorrection(ColorCorrection::default());
    scenes.add_item_filter(scene, item, filter).unwrap();

    let clock = Arc::new(Clock::default());
    let shades = Arc::new(Shades::default());
    let load = Arc::new(ProgramLoad::new());
    load.signal().set(PreviewPressure::Critical);
    let asks = Arc::new(AtomicUsize::new(0));
    let renderer = Asked {
        inner: around(Arc::clone(&shades) as _, Arc::clone(&clock) as _, &load),
        asks: Arc::clone(&asks),
    };
    let capture = Arc::new(Display::default());
    let filters = Arc::new(CountedFilters {
        filters: CpuSceneFilterer::new(),
        runs: AtomicUsize::new(0),
    });
    let preview = ProgramPreviewService::new(
        Arc::clone(&scenes),
        PreviewPorts {
            capture: Some(Arc::clone(&capture) as _),
            capture_unavailable: String::new(),
            images: Arc::new(NoImages),
            renderer: Arc::new(renderer),
        },
        PreviewConfig::DEFAULT,
    )
    .with_filters(Arc::clone(&filters) as _);
    let drawn = || shades.0.lock().unwrap().clone();

    preview.start(4, 4);
    wait_for("the capture", || capture.opened());
    capture.shows(10);
    wait_for("the first picture", || drawn() == [10]);

    // Three more within the spacing of the throttle, whose clock stands
    // still, then nothing: each is looked at and put off.
    for shade in [20, 30, 40] {
        capture.shows(shade);
        // The first ask to come may have looked before the picture did.
        let since = asks.load(Ordering::SeqCst);
        wait_for("two asks", || asks.load(Ordering::SeqCst) >= since + 2);
    }
    clock.advance_ms(1_000);
    wait_for("the last picture", || drawn().last() == Some(&40));
    preview.stop();
    assert_eq!(drawn(), [10, 40]);
    assert_eq!(filters.runs.load(Ordering::SeqCst), 2);
}
