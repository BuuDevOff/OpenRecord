//! A canvas that shows one picture whatever is on air (ADR-0465), beside a
//! canvas that shows the scene: what each composes, and how many times the
//! source both show is captured.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use crossbeam_channel::{bounded, Sender};
use futures::executor::block_on;
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::source::{CaptureTarget, SourceKind, SourceKindTag};
use openrecord_domain::source_recording::SourceTarget;
use openrecord_media_core::{ColorSpace, PixelFormat, SystemMediaClock, Timestamp};

use super::*;
use crate::services::multi_canvas::CanvasCapturePort;

const CANVAS: CanvasFormat = crate::services::program_output::fakes::CANVAS;

/// The number of layers of each frame composed.
type Composed = Arc<Mutex<Vec<usize>>>;

#[derive(Debug)]
struct Counting(Composed);

impl SceneComposer for Counting {
    fn canvas(&self) -> CanvasFormat {
        CANVAS
    }

    fn compose(
        &mut self,
        scene: &Scene,
        _sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        self.0.lock().unwrap().push(scene.layers.len());
        let size = (CANVAS.width * CANVAS.height * 3 / 2) as usize;
        Ok(VideoFrame::Cpu {
            format: CANVAS.pixel_format,
            width: CANVAS.width,
            height: CANVAS.height,
            stride: CANVAS.width,
            data: Arc::from(vec![0_u8; size].into_boxed_slice()),
            color_space: CANVAS.color_space,
            pts,
        })
    }
}

struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _path: &Path) -> Result<VideoFrame, String> {
        Err("No images here.".into())
    }
}

/// A made-up display that delivers one picture each time it is opened.
#[derive(Default)]
struct Display {
    opens: AtomicUsize,
    rates: Mutex<Vec<FrameRate>>,
    kept: Mutex<Vec<Sender<CapturedVideoFrame>>>,
}

fn descriptor() -> VideoCaptureSourceDescriptor {
    VideoCaptureSourceDescriptor {
        id: CaptureSourceId::new("display:one"),
        kind: VideoSourceKind::Display,
        display_name: "A display".into(),
        native_resolution: Some((64, 36)),
        max_frame_rate: None,
        supports_hdr: false,
        has_audio: false,
    }
}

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
        Ok(vec![descriptor()])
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
        config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        self.opens.fetch_add(1, Ordering::SeqCst);
        self.rates.lock().unwrap().push(config.frame_rate);
        let (frames_tx, frames) = bounded(4);
        let (_events, events) = bounded(1);
        let pts = Timestamp::from_nanos(1);
        let _ = frames_tx.send(CapturedVideoFrame {
            frame: VideoFrame::Cpu {
                format: PixelFormat::Bgra8,
                width: 64,
                height: 36,
                stride: 256,
                data: Arc::from(vec![9_u8; 256 * 36].into_boxed_slice()),
                color_space: ColorSpace::SRGB,
                pts,
            },
            source: source.id.clone(),
            capture_pts: pts,
            dropped_since_last: 0,
        });
        self.kept.lock().unwrap().push(frames_tx);
        Ok(VideoCaptureOpenResult {
            session: Box::new(Session(source.clone())),
            frames,
            events,
        })
    }
}

struct Rig {
    scenes: Arc<SceneService>,
    main: SceneId,
    source: SourceId,
    item: SceneItemId,
    display: Arc<Display>,
    capture: Arc<dyn VideoCapturePort>,
}

