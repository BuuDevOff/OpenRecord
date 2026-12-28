//! A display captured on the device the program is composed on (ADR-0061
//! section 14) is drawn by the canvas Record, Go Live and the virtual
//! camera use, with no trip through the CPU. On the WARP software
//! rasterizer, with a fake capture that delivers one texture: no display
//! is captured, no hardware GPU or encoder is used.

use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use futures::executor::block_on;
use openrecord_application::ports::capture::{
    CaptureError, CaptureEvent, CaptureSourceId, CapturedVideoFrame, PermissionKind,
    PermissionState, VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult,
    VideoCapturePort, VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_application::services::scene::SceneService;
use openrecord_application::ApplicationError;
use openrecord_capture::ImageFileLoader;
use openrecord_domain::source::{CaptureTarget, SourceKind};
use openrecord_gpu::d3d11::{
    read_texture, write_texture, AdapterPreference, D3d11Device, PooledTexture, TexturePool,
    TexturePoolConfig,
};
use openrecord_media_core::{
    ColorSpace, FrameRate, MediaClock, PixelFormat, SystemMediaClock, VideoFrame,
};

use super::{device_canvas, SceneShape, SceneSource};

const DISPLAY: &str = "fake-display";
const SIZE: (u32, u32) = (320, 180);

/// A session that keeps its queues open.
#[derive(Debug)]
struct Held {
    descriptor: VideoCaptureSourceDescriptor,
    _events: crossbeam_channel::Sender<CaptureEvent>,
}

impl VideoCaptureSession for Held {
    fn start(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.descriptor
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot::default()
    }
}

/// A display that is white all over, delivered once as a texture of
/// `device`, as the zero-copy capture delivers.
struct WhiteDisplay {
    device: Arc<D3d11Device>,
    clock: Arc<dyn MediaClock>,
}

impl WhiteDisplay {
    fn frame(&self) -> VideoFrame {
        let (width, height) = SIZE;
        let pool = TexturePool::new(Arc::clone(&self.device), TexturePoolConfig::bgra8(1)).unwrap();
        let texture = pool.acquire(width, height).unwrap();
        let pixels = vec![255; (width * height * 4) as usize];
        write_texture(
            &self.device.lock_context(),
            texture.texture(),
            &pixels,
            width * 4,
        )
        .unwrap();
        VideoFrame::Gpu {
            format: PixelFormat::Bgra8,
            width,
            height,
            handle: texture.into_handle(),
            color_space: ColorSpace::SRGB,
            pts: self.clock.now(),
        }
    }
}

#[async_trait]
impl VideoCapturePort for WhiteDisplay {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![VideoCaptureSourceDescriptor {
            id: CaptureSourceId::new(DISPLAY),
            kind: VideoSourceKind::Display,
            display_name: "Display".into(),
            native_resolution: Some(SIZE),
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
        config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        let (frames_tx, frames) = crossbeam_channel::bounded(config.frame_queue_capacity);
        let (events_tx, events) = crossbeam_channel::bounded(1);
        frames_tx
            .send(CapturedVideoFrame {
                frame: self.frame(),
                source: source.id.clone(),
                capture_pts: self.clock.now(),
                dropped_since_last: 0,
            })
            .unwrap();
        Ok(VideoCaptureOpenResult {
            session: Box::new(Held {
                descriptor: source.clone(),
                _events: events_tx,
            }),
            frames,
            events,
        })
    }
}

/// The luma in the middle of `frame`, an NV12 texture of `device`.
fn middle_luma(device: &D3d11Device, frame: &VideoFrame) -> u8 {
    let VideoFrame::Gpu { handle, .. } = frame else {
        panic!("composed on the device");
    };
    let texture = PooledTexture::from_handle(handle, device).unwrap();
    let image = read_texture(&device.lock_context(), texture.texture()).unwrap();
    image.data[90 * image.stride as usize + 160]
}

#[test]
fn a_display_captured_on_the_canvas_device_is_drawn_in_the_program() {
    let device = D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Display")).unwrap();
    scenes.set_active(scene).unwrap();
    let display = SourceKind::Display {
        target: Some(CaptureTarget {
            key: DISPLAY.into(),
            label: "Display".into(),
        }),
        cursor: true,
    };
    scenes.add_source(scene, display, None).unwrap();
    let source = SceneSource {
        scenes,
        images: Arc::new(ImageFileLoader::new()),
        reconnects: None,
        widgets: None,
    };
    let shape = SceneShape {
        canvas: CanvasFormat {
            width: SIZE.0,
            height: SIZE.1,
            pixel_format: PixelFormat::Nv12,
            color_space: ColorSpace::BT709_SDR,
        },
        frame_rate: FrameRate::FPS_30,
        encoded: SIZE,
    };
    let capture = Arc::new(WhiteDisplay {
        device: Arc::clone(&device),
        clock: Arc::clone(&clock),
    });
    let canvas = device_canvas(&device, &source, None, Some(capture), shape, &clock);
    let config = VideoCaptureConfig {
        frame_rate: FrameRate::FPS_30,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).expect("it opens");
    opened.session.start().unwrap();
    // Generous: WARP is slow on a loaded machine.
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let shown = canvas.shown();
        if let Ok(captured) = opened.frames.recv_timeout(Duration::from_secs(10)) {
            if middle_luma(&device, &captured.frame) > 200 {
                break;
            }
        }
        assert!(
            Instant::now() < deadline,
            "the display is not drawn: {shown:?}"
        );
    }
    let shown = canvas.shown();
    opened.session.stop().unwrap();
    assert_eq!((shown.layers, shown.not_drawn), (1, Vec::new()));
}
