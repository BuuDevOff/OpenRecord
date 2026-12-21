use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use futures::executor::block_on;
use openrecord_domain::ids::SceneId;
use openrecord_domain::source::{CaptureTarget, SourceKind, SourceKindTag};
use openrecord_media_core::{ColorSpace, FrameStorage, PixelFormat, SystemMediaClock, Timestamp};

use super::*;
use crate::ports::compositor::CanvasFormat;

/// A small canvas in the fake pipeline's format.
const CANVAS: CanvasFormat = crate::services::program_output::fakes::CANVAS;

/// What the fake composer was asked: layers and sources of each compose.
type Composed = Arc<Mutex<Vec<(usize, usize, Timestamp)>>>;

/// Records what it composes and returns a grey frame of the canvas.
#[derive(Debug)]
struct FakeComposer {
    composed: Composed,
}

impl SceneComposer for FakeComposer {
    fn canvas(&self) -> CanvasFormat {
        CANVAS
    }

    fn compose(
        &mut self,
        scene: &Scene,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        self.composed
            .lock()
            .unwrap()
            .push((scene.layers.len(), sources.len(), pts));
        let size = (CANVAS.width * CANVAS.height * 3 / 2) as usize;
        Ok(VideoFrame::Cpu {
            format: CANVAS.pixel_format,
            width: CANVAS.width,
            height: CANVAS.height,
            stride: CANVAS.width,
            data: Arc::from(vec![128_u8; size].into_boxed_slice()),
            color_space: CANVAS.color_space,
            pts,
        })
    }
}

/// Refuses every image.
struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _path: &Path) -> Result<VideoFrame, String> {
        Err("No images here.".into())
    }
}

struct Fixture {
    scenes: Arc<SceneService>,
    scene: SceneId,
    composed: Composed,
    canvas: Arc<ProgramCanvas>,
}

/// A canvas over an empty active scene, without capture.
fn fixture() -> Fixture {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let composed = Composed::default();
    let made = Arc::clone(&composed);
    let canvas = Arc::new(ProgramCanvas::new(
        Arc::clone(&scenes),
        CanvasPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::new(NoImages),
            composer: Arc::new(move |canvas| {
                assert_eq!(canvas, CANVAS);
                Ok(Box::new(FakeComposer {
                    composed: Arc::clone(&made),
                }) as Box<dyn SceneComposer>)
            }),
        },
        CanvasConfig {
            canvas: CANVAS,
            background: [0, 0, 0],
        },
        Arc::new(SystemMediaClock::new()),
    ));
    Fixture {
        scenes,
        scene,
        composed,
        canvas,
    }
}

fn config(frame_rate: FrameRate, queue: usize) -> VideoCaptureConfig {
    VideoCaptureConfig {
        frame_rate,
        frame_queue_capacity: queue,
        ..VideoCaptureConfig::default()
    }
}

fn open(f: &Fixture, frame_rate: FrameRate, queue: usize) -> VideoCaptureOpenResult {
    block_on(
        f.canvas
            .open(&f.canvas.descriptor(), config(frame_rate, queue)),
    )
    .expect("it opens")
}

