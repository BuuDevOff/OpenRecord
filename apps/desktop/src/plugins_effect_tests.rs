//! An effect of a plugin from its package to the pixels (ADR-0467): signed,
//! installed and turned on by the app's own host, compiled, and drawn on WARP
//! by the real program canvas and the real preview, on two items of one
//! source with two settings.

use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::capture::{VideoCaptureConfig, VideoCapturePort};
use openrecord_application::ports::compositor::{CanvasFormat, SceneComposer};
use openrecord_application::ports::program::ProgramPreview;
use openrecord_application::services::program_canvas::{CanvasConfig, CanvasPorts, ProgramCanvas};
use openrecord_application::services::program_preview::{
    PreviewConfig, PreviewPorts, ProgramPreviewService,
};
use openrecord_application::services::scene::SceneService;
use openrecord_capture::ImageFileLoader;
use openrecord_compositor::{D3d11Compositor, ReadBackPreviewRenderer, SharedDeviceFilterer};
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::plugin::{Capability, PluginId};
use openrecord_domain::scene::{PluginFilter, SourceFilter, Transform, Vec2};
use openrecord_domain::source::SourceKind;
use openrecord_gpu::d3d11::{read_texture, AdapterPreference, D3d11Device, PooledTexture};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, SystemMediaClock, VideoFrame};
use openrecord_plugins::pack::{one_file, Draft};
use openrecord_plugins::signature::SigningKey;
use openrecord_plugins::trust::Publisher;

use super::*;

const PATIENCE: Duration = Duration::from_secs(60);

const CANVAS: CanvasFormat = CanvasFormat {
    width: 64,
    height: 36,
    pixel_format: PixelFormat::Nv12,
    color_space: ColorSpace::BT709_SDR,
};

const MANIFEST: &str = r#"{
    "format": "openrecord.plugin", "version": 6, "id": "org.example.light",
    "name": "Light", "plugin_version": "1.0.0", "publisher": "Example",
    "license": "MIT", "kind": "effect", "host_api": "0.1.4",
    "capabilities": ["gpu-filter"]
}"#;

const EFFECT: &str = r#"{
    "hides": HIDES,
    "passes": [{"shader": "light.wgsl"}],
    "settings": [{"key": "light", "label": {"en": "Light", "fr": "Lumière"},
        "control": {"type": "number", "min": 0, "max": 100, "step": 1, "default": 100}}]
}"#;

const SHADER: &str = "fn effect(uv: vec2f) -> vec4f {
    let c = picture(uv);
    return vec4f(c.rgb * param(0u).x / 100.0, c.a);
}";

fn key() -> SigningKey {
    SigningKey::from_seed(&[31; 32])
}

fn light() -> PluginId {
    PluginId::parse("org.example.light").unwrap()
}

/// The package of the effect in one file, signed.
fn package(root: &Path, hides: bool) -> std::path::PathBuf {
    let description = root.join("plugin.json");
    std::fs::write(&description, MANIFEST).unwrap();
    let effect = EFFECT.replace("HIDES", &hides.to_string());
    let files = [("effect.json", effect.as_str()), ("light.wgsl", SHADER)]
        .map(|(path, text)| (path.to_owned(), text.as_bytes().to_vec()));
    let draft = Draft::of_effect(&description, "effect.json", files.into()).unwrap();
    let folder = root.join("package");
    draft.write(&folder, &key()).unwrap();
    let file = root.join("light.orplugin");
    one_file(&folder, &file).unwrap();
    file
}

fn lit(value: &str, hides: bool) -> SourceFilter {
    SourceFilter::Plugin(PluginFilter {
        settings: [("light".to_owned(), value.to_owned())].into(),
        hides,
        ..PluginFilter::new(light())
    })
}

