//! A plugin that filters the picture of a source (ADR-0451): the template
//! `video-filter`, packaged, signed, installed and run as a process by the
//! real host, in the real program canvas and preview. What composes is
//! fake: it says the first pixel of the layer it is given.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::capture::{VideoCaptureConfig, VideoCapturePort};
use openrecord_application::ports::compositor::{
    CanvasFormat, CompositorError, Scene, SceneComposer,
};
use openrecord_application::ports::plugin_filters::{
    FilterStanding, PluginFilters, RgbaPicture, SourceFilterOffers,
};
use openrecord_application::ports::plugin_host::PluginHostPort;
use openrecord_application::ports::plugin_sounds::PluginSoundState;
use openrecord_application::ports::program::{PreviewRenderer, ProgramPreview, StillImageLoader};
use openrecord_application::services::filtered_sources::FilteredSources;
use openrecord_application::services::plugin_catalog::PluginEvents;
use openrecord_application::services::program_canvas::{CanvasConfig, CanvasPorts, ProgramCanvas};
use openrecord_application::services::program_preview::{
    PreviewConfig, PreviewPorts, ProgramPreviewService,
};
use openrecord_application::services::scene::SceneService;
use openrecord_domain::plugin::PluginId;
use openrecord_domain::scene::{PluginFilter, SourceFilter};
use openrecord_domain::source::SourceKind;
use openrecord_media_core::{
    ColorSpace, FrameRate, PixelFormat, SystemMediaClock, Timestamp, VideoFrame,
};
use openrecord_plugins::host::{HostConfig, PackageHost};
use openrecord_plugins::manifest::Target;
use openrecord_plugins::pack::pack;
use openrecord_plugins::runtime::PluginRuntime;
use openrecord_plugins::signature::SigningKey;
use openrecord_plugins::trust::{Publisher, TrustStore};

/// How long a test waits for what must come.
const PATIENCE: Duration = Duration::from_secs(60);

/// The picture of the source, blue first, and the same in gray.
const ORANGE: [u8; 4] = [0, 100, 200, 255];
const GRAY: [u8; 4] = [113, 113, 113, 255];

/// Red first, as a plugin gives it back.
const ORANGE_RGB: [u8; 3] = [200, 100, 0];

const CANVAS: CanvasFormat = CanvasFormat {
    width: 64,
    height: 36,
    pixel_format: PixelFormat::Nv12,
    color_space: ColorSpace::BT709_SDR,
};

/// The first pixel of the one layer last drawn.
#[derive(Debug, Clone, Default)]
struct Drawn(Arc<Mutex<Option<[u8; 4]>>>);

impl Drawn {
    fn take(&self, scene: &Scene, sources: &[VideoFrame]) {
        let first = |source: usize| match &sources[source] {
            VideoFrame::Cpu { data, .. } => *data.first_chunk::<4>().unwrap(),
            VideoFrame::Gpu { .. } => panic!("a texture"),
        };
        *self.0.lock().unwrap() = scene.layers.first().map(|layer| first(layer.source));
    }

