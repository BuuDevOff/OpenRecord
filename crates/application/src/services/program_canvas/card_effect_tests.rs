//! The effects of plugins on the program canvas and on the preview
//! (ADR-0467): a still effect is composed once, one that moves at each
//! frame, each item has its own values, and one turned off or removed on air
//! leaves the source as it is.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use futures::executor::block_on;
use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::plugin::effect::{
    EffectControl, EffectDescription, EffectMoves, EffectPass, EffectSetting,
};
use openrecord_domain::plugin::settings::LocalText;
use openrecord_domain::plugin::PluginId;
use openrecord_domain::scene::{PluginFilter, SourceFilter};
use openrecord_domain::source::SourceKindTag;
use openrecord_media_core::SystemMediaClock;

use super::*;
use crate::ports::card_effects::{CardEffectPlugins, EffectSource, FileStamp, InstalledEffect};
use crate::ports::compositor::EffectCompiler;
use crate::ports::program::{PreviewRenderer, ProgramPreview};
use crate::services::program_preview::{PreviewConfig, PreviewPorts, ProgramPreviewService};

const CANVAS: CanvasFormat = crate::services::program_output::fakes::CANVAS;

/// What a view drew: how many pictures, and the first number of the effects
/// of the last one, a list for each layer.
#[derive(Debug, Default)]
struct Drawn {
    pictures: AtomicUsize,
    effects: Mutex<Vec<Vec<f32>>>,
    /// The layers of the last picture.
    layers: AtomicUsize,
    /// The size of the source of each layer it filtered last.
    sizes: Mutex<Vec<(u32, u32)>>,
}

impl Drawn {
    fn pictures(&self) -> usize {
        self.pictures.load(Ordering::SeqCst)
    }

    fn effects(&self) -> Vec<Vec<f32>> {
        self.effects.lock().unwrap().clone()
    }
}

/// Composes, filters and renders nothing, but notes it.
#[derive(Debug, Clone, Default)]
struct View(Arc<Drawn>);

impl SceneComposer for View {
    fn canvas(&self) -> CanvasFormat {
        CANVAS
    }

    fn compose(
        &mut self,
        scene: &Scene,
        _: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        self.0.layers.store(scene.layers.len(), Ordering::SeqCst);
        self.0.pictures.fetch_add(1, Ordering::SeqCst);
        let size = (CANVAS.width * CANVAS.height * 3 / 2) as usize;
        Ok(VideoFrame::Cpu {
            format: CANVAS.pixel_format,
            width: CANVAS.width,
            height: CANVAS.height,
            stride: CANVAS.width,
            data: Arc::from(vec![128_u8; size]),
            color_space: CANVAS.color_space,
            pts,
        })
    }
}

impl PreviewRenderer for View {
    fn render(
        &self,
        scene: &Scene,
        _: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CompositorError> {
        self.0.layers.store(scene.layers.len(), Ordering::SeqCst);
        self.0.pictures.fetch_add(1, Ordering::SeqCst);
        Ok(vec![0; (width * height * 4) as usize])
    }
}

impl SceneFilterer for View {
    fn filter_scene(
        &self,
        scene: &Scene,
        filters: &[Vec<LayerFilter>],
        sources: &[VideoFrame],
    ) -> Result<(Scene, Vec<VideoFrame>), CompositorError> {
        let first = |filter: &LayerFilter| match filter {
            LayerFilter::Effect(run) => Some(run.params[0][0]),
            _ => None,
        };
        let layers = filters.iter();
        let layers = layers.map(|chain| chain.iter().filter_map(first).collect());
        *self.0.effects.lock().unwrap() = layers.collect();
        let sizes = scene
            .layers
            .iter()
            .map(|layer| sources[layer.source].size());
        *self.0.sizes.lock().unwrap() = sizes.collect();
        Ok((scene.clone(), sources.to_vec()))
    }

    /// Nothing has a filter any more.
    fn rest(&self) {
        self.0.effects.lock().unwrap().clear();
    }
}

fn blur() -> PluginId {
    PluginId::parse("org.example.blur").unwrap()
}

fn strength(value: &str) -> SourceFilter {
    SourceFilter::Plugin(PluginFilter {
        settings: [("strength".to_owned(), value.to_owned())].into(),
        ..PluginFilter::new(blur())
    })
}

/// The effect installed: whether it moves, or `None` when it is off.
#[derive(Debug, Default)]
struct Plugins(Mutex<Vec<Option<EffectMoves>>>);

impl CardEffectPlugins for Plugins {
    fn card_effects(&self) -> Vec<InstalledEffect> {
        let installed = self.0.lock().unwrap();
        let effect = |moves: &EffectMoves| EffectSource {
            description: EffectDescription {
                shaders: 1,
                passes: vec![EffectPass {
                    shader: 0,
                    shrink: 1,
                    only_when: None,
                }],
                settings: vec![EffectSetting {
                    key: "strength".into(),
                    label: LocalText::new([("en".into(), "Strength".into())].into()).unwrap(),
                    control: EffectControl::Number {
                        min: 0.0,
                        max: 100.0,
                        step: 1.0,
                        default: 20.0,
                    },
                    only_when: None,
                }],
                moves: moves.clone(),
                ..EffectDescription::default()
            },
            shaders: vec!["x".into()],
        };
        let one = |on: &Option<EffectMoves>| InstalledEffect {
            plugin: blur(),
            name: "Blur".into(),
            described: on.as_ref().map(|moves| effect(moves).description),
            on: on.as_ref().map(effect),
        };
        installed.iter().map(one).collect()
    }

