//! The canvas draws the full-screen game while the clips ask for it, and
//! the scene again as soon as they do not (ADR-0364), over a fake capture
//! port, on the CPU.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use futures::executor::block_on;
use openrecord_domain::source::SourceKindTag;
use openrecord_media_core::{ColorSpace, PixelFormat, SystemMediaClock, Timestamp};

use super::*;
use crate::ports::capture::GAME_SOURCE_ID;
use crate::services::program_output::fakes::CANVAS;

/// The layers of each scene composed: how many, and the first one's width.
type Composed = Arc<Mutex<Vec<(usize, f32)>>>;

#[derive(Debug)]
struct Kept(Composed);

impl SceneComposer for Kept {
    fn canvas(&self) -> CanvasFormat {
        CANVAS
    }

    fn compose(
        &mut self,
        scene: &Scene,
        _sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        let first = scene.layers.first().map_or(0.0, |layer| layer.rect.width);
        self.0.lock().unwrap().push((scene.layers.len(), first));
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
    fn load(&self, _path: &std::path::Path) -> Result<VideoFrame, String> {
        Err("No images here.".into())
    }
}

/// A game twice as wide as it is high, captured while a session is open.
#[derive(Default)]
struct Game {
    opened: AtomicUsize,
    open: Arc<AtomicBool>,
}

#[derive(Debug)]
struct Playing {
    descriptor: VideoCaptureSourceDescriptor,
    open: Arc<AtomicBool>,
    _frames: Sender<CapturedVideoFrame>,
}

impl VideoCaptureSession for Playing {
    fn start(&mut self) -> Result<(), CaptureError> {
        self.open.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        self.open.store(false, Ordering::SeqCst);
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.descriptor
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot::default()
    }
}

#[async_trait]
impl VideoCapturePort for Game {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![VideoCaptureSourceDescriptor {
            id: CaptureSourceId::new(GAME_SOURCE_ID),
            kind: VideoSourceKind::Game,
            display_name: "Full-screen game".into(),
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
        self.opened.fetch_add(1, Ordering::SeqCst);
        let (sender, frames) = bounded(1);
        let (_, events) = bounded(1);
        let pts = Timestamp::from_nanos(0);
        let frame = VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: 4,
            height: 2,
            stride: 16,
            data: Arc::from(vec![0_u8; 32].into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts,
        };
        sender
            .send(CapturedVideoFrame {
                frame,
                source: source.id.clone(),
                capture_pts: pts,
                dropped_since_last: 0,
            })
            .expect("room for one");
        Ok(VideoCaptureOpenResult {
            session: Box::new(Playing {
                descriptor: source.clone(),
                open: Arc::clone(&self.open),
                _frames: sender,
            }),
            frames,
            events,
        })
    }
}

#[test]
fn the_game_takes_the_place_of_the_scene_only_while_it_is_asked_for() {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    for _ in 0..2 {
        scenes
            .add_source(scene, SourceKindTag::Color.default_kind(), None)
            .unwrap();
    }
    let composed = Composed::default();
    let made = Arc::clone(&composed);
    let game = Arc::new(Game::default());
    let picture = Arc::new(GamePicture::default());
    let canvas = ProgramCanvas::new(
        scenes,
        CanvasPorts {
            capture: Some(Arc::clone(&game) as _),
            capture_unavailable: String::new(),
            images: Arc::new(NoImages),
            composer: Arc::new(move |_| {
                Ok(Box::new(Kept(Arc::clone(&made))) as Box<dyn SceneComposer>)
            }),
        },
        CanvasConfig {
            canvas: CANVAS,
            background: [0, 0, 0],
        },
        Arc::new(SystemMediaClock::new()),
    )
    .with_game(Arc::clone(&picture));
    let mut opened = block_on(canvas.open(
        &canvas.descriptor(),
        VideoCaptureConfig {
            frame_rate: FrameRate { num: 100, den: 1 },
            frame_queue_capacity: 1024,
            ..VideoCaptureConfig::default()
        },
    ))
    .expect("it opens");
    opened.session.start().unwrap();
    let next = |game: bool| {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let frame = opened
                .frames
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .expect("a frame");
            if (frame.source.as_str() == GAME_FRAME) == game {
                return frame;
            }
        }
    };

    next(false);
    assert_eq!(
        game.opened.load(Ordering::SeqCst),
        0,
        "not captured unasked"
    );
    assert_eq!(composed.lock().unwrap().last().map(|last| last.0), Some(2));

    picture.want(true);
    next(true);
    assert!(game.open.load(Ordering::SeqCst));
    let drawn = composed.lock().unwrap().iter().copied().find(|c| c.0 == 1);
    #[allow(clippy::cast_precision_loss)]
    let across = CANVAS.width as f32;
    assert_eq!(drawn, Some((1, across)), "the game alone, whole");

    picture.want(false);
    let back = next(false);
    assert!(!picture.compose(back.capture_pts));
    next(false);
    assert!(
        !game.open.load(Ordering::SeqCst),
        "the game is captured no more"
    );
    assert_eq!(composed.lock().unwrap().last().map(|last| last.0), Some(2));
    opened.session.stop().unwrap();
}
