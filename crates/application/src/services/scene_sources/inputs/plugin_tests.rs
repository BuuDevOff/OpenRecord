//! A plugin source shows what its plugin draws or says, and says in words
//! why it shows nothing (ADR-0306). Over a fake plugin; no process runs.

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use openrecord_domain::ids::SourceId;
use openrecord_domain::plugin::settings::{SettingValues, SourceSetting};
use openrecord_domain::plugin::PluginId;
use openrecord_domain::source::{CaptureTarget, SourceKind};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, Timestamp, VideoFrame};

use super::{InputPorts, Inputs};
use crate::ports::plugin_pictures::{
    PluginPicture, PluginPictures, PluginPlace, PluginSourceProblem, PluginView,
};
use crate::ports::program::StillImageLoader;
use crate::ports::text::{TextLayout, TextRasterizer};
use crate::services::scene::SceneService;

const CLOCK: &str = "org.example.clock";

struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _: &Path) -> Result<VideoFrame, String> {
        Err("No images here.".into())
    }
}

fn frame(width: u32) -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Rgba8,
        width,
        height: 1,
        stride: width * 4,
        data: vec![0xFF; width as usize * 4].into(),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

/// Draws a text one pixel wide per character; "bad" cannot be drawn.
struct FakeText;

impl TextRasterizer for FakeText {
    fn rasterize(&self, layout: &TextLayout) -> Result<VideoFrame, String> {
        assert!(layout.outline.is_some(), "readable over any picture");
        if layout.text == "bad" {
            return Err("No font.".into());
        }
        Ok(frame(u32::try_from(layout.text.len()).unwrap()))
    }
}

/// One plugin, [`CLOCK`], showing what the test says.
#[derive(Debug)]
struct FakePlugin {
    shown: Mutex<(u64, PluginPicture)>,
    asked: Mutex<Vec<Duration>>,
    places: Mutex<Vec<Option<PluginPlace>>>,
}

impl FakePlugin {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            shown: Mutex::new((0, PluginPicture::NotRunning)),
            asked: Mutex::default(),
            places: Mutex::default(),
        })
    }

    fn show(&self, picture: PluginPicture) {
        let mut shown = self.shown.lock().unwrap();
        *shown = (shown.0 + 1, picture);
    }

    fn asked(&self) -> MutexGuard<'_, Vec<Duration>> {
        self.asked.lock().unwrap()
    }
}

impl PluginPictures for FakePlugin {
    fn shown(&self, view: &PluginView) -> (u64, PluginPicture) {
        assert_eq!(view.plugin.as_str(), CLOCK);
        self.shown.lock().unwrap().clone()
    }

    fn want(&self, view: &PluginView, time: Duration) {
        assert_eq!(view.plugin.as_str(), CLOCK);
        self.asked().push(time);
        self.places.lock().unwrap().push(view.place);
    }

    fn settings(&self, _: &PluginId) -> Vec<SourceSetting> {
        Vec::new()
    }
}

fn inputs(plugin: Option<&Arc<FakePlugin>>) -> Inputs {
    Inputs::new(InputPorts {
        capture: None,
        capture_unavailable: "No capture here.".into(),
        images: Arc::new(NoImages),
        frame_rate: FrameRate::FPS_30,
    })
    .with_text(Some(Arc::new(FakeText)))
    .with_plugins(plugin.map(|fake| Arc::clone(fake) as Arc<dyn PluginPictures>))
}

/// One scene showing a plugin source of `plugin`.
fn plugin_scene(plugin: Option<&str>) -> (SceneService, SourceId) {
    let scenes = SceneService::in_memory();
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let plugin = plugin.map(|id| CaptureTarget {
        key: id.into(),
        label: "Clock".into(),
    });
    let (source, _) = scenes
        .add_source(
            scene,
            SourceKind::Plugin {
                plugin,
                settings: SettingValues::new(),
            },
            None,
        )
        .unwrap();
    (scenes, source)
}

fn problem(inputs: &Inputs, source: SourceId) -> Option<String> {
    inputs
        .problems()
        .find(|(id, _)| *id == source)
        .map(|(_, reason)| reason.to_owned())
}

/// The width of the picture drawn for `source`, if one is.
fn width(inputs: &Inputs, source: SourceId) -> Option<u32> {
    let (frames, infos) = inputs.frames();
    infos.get(&source).map(|info| frames[info.index].size().0)
}

fn wait_for(inputs: &mut Inputs, source: SourceId, wanted: Option<u32>) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while width(inputs, source) != wanted {
        assert!(Instant::now() < deadline, "no picture {wanted:?} wide");
        std::thread::sleep(Duration::from_millis(2));
        inputs.poll();
    }
}

