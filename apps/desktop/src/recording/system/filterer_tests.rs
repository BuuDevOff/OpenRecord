//! The program canvas's filters on Direct3D 11 (ADR-0127), on the WARP
//! software rasterizer: no GPU, capture or encoder. The filterer gives
//! the bytes of the CPU reference for a CPU source, and the canvas made
//! as the NVENC program makes it composes a filtered layer in its blend
//! mode on the device, and its frames show a mask file and a chroma key.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::capture::{VideoCaptureConfig, VideoCapturePort};
use openrecord_application::ports::compositor::{
    CanvasFormat, Layer, LayerFilter, Rect, Scene, SceneFilterer,
};
use openrecord_application::services::scene::SceneService;
use openrecord_capture::ImageFileLoader;
use openrecord_domain::canvas::Size;
use openrecord_domain::scene::{
    BlendMode, ChromaKey, ColorCorrection, ImageMask, MaskChannel, SourceFilter,
};
use openrecord_domain::source::{SourceKind, SourceKindTag};
use openrecord_gpu::d3d11::{read_texture, AdapterPreference, D3d11Device, PooledTexture};
use openrecord_media_core::{
    ColorSpace, FrameRate, MediaClock, PixelFormat, SystemMediaClock, Timestamp, VideoFrame,
};

use super::filterer::DeviceFilterer;
use super::{device_canvas, SceneShape, SceneSource};

const CANVAS: CanvasFormat = CanvasFormat {
    width: 320,
    height: 180,
    pixel_format: PixelFormat::Nv12,
    color_space: ColorSpace::BT709_SDR,
};

fn warp() -> Arc<D3d11Device> {
    D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows")
}

fn brighter() -> ColorCorrection {
    ColorCorrection {
        brightness: 0.2,
        ..ColorCorrection::default()
    }
}