fn wait_for(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn an_empty_scene_still_gives_a_frame_every_slot() {
    let f = fixture();
    let mut opened = open(&f, FrameRate { num: 100, den: 1 }, 256);
    opened.session.start().unwrap();
    std::thread::sleep(Duration::from_millis(400));
    opened.session.stop().unwrap();
    let frames: Vec<CapturedVideoFrame> = opened.frames.try_iter().collect();
    // 100 a second for 0.4 s; a loaded machine skips slots rather than
    // catching up, so the bound is loose.
    assert!((10..=45).contains(&frames.len()), "{} frames", frames.len());
    for pair in frames.windows(2) {
        assert!(pair[0].capture_pts.as_nanos().unwrap() < pair[1].capture_pts.as_nanos().unwrap());
    }
    for frame in &frames {
        assert_eq!(frame.frame.size(), (CANVAS.width, CANVAS.height));
        assert_eq!(frame.frame.pts(), frame.capture_pts);
        assert_eq!(frame.source.as_str(), CANVAS_SOURCE_ID);
    }
    let metrics = opened.session.metrics();
    assert_eq!(metrics.frames_delivered, frames.len() as u64);
    assert_eq!(metrics.frames_dropped, 0);
    assert!(f
        .composed
        .lock()
        .unwrap()
        .iter()
        .all(|&(layers, sources, _)| layers == 0 && sources == 0));
    assert_eq!(f.canvas.shown(), CanvasShown::default());
}

#[test]
fn the_active_scene_is_composed_with_its_sources() {
    let f = fixture();
    f.scenes
        .add_source(f.scene, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    let mut opened = open(&f, FrameRate { num: 200, den: 1 }, 512);
    opened.session.start().unwrap();
    wait_for("the colour composed", || {
        f.composed
            .lock()
            .unwrap()
            .iter()
            .any(|&(layers, sources, _)| layers == 1 && sources == 1)
    });
    assert_eq!(f.canvas.shown().layers, 1);
    // A source added while it runs is composed too.
    f.scenes
        .add_source(f.scene, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    wait_for("both colours composed", || {
        f.composed
            .lock()
            .unwrap()
            .iter()
            .any(|&(layers, sources, _)| layers == 2 && sources == 2)
    });
    opened.session.stop().unwrap();
}

#[test]
fn a_source_that_cannot_be_drawn_is_said_and_the_canvas_keeps_its_pace() {
    let f = fixture();
    let window = SourceKind::Window {
        target: Some(CaptureTarget {
            key: "window:one".into(),
            label: "A window".into(),
        }),
        cursor: true,
    };
    let (source, _) = f.scenes.add_source(f.scene, window, None).unwrap();
    let mut opened = open(&f, FrameRate { num: 200, den: 1 }, 512);
    opened.session.start().unwrap();
    wait_for("the reason", || !f.canvas.shown().not_drawn.is_empty());
    let shown = f.canvas.shown();
    assert_eq!(shown.layers, 0);
    assert_eq!(shown.not_drawn.len(), 1);
    assert_eq!(shown.not_drawn[0].source, source);
    assert_eq!(shown.not_drawn[0].reason, "No capture here.");
    wait_for("frames meanwhile", || opened.frames.len() >= 5);
    opened.session.stop().unwrap();
}

#[test]
fn a_full_queue_drops_frames_and_says_so_on_the_next() {
    let f = fixture();
    let mut opened = open(&f, FrameRate { num: 200, den: 1 }, 1);
    opened.session.start().unwrap();
    wait_for("drops", || opened.session.metrics().frames_dropped >= 3);
    let _first = opened.frames.recv().unwrap();
    let next = opened
        .frames
        .recv_timeout(Duration::from_secs(1))
        .expect("a frame after room was made");
    assert!(next.dropped_since_last >= 1, "{}", next.dropped_since_last);
    opened.session.stop().unwrap();
}

#[test]
fn the_session_starts_once_and_stop_closes_it() {
    let f = fixture();
    let mut opened = open(&f, FrameRate { num: 100, den: 1 }, 8);
    opened.session.start().unwrap();
    assert!(opened.session.start().is_err());
    opened.session.stop().unwrap();
    let composed = f.composed.lock().unwrap().len();
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(
        f.composed.lock().unwrap().len(),
        composed,
        "nothing after stop"
    );
    opened.session.stop().unwrap();
}

#[test]
fn only_the_canvas_opens_and_a_composer_that_cannot_be_made_says_why() {
    let f = fixture();
    let mut other = f.canvas.descriptor();
    other.id = CaptureSourceId::new("display:one");
    assert!(matches!(
        block_on(f.canvas.open(&other, config(FrameRate::FPS_30, 2))),
        Err(CaptureError::UnsupportedConfig(_))
    ));
    let canvas = ProgramCanvas::new(
        Arc::clone(&f.scenes),
        CanvasPorts {
            capture: None,
            capture_unavailable: String::new(),
            images: Arc::new(NoImages),
            composer: Arc::new(|_| Err("No GPU.".into())),
        },
        CanvasConfig {
            canvas: CANVAS,
            background: [0, 0, 0],
        },
        Arc::new(SystemMediaClock::new()),
    );
    match block_on(canvas.open(&canvas.descriptor(), config(FrameRate::FPS_30, 2))) {
        Err(CaptureError::InitializationFailed(reason)) => assert_eq!(reason, "No GPU."),
        other => panic!("{other:?}"),
    }
    let sources = block_on(f.canvas.enumerate()).unwrap();
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].id.as_str(), CANVAS_SOURCE_ID);
    assert_eq!(sources[0].kind, VideoSourceKind::Canvas);
}

#[test]
fn the_pass_through_hands_on_frames_of_the_canvas_only() {
    let f = fixture();
    let mut frames = f.canvas.pass_through(FrameStorage::Cpu);
    assert_eq!(frames.canvas(), CANVAS);
    assert_eq!(frames.output_storage(), FrameStorage::Cpu);
    let mut composer = FakeComposer {
        composed: Composed::default(),
    };
    let frame = composer
        .compose(&Scene::default(), &[], Timestamp::from_nanos(5))
        .unwrap();
    assert_eq!(frames.convert(&frame).unwrap().pts(), frame.pts());
    let wrong = VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: CANVAS.width,
        height: CANVAS.height,
        stride: CANVAS.width * 4,
        data: Arc::from(vec![0_u8; (CANVAS.width * CANVAS.height * 4) as usize]),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(5),
    };
    assert!(frames.convert(&wrong).is_err());
}