    fn stamp(&self, _: &str) -> Option<FileStamp> {
        None
    }

    fn shader(&self, _: &str) -> Option<Arc<str>> {
        None
    }
}

#[derive(Debug)]
struct Compiler;

impl EffectCompiler for Compiler {
    fn compile(&self, shader: &str) -> Result<Arc<[u8]>, String> {
        Ok(shader.as_bytes().into())
    }
}

struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _: &std::path::Path) -> Result<VideoFrame, String> {
        Err("No image here.".into())
    }
}

/// A scene of one color twice, blurred by 10 and by 90, on the program
/// canvas and on the preview.
struct Rig {
    scenes: Arc<SceneService>,
    scene: SceneId,
    items: [SceneItemId; 2],
    plugins: Arc<Plugins>,
    effects: CardEffects,
    program: Arc<Drawn>,
    preview: Arc<Drawn>,
    shown: ProgramPreviewService,
    opened: VideoCaptureOpenResult,
}

impl Rig {
    fn new(moves: EffectMoves) -> Self {
        let scenes = Arc::new(SceneService::in_memory());
        let scene = scenes.add_scene(Some("Main")).unwrap();
        scenes.set_active(scene).unwrap();
        let color = SourceKindTag::Color.default_kind();
        let (_, item) = scenes.add_source(scene, color, None).unwrap();
        scenes.add_item_filter(scene, item, strength("10")).unwrap();
        // A copy has its own values from there on.
        let copy = scenes.duplicate_item(scene, item).unwrap();
        scenes
            .set_item_filter(scene, copy, 0, strength("90"), None)
            .unwrap();
        let plugins = Arc::new(Plugins(Mutex::new(vec![Some(moves)])));
        let effects = CardEffects::new(plugins.clone(), Some(Arc::new(Compiler)));
        let (program, preview) = (View::default(), View::default());
        let composer = program.clone();
        let mut canvas = ProgramCanvas::new(
            Arc::clone(&scenes),
            CanvasPorts {
                capture: None,
                capture_unavailable: "No capture here.".into(),
                images: Arc::new(NoImages),
                composer: Arc::new(move |_| Ok(Box::new(composer.clone()) as _)),
            },
            CanvasConfig {
                canvas: CANVAS,
                background: [0, 0, 0],
            },
            Arc::new(SystemMediaClock::new()),
        )
        .with_filterer(Arc::new(program.clone()))
        .with_card_effects(effects.clone());
        canvas.kept_for = Duration::MAX;
        canvas.filterer_kept_for = Duration::ZERO;
        let config = VideoCaptureConfig {
            frame_rate: FrameRate { num: 200, den: 1 },
            frame_queue_capacity: 65_536,
            ..VideoCaptureConfig::default()
        };
        let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).unwrap();
        opened.session.start().unwrap();
        let shown = ProgramPreviewService::new(
            Arc::clone(&scenes),
            PreviewPorts {
                capture: None,
                capture_unavailable: "No capture here.".into(),
                images: Arc::new(NoImages),
                renderer: Arc::new(preview.clone()),
            },
            PreviewConfig::DEFAULT,
        )
        .with_filters(Arc::new(preview.clone()))
        .with_card_effects(effects.clone());
        shown.start(320, 180);
        Self {
            scenes,
            scene,
            items: [item, copy],
            plugins,
            effects,
            program: program.0,
            preview: preview.0,
            shown,
            opened,
        }
    }

    /// Wait until both views draw these effects.
    fn both_draw(&self, wanted: &[Vec<f32>]) {
        wait_for(&format!("{wanted:?} on the program"), || {
            self.program.effects() == wanted
        });
        wait_for(&format!("{wanted:?} on the preview"), || {
            self.preview.effects() == wanted
        });
    }

    /// Pictures of each view while the program sends 60 more.
    fn meanwhile(&self) -> [usize; 2] {
        let views = [&self.program, &self.preview];
        let before = views.map(|view| view.pictures());
        let sent = self.opened.frames.len();
        wait_for("more frames", || self.opened.frames.len() >= sent + 60);
        let after = views.map(|view| view.pictures());
        [after[0] - before[0], after[1] - before[1]]
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.shown.stop();
        let _ = self.opened.session.stop();
    }
}