#[test]
fn a_plugin_is_asked_at_each_frame_and_its_picture_is_shown() {
    let plugin = FakePlugin::new();
    let (scenes, source) = plugin_scene(Some(CLOCK));
    let mut inputs = inputs(Some(&plugin));
    inputs.reconcile(&scenes.snapshot(), &HashSet::from([source]));
    inputs.poll();
    let off = PluginSourceProblem::NotRunning.reason();
    assert_eq!(problem(&inputs, source).as_deref(), Some(off));

    plugin.show(PluginPicture::Nothing);
    inputs.poll();
    assert_eq!(problem(&inputs, source), None, "it has not drawn yet");
    assert_eq!(width(&inputs, source), None);

    plugin.show(PluginPicture::Frame(frame(3)));
    let before = inputs.generation();
    inputs.poll();
    assert_eq!(width(&inputs, source), Some(3));
    assert!(inputs.generation() > before);
    let still = inputs.generation();
    inputs.poll();
    assert_eq!(inputs.generation(), still, "nothing new is shown");
    assert_eq!(plugin.asked().len(), 4);
    assert!(plugin.asked().is_sorted());

    // Stopped or crashed: a stale picture is not shown.
    plugin.show(PluginPicture::NotRunning);
    inputs.poll();
    assert_eq!(width(&inputs, source), None);
    assert_eq!(problem(&inputs, source).as_deref(), Some(off));

    // A scene that stops showing it asks no more.
    inputs.reconcile(&scenes.snapshot(), &HashSet::new());
    inputs.poll();
    assert_eq!(plugin.asked().len(), 5);
}

#[test]
fn a_widgets_text_is_drawn_and_replaced_without_a_gap() {
    let plugin = FakePlugin::new();
    plugin.show(PluginPicture::Text("12".into()));
    let (scenes, source) = plugin_scene(Some(CLOCK));
    let mut inputs = inputs(Some(&plugin));
    inputs.reconcile(&scenes.snapshot(), &HashSet::from([source]));
    wait_for(&mut inputs, source, Some(2));

    plugin.show(PluginPicture::Text("a text".into()));
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        inputs.poll();
        match width(&inputs, source) {
            Some(6) => break,
            shown => assert_eq!(shown, Some(2), "the text before stays meanwhile"),
        }
        assert!(Instant::now() < deadline, "the new text was not drawn");
        std::thread::sleep(Duration::from_millis(2));
    }

    plugin.show(PluginPicture::Text("bad".into()));
    wait_for(&mut inputs, source, None);
    assert_eq!(problem(&inputs, source).as_deref(), Some("No font."));

    plugin.show(PluginPicture::Text("ok".into()));
    wait_for(&mut inputs, source, Some(2));
    assert_eq!(problem(&inputs, source), None);

    // Stopped while a text is drawn: that drawing is not shown.
    plugin.show(PluginPicture::Text("late".into()));
    inputs.poll();
    plugin.show(PluginPicture::NotRunning);
    let deadline = Instant::now() + Duration::from_millis(200);
    while Instant::now() < deadline {
        inputs.poll();
        assert_ne!(width(&inputs, source), Some(4));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(width(&inputs, source), None);
}

#[test]
fn without_a_plugin_or_without_plugins_the_source_says_so() {
    let plugin = FakePlugin::new();
    for named in [None, Some("not an identifier")] {
        let (scenes, source) = plugin_scene(named);
        let mut inputs = inputs(Some(&plugin));
        inputs.reconcile(&scenes.snapshot(), &HashSet::from([source]));
        inputs.poll();
        let reason = PluginSourceProblem::NotChosen.reason();
        assert_eq!(problem(&inputs, source).as_deref(), Some(reason));
    }
    let (scenes, source) = plugin_scene(Some(CLOCK));
    let mut without = inputs(None);
    without.reconcile(&scenes.snapshot(), &HashSet::from([source]));
    without.poll();
    let reason = PluginSourceProblem::NotInThisBuild.reason();
    assert_eq!(problem(&without, source).as_deref(), Some(reason));
    assert!(plugin.asked().is_empty());
}

#[test]
fn a_reason_is_read_back_as_its_problem() {
    for problem in PluginSourceProblem::ALL {
        assert_eq!(
            PluginSourceProblem::of_reason(problem.reason()),
            Some(problem)
        );
    }
    assert_eq!(PluginSourceProblem::of_reason("No font."), None);
}

#[test]
fn each_view_says_where_a_plugin_is_shown() {
    let fake = FakePlugin::new();
    let (scenes, source) = plugin_scene(Some(CLOCK));
    let place = |inputs: &mut Inputs| {
        inputs.reconcile(&scenes.snapshot(), &HashSet::from([source]));
        inputs.poll();
        let last = fake.places.lock().unwrap().last().copied();
        last.flatten().expect("a source has a place")
    };
    let (mut one, mut other) = (inputs(Some(&fake)), inputs(Some(&fake)));
    let (first, second) = (place(&mut one), place(&mut other));
    assert_eq!((first.source, first.copy), (source, 0));
    assert_ne!(first.view, second.view);
    assert_eq!(first.collection, second.collection);
    // The Program of a canvas in studio mode.
    one.follow_copy(1);
    assert_eq!(place(&mut one), PluginPlace { copy: 1, ..first });
}