/// A 4 × 4 BGRA frame of a grey ramp.
fn ramp() -> VideoFrame {
    let data: Vec<u8> = (0..16_u8)
        .flat_map(|index| {
            let level = index * 12;
            [level, level, level, 255]
        })
        .collect();
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: 4,
        height: 4,
        stride: 16,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

#[test]
fn a_cpu_source_is_filtered_as_the_cpu_reference_filters_it() {
    let filterer = DeviceFilterer::new(warp(), CANVAS);
    let scene = Scene {
        background: [0, 0, 0],
        layers: vec![
            Layer::new(0, Rect::new(0.0, 0.0, 160.0, 90.0)),
            Layer::new(0, Rect::new(160.0, 90.0, 160.0, 90.0)),
        ],
    };
    let chains = vec![Vec::new(), vec![LayerFilter::ColorCorrection(brighter())]];
    let sources = vec![ramp()];
    let (drawn, frames) = filterer
        .filter_scene(&scene, &chains, &sources)
        .expect("the layers are filtered");
    let (reference, expected) =
        openrecord_compositor::filters::filter_scene(&scene, &chains, &sources).unwrap();
    assert_eq!(drawn, reference);
    assert_eq!(drawn.layers[0].source, 0, "no chain: the source itself");
    assert_ne!(drawn.layers[1].source, 0, "a filtered copy");
    assert_eq!(frames.len(), expected.len());
    let bytes = |frame: &VideoFrame| match frame {
        VideoFrame::Cpu { data, .. } => data.to_vec(),
        VideoFrame::Gpu { .. } => panic!("a CPU source stays on the CPU"),
    };
    for (got, want) in frames.iter().zip(&expected) {
        assert_eq!(bytes(got), bytes(want));
    }
    assert_ne!(bytes(&frames[1]), bytes(&sources[0]), "brighter");
}

#[test]
fn the_program_canvas_composes_filtered_layers_on_the_device() {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Filters")).unwrap();
    scenes.set_active(scene).unwrap();
    scenes
        .add_source(scene, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    let (_, upper) = scenes
        .add_source(scene, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    scenes
        .set_item_blend(scene, upper, BlendMode::Screen)
        .unwrap();
    scenes
        .add_item_filter(scene, upper, SourceFilter::ColorCorrection(brighter()))
        .unwrap();
    let source = SceneSource {
        scenes,
        images: Arc::new(ImageFileLoader::new()),
        reconnects: None,
        widgets: None,
    };
    let shape = SceneShape {
        canvas: CANVAS,
        frame_rate: FrameRate::FPS_30,
        encoded: (CANVAS.width, CANVAS.height),
    };
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let canvas = device_canvas(&warp(), &source, None, None, shape, &clock);
    let config = VideoCaptureConfig {
        frame_rate: FrameRate::FPS_30,
        frame_queue_capacity: 16,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).expect("it opens");
    opened.session.start().unwrap();
    let mut frames = Vec::new();
    for _ in 0..3 {
        frames.push(
            opened
                .frames
                .recv_timeout(Duration::from_secs(10))
                .expect("a frame"),
        );
    }
    opened.session.stop().unwrap();
    for captured in &frames {
        assert_eq!(captured.frame.size(), (CANVAS.width, CANVAS.height));
        assert!(
            matches!(captured.frame, VideoFrame::Gpu { .. }),
            "composed on the device"
        );
    }
    let shown = canvas.shown();
    assert_eq!(shown.layers, 2, "{shown:?}");
    assert_eq!(shown.not_drawn, Vec::new());
    // Composed, never failed: nothing was dropped on the way.
    assert_eq!(opened.session.metrics().frames_dropped, 0);
}

/// A mask file under the system's temporary directory, removed when
/// dropped.
struct MaskFile(PathBuf);

impl MaskFile {
    /// A 4 × 4 24-bit BMP, its left half black and its right half white.
    fn write() -> Self {
        let mut data = b"BM".to_vec();
        for value in [54 + 48, 0, 54, 40, 4, 4] {
            data.extend_from_slice(&u32::to_le_bytes(value));
        }
        data.extend_from_slice(&[1, 0, 24, 0]);
        data.extend_from_slice(&[0; 24]);
        for _ in 0..4 {
            data.extend_from_slice(&[0; 6]);
            data.extend_from_slice(&[255; 6]);
        }
        let path =
            std::env::temp_dir().join(format!("openrecord-filter-mask-{}.bmp", std::process::id()));
        std::fs::write(&path, data).unwrap();
        Self(path)
    }
}

impl Drop for MaskFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The canvas draws a layer unfiltered when filtering fails, so this reads
/// the frames: a mask file hides one half of the upper layer, then a key
/// on its colour takes the rest out.
#[test]
fn the_program_frames_show_a_mask_file_and_a_chroma_key() {
    const GREEN: [u8; 3] = [0, 255, 0];
    /// Limited-range BT.709 luma of the lower colour and of the green.
    const LOWER_LUMA: u8 = 117;
    const GREEN_LUMA: u8 = 173;
    let color = |[r, g, b]: [u8; 3]| SourceKind::Color {
        rgba: u32::from_be_bytes([r, g, b, 0xFF]),
        size: Size::new(CANVAS.width, CANVAS.height),
    };
    let mask = MaskFile::write();

    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Filters")).unwrap();
    scenes.set_active(scene).unwrap();
    scenes
        .add_source(scene, color([200, 100, 50]), None)
        .unwrap();
    let (_, upper) = scenes.add_source(scene, color(GREEN), None).unwrap();
    let source = SceneSource {
        scenes: Arc::clone(&scenes),
        images: Arc::new(ImageFileLoader::new()),
        reconnects: None,
        widgets: None,
    };
    let shape = SceneShape {
        canvas: CANVAS,
        frame_rate: FrameRate::FPS_30,
        encoded: (CANVAS.width, CANVAS.height),
    };
    let device = warp();
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let canvas = device_canvas(&device, &source, None, None, shape, &clock);
    let config = VideoCaptureConfig {
        frame_rate: FrameRate::FPS_30,
        frame_queue_capacity: 16,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).expect("it opens");
    opened.session.start().unwrap();
    // The luma of the middle row, well inside each half.
    let wait_for = |what: &str, left: u8, right: u8| {
        let deadline = Instant::now() + Duration::from_secs(60);
        let mut last = None;
        while Instant::now() < deadline {
            let Ok(captured) = opened.frames.recv_timeout(Duration::from_millis(100)) else {
                continue;
            };
            let VideoFrame::Gpu { handle, .. } = &captured.frame else {
                panic!("composed on the device");
            };
            let texture = PooledTexture::from_handle(handle, &device).expect("of the device");
            let image = read_texture(&device.lock_context(), texture.texture()).expect("read");
            let row = image.row(CANVAS.height / 2);
            let shown = (row[20], row[300]);
            if shown.0.abs_diff(left) <= 1 && shown.1.abs_diff(right) <= 1 {
                return;
            }
            last = Some(shown);
        }
        panic!("never drawn: {what}; last {last:?}");
    };
    wait_for("the upper layer", GREEN_LUMA, GREEN_LUMA);
    let file = mask.0.to_string_lossy().into_owned();
    scenes
        .add_item_filter(
            scene,
            upper,
            SourceFilter::ImageMask(ImageMask {
                file: Some(file),
                channel: MaskChannel::Luma,
                invert: false,
            }),
        )
        .unwrap();
    wait_for("the mask", LOWER_LUMA, GREEN_LUMA);
    scenes
        .add_item_filter(
            scene,
            upper,
            SourceFilter::ChromaKey(ChromaKey {
                key: GREEN,
                similarity: 0.2,
                smoothness: 0.0,
                spill: 0.0,
            }),
        )
        .unwrap();
    wait_for("the key", LOWER_LUMA, LOWER_LUMA);
    opened.session.stop().unwrap();
}