/// An active scene of a colour and a display, captured through the port the
/// canvases share.
fn rig() -> Rig {
    let scenes = Arc::new(SceneService::in_memory());
    let main = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(main).unwrap();
    scenes
        .add_source(main, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    let kind = SourceKind::Display {
        target: Some(CaptureTarget {
            key: "display:one".into(),
            label: "A display".into(),
        }),
        cursor: true,
    };
    let (source, item) = scenes.add_source(main, kind, None).unwrap();
    let display = Arc::new(Display::default());
    let inner = Arc::clone(&display) as Arc<dyn VideoCapturePort>;
    let capture = CanvasCapturePort::new(inner, Arc::new(|| Some(FrameRate { num: 200, den: 1 })));
    Rig {
        scenes,
        main,
        source,
        item,
        display,
        capture: Arc::new(capture),
    }
}

/// A canvas that runs, and what it composed.
struct Running {
    opened: VideoCaptureOpenResult,
    canvas: ProgramCanvas,
    composed: Composed,
}

impl Rig {
    /// A canvas of its own at `fps`, of `target` alone when there is one.
    fn run(&self, target: Option<SourceTarget>, fps: u32) -> Running {
        let composed = Composed::default();
        let made = Arc::clone(&composed);
        let mut canvas = ProgramCanvas::new(
            Arc::clone(&self.scenes),
            CanvasPorts {
                capture: Some(Arc::clone(&self.capture)),
                capture_unavailable: "No capture here.".into(),
                images: Arc::new(NoImages),
                composer: Arc::new(move |_| Ok(Box::new(Counting(Arc::clone(&made))) as _)),
            },
            CanvasConfig {
                canvas: CANVAS,
                background: [0, 0, 0],
            },
            Arc::new(SystemMediaClock::new()),
        );
        if let Some(target) = target {
            let size = Size::new(CANVAS.width, CANVAS.height);
            let scenes = Arc::clone(&self.scenes);
            canvas = canvas.with_program(FollowedProgram::fixed(scenes, target, size));
        }
        let config = VideoCaptureConfig {
            frame_rate: FrameRate { num: fps, den: 1 },
            frame_queue_capacity: 4_096,
            ..VideoCaptureConfig::default()
        };
        let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).expect("it opens");
        opened.session.start().unwrap();
        Running {
            opened,
            canvas,
            composed,
        }
    }
}

impl Running {
    /// Wait until what is shown now has `layers` layers.
    fn shows(&self, layers: usize) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while self.canvas.shown().layers != layers {
            assert!(
                Instant::now() < deadline,
                "{layers} layers expected: {:?}",
                self.canvas.shown()
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn stop(mut self) -> Vec<usize> {
        self.opened.session.stop().unwrap();
        let composed = self.composed.lock().unwrap().clone();
        composed
    }
}

#[test]
fn a_source_the_scene_shows_is_captured_once_for_every_recording_of_it() {
    let rig = rig();
    let main = rig.run(None, 200);
    main.shows(2);
    let (scene, item) = (rig.main, rig.item);
    let alone = [
        rig.run(Some(SourceTarget::Source(rig.source)), 100),
        rig.run(Some(SourceTarget::FilteredSource { scene, item }), 50),
        rig.run(Some(SourceTarget::Scene(rig.main)), 100),
    ];
    for (running, layers) in alone.iter().zip([1, 1, 2]) {
        running.shows(layers);
    }
    assert_eq!(rig.display.opens.load(Ordering::SeqCst), 1, "one capture");
    assert_eq!(rig.display.rates.lock().unwrap()[0].num, 200);
    // The main canvas stops: the others go on with the same capture.
    main.stop();
    std::thread::sleep(Duration::from_millis(50));
    alone[0].shows(1);
    assert_eq!(rig.display.opens.load(Ordering::SeqCst), 1, "still one");
    for running in alone {
        running.stop();
    }
}

#[test]
fn what_is_on_air_does_not_change_the_picture() {
    let rig = rig();
    let alone = rig.run(Some(SourceTarget::Source(rig.source)), 100);
    alone.shows(1);
    let other = rig.scenes.add_scene(Some("Other")).unwrap();
    rig.scenes.set_active(other).unwrap();
    // Hidden in its scene, it is recorded all the same.
    rig.scenes
        .set_item_visible(rig.main, rig.item, false)
        .unwrap();
    std::thread::sleep(Duration::from_millis(100));
    alone.shows(1);
    assert!(alone.stop().iter().all(|layers| *layers <= 1));
}

#[test]
fn a_source_removed_leaves_an_empty_picture_and_the_canvas_running() {
    let rig = rig();
    let alone = rig.run(Some(SourceTarget::Source(rig.source)), 100);
    alone.shows(1);
    rig.scenes.remove_items(rig.main, &[rig.item]).unwrap();
    alone.shows(0);
    while alone.opened.frames.try_recv().is_ok() {}
    alone
        .opened
        .frames
        .recv_timeout(Duration::from_secs(30))
        .expect("pictures go on");
    alone.stop();
}