/// Record over the canvas: the fake encoder and muxer of the program
/// tests, with the canvas as the pipeline's capture source.
mod program {
    use super::*;
    use crate::ports::encoding::{
        BackendId, GopConfig, LatencyMode, QualityPreset, VideoCodec, VideoEncoderConfig,
    };
    use crate::ports::muxing::{Container, MuxingPort};
    use crate::ports::streaming::NalFraming;
    use crate::services::mux_loop::SyncPolicy;
    use crate::services::program_output::fakes::{
        fake_rate, wait_until, FakeEncoding, KeepingMuxing, GOP,
    };
    use crate::services::program_output::{
        ProgramLauncher, ProgramOutputs, ProgramPipeline, ProgramPlan, ProgramRate, RecordingTarget,
    };
    use crate::services::recording::RecordingOutput;

    struct CanvasLauncher {
        canvas: Arc<ProgramCanvas>,
        encoding: FakeEncoding,
        clock: Arc<dyn MediaClock>,
    }

    impl ProgramLauncher for CanvasLauncher {
        fn setup(&self) -> Result<String, String> {
            Ok("The scene".into())
        }

        fn launch(&self, rate: ProgramRate) -> Result<ProgramPipeline, String> {
            let plan = ProgramPlan {
                source: self.canvas.descriptor(),
                capture: VideoCaptureConfig {
                    frame_rate: FrameRate::FPS_30,
                    frame_queue_capacity: 4,
                    ..VideoCaptureConfig::default()
                },
                encoder_backend: BackendId::new("fake"),
                encoder: VideoEncoderConfig {
                    codec: VideoCodec::H264,
                    input_pixel_format: CANVAS.pixel_format,
                    width: CANVAS.width,
                    height: CANVAS.height,
                    frame_rate: FrameRate::FPS_30,
                    color_space: CANVAS.color_space,
                    rate_control: fake_rate(rate),
                    gop: GopConfig {
                        keyframe_interval_frames: u32::try_from(GOP).unwrap(),
                        max_b_frames: 0,
                        scene_cut_detection: false,
                    },
                    preset: QualityPreset::Balanced,
                    latency: LatencyMode::LowLatency,
                },
                repeat_after: None,
                nal_framing: NalFraming::LengthPrefixed,
                packet_queue_capacity: 8,
                drain_timeout: Duration::from_secs(5),
            };
            block_on(ProgramPipeline::start_with_audio(
                plan,
                None,
                Arc::clone(&self.clock),
                self.canvas.as_ref(),
                &self.encoding,
                Box::new(self.canvas.pass_through(FrameStorage::Cpu)),
            ))
            .map_err(|error| error.to_string())
        }
    }

    #[test]
    fn a_recording_on_the_canvas_gets_its_frames_and_leaves_its_pause_out() {
        let f = fixture();
        f.scenes
            .add_source(f.scene, SourceKindTag::Color.default_kind(), None)
            .unwrap();
        let muxing = Arc::new(KeepingMuxing::default());
        let outputs = ProgramOutputs::new(
            Arc::new(CanvasLauncher {
                canvas: Arc::clone(&f.canvas),
                encoding: FakeEncoding::default(),
                clock: Arc::new(SystemMediaClock::new()),
            }),
            Arc::clone(&muxing) as Arc<dyn MuxingPort>,
        );
        let recording = outputs
            .start_recording(RecordingTarget {
                container: Container::FMp4,
                sync_policy: SyncPolicy::Never,
                output: RecordingOutput {
                    sink: Box::new(Vec::<u8>::new()),
                    journal: None,
                },
            })
            .expect("the recording starts on the canvas");
        wait_until("10 packets", || muxing.len(0) >= 10);
        outputs.pause_recording().expect("it pauses");
        // The pause starts on the next frame of the grid: read once that
        // frame has passed.
        std::thread::sleep(Duration::from_millis(100));
        let at_pause = recording.recorded();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(recording.recorded(), at_pause, "frozen while paused");
        outputs.resume_recording().expect("it resumes");
        let before = muxing.len(0);
        wait_until("10 more packets", || muxing.len(0) >= before + 10);
        let report = outputs.stop_recording().expect("it stops");
        assert_eq!(report.pauses.len(), 1);
        assert!(report.sent >= 20, "{} sent", report.sent);
        // The canvas composed the colour for every frame it delivered.
        assert!(f
            .composed
            .lock()
            .unwrap()
            .iter()
            .all(|&(layers, _, _)| layers <= 1));
        // Its first packet is a keyframe, and the timestamps rise.
        let file = muxing.file(0);
        assert!(file[0].1, "the first packet is a keyframe");
        assert!(file.windows(2).all(|pair| pair[0].0 < pair[1].0));
        println!(
            "{} packets, {} sent, recorded {:?}, pause {:?}",
            file.len(),
            report.sent,
            report.recorded,
            report.pauses
        );
    }
}