/// Ask `read` until it gives `wanted`, each number within 2.
fn reaches(what: &str, wanted: [u8; 2], mut read: impl FnMut() -> Option<[u8; 2]>) {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let seen = read();
        let near = |seen: [u8; 2]| seen.iter().zip(&wanted).all(|(a, b)| a.abs_diff(*b) <= 2);
        if seen.is_some_and(near) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{what}: {seen:?}, not {wanted:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The luma of the middle row, a quarter and three quarters across.
fn luma(frame: &VideoFrame, device: &Arc<D3d11Device>) -> [u8; 2] {
    let VideoFrame::Gpu { handle, .. } = frame else {
        panic!("composed on the card");
    };
    let texture = PooledTexture::from_handle(handle, device).unwrap();
    let image = read_texture(&device.lock_context(), texture.texture()).unwrap();
    let row = image.row(18);
    [row[16], row[48]]
}

/// Trust the key of the test in `config`.
fn trusted(config: &Path) {
    let publisher = Publisher {
        name: "Test key".into(),
        key: key().public_key(),
        id_prefix: Some("org.example.".into()),
    };
    let trust = TrustStore::new(None, vec![publisher]).unwrap();
    write_trust(config, trust.encode());
}

/// White on the left, lit by half; the same source on the right, lit by a
/// quarter. The scene and the item on the right.
fn two_items(scenes: &SceneService, hides: bool) -> (SceneId, SceneItemId) {
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let white = SourceKind::Color {
        rgba: 0xFFFF_FFFF,
        size: Size::new(960, 1080),
    };
    let (_, left) = scenes.add_source(scene, white, None).unwrap();
    scenes
        .add_item_filter(scene, left, lit("50", hides))
        .unwrap();
    let right = scenes.duplicate_item(scene, left).unwrap();
    scenes
        .set_item_filter(scene, right, 0, lit("25", hides), None)
        .unwrap();
    let placed = |x| Transform {
        position: Vec2::new(x, 0.0),
        ..Transform::default()
    };
    scenes
        .set_item_transforms(scene, &[(left, placed(0.0)), (right, placed(960.0))], None)
        .unwrap();
    (scene, right)
}

#[test]
fn an_effect_goes_from_its_package_to_the_pixels_of_every_view() {
    from_the_package_to_the_pixels(false);
}

#[test]
fn a_source_its_effect_hides_is_black_in_every_view_without_it() {
    from_the_package_to_the_pixels(true);
}

/// What shows of the white source while the effect is not there: nothing
/// when it `hides`.
fn from_the_package_to_the_pixels(hides: bool) {
    let _alone = alone();
    let bare = if hides { [0, 0] } else { [255, 255] };
    let name = format!("openrecord-effect-{hides}-{}", std::process::id());
    let root = std::env::temp_dir().join(name);
    let _ = std::fs::remove_dir_all(&root);
    let config = root.join("config");
    std::fs::create_dir_all(&config).unwrap();
    trusted(&config);
    let scenes = Arc::new(SceneService::in_memory());
    let (services, running) = with_plugins(UiServices::in_memory(), Some(&config), false);
    show_and_hear(&running, &services);
    let host = running.runtime().unwrap();

    let (scene, right) = two_items(&scenes, hides);
    let warp = AdapterPreference::Warp;
    let device = D3d11Device::shared(warp).expect("WARP ships with Windows");
    let composing = Arc::clone(&device);
    let canvas = ProgramCanvas::new(
        Arc::clone(&scenes),
        CanvasPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::new(ImageFileLoader::new()),
            composer: Arc::new(move |format| {
                let made = D3d11Compositor::new(Arc::clone(&composing), format);
                made.map(|made| Box::new(made) as Box<dyn SceneComposer>)
                    .map_err(|error| error.to_string())
            }),
        },
        CanvasConfig {
            canvas: CANVAS,
            background: [0; 3],
        },
        Arc::new(SystemMediaClock::new()),
    )
    .laid_out_as_on_the_stage()
    .with_filterer(Arc::new(SharedDeviceFilterer::new(warp)))
    .with_card_effects(services.card_effects.clone());
    let at = VideoCaptureConfig {
        frame_rate: FrameRate { num: 30, den: 1 },
        ..VideoCaptureConfig::default()
    };
    let mut program = block_on(canvas.open(&canvas.descriptor(), at)).unwrap();
    program.session.start().unwrap();
    let preview = ProgramPreviewService::new(
        Arc::clone(&scenes),
        PreviewPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::new(ImageFileLoader::new()),
            renderer: Arc::new(ReadBackPreviewRenderer::new(warp)),
        },
        PreviewConfig::DEFAULT,
    )
    .with_filters(Arc::new(SharedDeviceFilterer::new(warp)))
    .with_card_effects(services.card_effects.clone());
    preview.start(320, 180);
    let both = |what: &str, light: [u8; 2]| {
        // Luma goes from 16 to 235.
        #[allow(clippy::cast_possible_truncation)]
        let wanted = light.map(|light| (16 + u32::from(light) * 219 / 255) as u8);
        reaches(&format!("the program, {what}"), wanted, || {
            let frame = program.frames.recv_timeout(PATIENCE).ok()?;
            Some(luma(&frame.frame, &device))
        });
        reaches(&format!("the preview, {what}"), light, || {
            let shown = preview.latest()?;
            let (width, y) = (shown.width as usize, shown.height as usize / 2);
            let pixel = |x: usize| shown.bgra[(y * width + x) * 4];
            Some([pixel(width / 4), pixel(width * 3 / 4)])
        });
    };
    both("not installed", bare);
    let review = host.review(&package(&root, hides)).unwrap();
    host.install(review, &[Capability::GpuFilter]).unwrap();
    both("installed and off", bare);
    host.set_enabled(&light(), true).unwrap();
    both("on", [128, 64]);
    scenes
        .set_item_filter(scene, right, 0, lit("75", hides), None)
        .unwrap();
    both("one item changed", [128, 191]);
    host.set_enabled(&light(), false).unwrap();
    both("off on air", bare);
    host.set_enabled(&light(), true).unwrap();
    both("on again", [128, 191]);
    host.uninstall(&light(), true).unwrap();
    both("removed on air", bare);

    preview.stop();
    program.session.stop().unwrap();
    drop(running);
    let _ = std::fs::remove_dir_all(&root);
}