    fn wait_for(&self, what: &str, wanted: [u8; 4]) {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let drawn = *self.0.lock().unwrap();
            if drawn == Some(wanted) {
                return;
            }
            assert!(Instant::now() < deadline, "{what}: {drawn:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl SceneComposer for Drawn {
    fn canvas(&self) -> CanvasFormat {
        CANVAS
    }

    fn compose(
        &mut self,
        scene: &Scene,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        self.take(scene, sources);
        Ok(VideoFrame::Cpu {
            format: CANVAS.pixel_format,
            width: CANVAS.width,
            height: CANVAS.height,
            stride: CANVAS.width,
            data: Arc::from(vec![128; 64 * 36 * 3 / 2]),
            color_space: CANVAS.color_space,
            pts,
        })
    }
}

impl PreviewRenderer for Drawn {
    fn render(
        &self,
        scene: &Scene,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CompositorError> {
        self.take(scene, sources);
        Ok(vec![0; (width * height * 4) as usize])
    }
}

/// An orange picture of 320 x 180, whatever the path.
struct Orange;

impl StillImageLoader for Orange {
    fn load(&self, _: &Path) -> Result<VideoFrame, String> {
        Ok(VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: 320,
            height: 180,
            stride: 1280,
            data: Arc::from(ORANGE.repeat(320 * 180)),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(0),
        })
    }
}

fn publisher() -> SigningKey {
    SigningKey::from_seed(&[44; 32])
}

/// The template, installed and off in the runtime of a host confining it as
/// the app does.
struct Rig {
    root: PathBuf,
    runtime: Arc<PluginRuntime>,
    plugin: PluginId,
}

impl Rig {
    fn new(name: &str) -> Self {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("filter-on-a-source")
            .join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let description = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../templates/plugins/video-filter/plugin.json");
        let program = PathBuf::from(env!("CARGO_BIN_EXE_openrecord-plugin-example-video-filter"));
        let entry = [(Target::current().unwrap(), program)];
        let package = pack(&description, &entry, &root.join("package"), &publisher()).unwrap();
        let trust = TrustStore::new(
            None,
            vec![Publisher {
                name: "Open Record examples".into(),
                key: publisher().public_key(),
                id_prefix: Some("org.openrecord.example.".into()),
            }],
        );
        let config = HostConfig::new(root.join("data"), trust.unwrap());
        #[cfg(windows)]
        let config = config.with_launcher(Arc::new(openrecord_platform::SystemPluginLauncher));
        let host = PackageHost::open(config).unwrap();
        let review = host.review(&package).unwrap();
        let plugin = review.manifest.id.clone();
        let capabilities = review.manifest.capabilities.clone();
        host.install(review, &capabilities).unwrap();
        let runtime = PluginRuntime::new(Arc::new(host), Arc::new(PluginEvents::default()));
        Self {
            root,
            runtime: Arc::new(runtime),
            plugin,
        }
    }

    fn turn(&self, on: bool) {
        self.runtime.set_enabled(&self.plugin, on).unwrap();
    }

    fn state(&self) -> PluginSoundState {
        self.runtime.filters().remove(0).state
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.runtime.shut_down();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn a_filter_plugin_changes_the_picture_of_a_source_in_every_view_while_it_runs() {
    let rig = Rig::new("drawn");
    assert_eq!(rig.state(), PluginSoundState::Off);
    let filtered = FilteredSources::new(Arc::clone(&rig.runtime) as Arc<dyn PluginFilters>, None);
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let file = Some("orange.png".to_owned());
    let picture = SourceKind::Image { file };
    let (source, item) = scenes.add_source(scene, picture, None).unwrap();

    let (in_program, in_preview) = (Drawn::default(), Drawn::default());
    let composer = in_program.clone();
    let canvas = ProgramCanvas::new(
        Arc::clone(&scenes),
        CanvasPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::new(Orange),
            composer: Arc::new(move |_| Ok(Box::new(composer.clone()) as _)),
        },
        CanvasConfig {
            canvas: CANVAS,
            background: [0, 0, 0],
        },
        Arc::new(SystemMediaClock::new()),
    )
    .with_filtered_sources(filtered.clone());
    let config = VideoCaptureConfig {
        frame_rate: FrameRate { num: 60, den: 1 },
        ..VideoCaptureConfig::default()
    };
    let mut program = block_on(canvas.open(&canvas.descriptor(), config)).unwrap();
    program.session.start().unwrap();
    let frames = program.frames.clone();
    let reading = std::thread::spawn(move || frames.iter().for_each(drop));
    let preview = ProgramPreviewService::new(
        Arc::clone(&scenes),
        PreviewPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::new(Orange),
            renderer: Arc::new(in_preview.clone()),
        },
        PreviewConfig::DEFAULT,
    )
    .with_filtered_sources(filtered.clone());
    preview.start(320, 180);
    let both = |what: &str, wanted| {
        in_program.wait_for(&format!("the program, {what}"), wanted);
        in_preview.wait_for(&format!("the preview, {what}"), wanted);
    };
    both("without a filter", ORANGE);

    // Off, the filter leaves the picture as it is; on, it is gray. The
    // preview, at rest by then, sees it come.
    let gray = SourceFilter::Plugin(PluginFilter::new(rig.plugin.clone()));
    scenes.add_item_filter(scene, item, gray).unwrap();
    both("the plugin off", ORANGE);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(filtered.standing(source, &rig.plugin), None);
    rig.turn(true);
    both("the plugin on", GRAY);
    assert_eq!(rig.state(), PluginSoundState::Running);
    let standing = filtered.standing(source, &rig.plugin);
    assert_eq!(standing, Some(FilterStanding::Filtering));

    rig.turn(false);
    both("the plugin off again", ORANGE);
    rig.turn(true);
    both("the plugin on again", GRAY);
    scenes.remove_item_filter(scene, item, 0).unwrap();
    both("the filter taken out", ORANGE);

    preview.stop();
    program.session.stop().unwrap();
    drop(program);
    reading.join().unwrap();
}

/// How long the template takes, confined as the app confines it: `cargo
/// test -p openrecord-plugins --test filter_on_a_source -- --ignored
/// --nocapture`.
#[test]
#[ignore = "a measurement, not a check"]
fn how_long_a_picture_takes_to_be_filtered() {
    const ROUNDS: usize = 200;
    let rig = Rig::new("speed");
    rig.turn(true);
    let deadline = Instant::now() + PATIENCE;
    while rig.runtime.filtering(&rig.plugin).is_none() {
        assert!(Instant::now() < deadline, "it never ran");
        std::thread::sleep(Duration::from_millis(5));
    }
    for (width, height) in [(1280, 720), (1920, 1080)] {
        let [red, green, blue] = ORANGE_RGB;
        let pixels = (width * height) as usize;
        let mut times: Vec<Duration> = (0..ROUNDS)
            .map(|_| {
                let rgba = [red, green, blue, 255].repeat(pixels);
                let picture = RgbaPicture {
                    width,
                    height,
                    rgba,
                };
                let start = Instant::now();
                let answer = rig
                    .runtime
                    .filter(&rig.plugin, 0, picture, Duration::ZERO, PATIENCE);
                let took = start.elapsed();
                assert_eq!(answer.unwrap().rgba[..4], GRAY);
                took
            })
            .collect();
        times.sort();
        println!(
            "gray, {width} x {height}: median {:?}, 99th percentile {:?}",
            times[ROUNDS / 2],
            times[ROUNDS * 99 / 100]
        );
    }
}
