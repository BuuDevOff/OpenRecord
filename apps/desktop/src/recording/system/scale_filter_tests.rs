//! The scale filter of an item, and its opacity, reach the program the app
//! records and streams (TASK.md 5.4, ADR-0293, ADR-0458): the scene service the item menu and
//! the transform editor change, then the app's own canvas on the WARP
//! software rasterizer, while it runs. No hardware GPU, capture or
//! encoder.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::capture::{VideoCaptureConfig, VideoCapturePort};
use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_application::services::scene::SceneService;
use openrecord_capture::ImageFileLoader;
use openrecord_domain::scene::{Alignment, Bounds, BoundsFit, ScaleFilter, Transform, Vec2};
use openrecord_domain::source::SourceKind;
use openrecord_domain::studio::StudioCanvas;
use openrecord_gpu::d3d11::{read_texture, AdapterPreference, D3d11Device, PooledTexture};
use openrecord_media_core::{
    ColorSpace, FrameRate, MediaClock, PixelFormat, SystemMediaClock, VideoFrame,
};

use super::{device_canvas, SceneShape, SceneSource};

const CANVAS: CanvasFormat = CanvasFormat {
    width: 320,
    height: 180,
    pixel_format: PixelFormat::Nv12,
    color_space: ColorSpace::BT709_SDR,
};

/// Limited-range luma of black and of white.
const BLACK: u8 = 16;
const WHITE: u8 = 235;

/// An image file under the system's temporary directory, removed when
/// dropped.
struct Picture(PathBuf);

impl Picture {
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
        let path = std::env::temp_dir().join(format!(
            "openrecord-scale-filter-{}.bmp",
            std::process::id()
        ));
        std::fs::write(&path, data).unwrap();
        Self(path)
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The luma of the middle row of `frame`.
fn row(device: &D3d11Device, frame: &VideoFrame) -> Vec<u8> {
    let VideoFrame::Gpu { handle, .. } = frame else {
        panic!("composed on the device");
    };
    let texture = PooledTexture::from_handle(handle, device).expect("a texture of the device");
    let image = read_texture(&device.lock_context(), texture.texture()).expect("read back");
    image.row(CANVAS.height / 2).to_vec()
}

#[test]
fn a_filter_chosen_while_the_program_runs_is_drawn() {
    let picture = Picture::write();
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Pixels")).unwrap();
    scenes.set_active(scene).unwrap();
    let image = SourceKind::Image {
        file: Some(picture.0.to_string_lossy().into_owned()),
    };
    let (_, item) = scenes.add_source(scene, image, None).unwrap();
    let whole = Transform {
        bounds: Some(Bounds {
            size: Vec2::new(320.0, 180.0),
            fit: BoundsFit::Stretch,
            align: Alignment::TopLeft,
        }),
        ..Transform::IDENTITY
    };
    scenes.set_item_transform(scene, item, whole, None).unwrap();

    let device = D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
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
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let canvas = device_canvas(&device, &source, None, None, shape, &clock);
    let config = VideoCaptureConfig {
        frame_rate: FrameRate::FPS_30,
        frame_queue_capacity: 16,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).expect("it opens");
    opened.session.start().unwrap();
    // The image is decoded, and a change picked up, on threads of their
    // own: wait for the frame that shows it.
    let until = |what: &str, shown: &dyn Fn(&[u8]) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            if let Ok(captured) = opened.frames.recv_timeout(Duration::from_millis(100)) {
                let row = row(&device, &captured.frame);
                if shown(&row) {
                    break;
                }
            }
            assert!(Instant::now() < deadline, "never drawn: {what}");
        }
    };
    // Black and white meet between pixels 120 and 200, the centres of the
    // two source pixels. A quarter of the way up, bilinear gives a luma of
    // 72 and the bicubic curve, which starts slower, 62.
    let ramp = |row: &[u8], at: std::ops::RangeInclusive<u8>| {
        row.first() == Some(&BLACK) && row.last() == Some(&WHITE) && at.contains(&row[140])
    };
    until("the automatic filter", &|row| ramp(row, 70..=74));
    scenes
        .set_item_scale_filter(scene, &[item], ScaleFilter::Nearest)
        .unwrap();
    let hard = |row: &[u8]| row[..160] == [BLACK; 160] && row[160..] == [WHITE; 160];
    until("the nearest pixel", &hard);
    scenes
        .set_item_scale_filter(scene, &[item], ScaleFilter::Bicubic)
        .unwrap();
    until("the bicubic curve", &|row| ramp(row, 60..=64));
    scenes.undo().unwrap();
    until("the undone choice", &hard);

    // Half through, over black: white is halfway up, black stays.
    let pc = StudioCanvas::Pc;
    scenes
        .set_item_opacity_on(scene, pc, item, 0.5, None)
        .unwrap();
    until("the item half through", &|row| {
        row[0] == BLACK && row[319].abs_diff(WHITE.midpoint(BLACK)) <= 2
    });
    // Another instance of the source has an opacity of its own.
    let second = scenes.duplicate_item(scene, item).unwrap();
    scenes
        .set_item_opacity_on(scene, pc, second, 1.0, None)
        .unwrap();
    until("the second instance over it", &hard);
    opened.session.stop().unwrap();
}