fn wait_for(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_still_effect_on_a_still_scene_is_drawn_once() {
    let rig = Rig::new(EffectMoves::Never);
    // Not ready yet: the sources as they are.
    wait_for("a plain picture", || rig.program.pictures() > 0);
    assert_eq!(rig.program.effects(), Vec::<Vec<f32>>::new());
    rig.effects.refresh();
    rig.both_draw(&[vec![10.0], vec![90.0]]);
    wait_for("both views to rest", || rig.meanwhile() == [0, 0]);

    // One item changes, the other does not.
    let values = strength("55");
    rig.scenes
        .set_item_filter(rig.scene, rig.items[0], 0, values, None)
        .unwrap();
    rig.both_draw(&[vec![55.0], vec![90.0]]);
    wait_for("both views to rest again", || rig.meanwhile() == [0, 0]);
}

#[test]
fn an_effect_that_moves_is_drawn_at_each_frame() {
    let rig = Rig::new(EffectMoves::Always);
    rig.effects.refresh();
    rig.both_draw(&[vec![10.0], vec![90.0]]);
    let [program, preview] = rig.meanwhile();
    assert!(program >= 50, "{program} pictures for 60 frames");
    assert!(preview >= 2, "{preview} pictures of the preview");
}

#[test]
fn whether_it_moves_is_asked_for_the_values_of_each_item() {
    let rig = Rig::new(EffectMoves::Setting("strength".into()));
    rig.effects.refresh();
    rig.both_draw(&[vec![10.0], vec![90.0]]);
    assert!(rig.meanwhile()[0] >= 50);
    for item in rig.items {
        rig.scenes
            .set_item_filter(rig.scene, item, 0, strength("0"), None)
            .unwrap();
    }
    rig.both_draw(&[vec![0.0], vec![0.0]]);
    wait_for("both views to rest", || rig.meanwhile() == [0, 0]);
}

#[test]
fn an_effect_turned_off_or_removed_on_air_leaves_the_source_as_it_is() {
    let rig = Rig::new(EffectMoves::Never);
    rig.effects.refresh();
    rig.both_draw(&[vec![10.0], vec![90.0]]);
    let install = |state: Vec<Option<EffectMoves>>| {
        *rig.plugins.0.lock().unwrap() = state;
        rig.effects.refresh();
    };
    install(vec![None]);
    rig.both_draw(&[]);
    install(vec![Some(EffectMoves::Never)]);
    rig.both_draw(&[vec![10.0], vec![90.0]]);
    install(Vec::new());
    rig.both_draw(&[]);
}

#[test]
fn an_effect_on_a_color_works_at_the_size_of_its_source() {
    let rig = Rig::new(EffectMoves::Never);
    let kind = SourceKindTag::Color.default_kind();
    let size = kind.intrinsic_size().unwrap();
    rig.effects.refresh();
    rig.both_draw(&[vec![10.0], vec![90.0]]);
    for view in [&rig.program, &rig.preview] {
        let sizes = view.sizes.lock().unwrap().clone();
        assert_eq!(sizes, [(size.width, size.height); 2]);
    }
    wait_for("both views to rest", || rig.meanwhile() == [0, 0]);
}

#[test]
fn a_hidden_item_is_in_no_view_while_its_effect_cannot_run_and_shows_switched_off() {
    let rig = Rig::new(EffectMoves::Never);
    rig.effects.refresh();
    rig.both_draw(&[vec![10.0], vec![90.0]]);
    let SourceFilter::Plugin(own) = strength("10") else {
        panic!("a filter of a plugin");
    };
    let hides = SourceFilter::Plugin(PluginFilter { hides: true, ..own });
    rig.scenes
        .set_item_filter(rig.scene, rig.items[0], 0, hides, None)
        .unwrap();
    let layers = |count: usize| {
        for (name, view) in [("program", &rig.program), ("preview", &rig.preview)] {
            wait_for(&format!("{count} layers on the {name}"), || {
                view.layers.load(Ordering::SeqCst) == count
            });
        }
    };
    layers(2);
    // Its plugin is gone while on air: only the other item shows.
    rig.plugins.0.lock().unwrap().clear();
    rig.effects.refresh();
    layers(1);
    // Switched off by hand, it is not asked for any more.
    rig.scenes
        .set_item_filter_enabled(rig.scene, rig.items[0], 0, false)
        .unwrap();
    layers(2);
}
