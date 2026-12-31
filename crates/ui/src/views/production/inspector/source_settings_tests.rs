//! The settings of a plugin source in the inspector (ADR-0468), headless,
//! over a fake plugin: no process runs.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{Modifiers, MouseButton};
use openrecord_application::ports::plugin_pictures::{
    PictureProblem, PluginPicture, PluginPictures, PluginView,
};
use openrecord_application::services::scene::SceneService;
use openrecord_domain::ids::SourceId;
use openrecord_domain::plugin::settings::{LocalText, SettingKind, SettingValues, SourceSetting};
use openrecord_domain::plugin::PluginId;
use openrecord_domain::source::{CaptureTarget, SourceKind};

use super::tests::{open_showing, Rig};
use super::Stop;

const PLUGIN: &str = "org.example.wave";

#[derive(Debug, Default)]
struct Offers(Mutex<Vec<SourceSetting>>);

impl PluginPictures for Offers {
    fn shown(&self, _: &PluginView) -> (u64, PluginPicture) {
        (0, PluginPicture::NotRunning)
    }
    fn want(&self, _: &PluginView, _: Duration) {}
    fn settings(&self, plugin: &PluginId) -> Vec<SourceSetting> {
        assert_eq!(plugin.as_str(), PLUGIN);
        self.0.lock().unwrap().clone()
    }
    fn file_problem(&self, file: &Path, _: &[String]) -> Option<PictureProblem> {
        (!file.ends_with("font.ttf")).then_some(PictureProblem::NotFound)
    }
}

fn setting(key: &str, kind: SettingKind) -> SourceSetting {
    SourceSetting {
        key: key.into(),
        label: LocalText::new([("en".into(), key.into())].into()).unwrap(),
        kind,
        only_when: None,
    }
}

/// A size, a switch, and a font shown while it is on.
fn offered() -> Vec<SourceSetting> {
    let size = SettingKind::Number {
        min: 0.0,
        max: 10.0,
        step: 1.0,
        default: 2.0,
    };
    let extensions = vec!["ttf".into()];
    let mut font = setting("font", SettingKind::File { extensions });
    font.only_when = Some(("own".into(), "true".into()));
    let own = SettingKind::Toggle { default: false };
    vec![setting("size", size), setting("own", own), font]
}

/// The inspector on a source that shows [`PLUGIN`] with `settings`.
fn open(settings: SettingValues) -> (Rig, SourceId) {
    let kind = SourceKind::Plugin {
        plugin: Some(CaptureTarget {
            key: PLUGIN.into(),
            label: "Wave".into(),
        }),
        settings,
    };
    let plugins = Arc::new(Offers(Mutex::new(offered())));
    let service = Arc::new(SceneService::in_memory());
    let rig = open_showing(Arc::clone(&service), kind, Some(plugins));
    let snapshot = service.snapshot();
    let item = snapshot.item(rig.scene, rig.item).unwrap();
    let source = match item.content {
        openrecord_domain::scene::ItemContent::Source(source) => source,
        _ => panic!("no source"),
    };
    (rig, source)
}

fn values(rig: &Rig, source: SourceId) -> SettingValues {
    let snapshot = rig.service.snapshot();
    match &snapshot.source(source).unwrap().kind {
        SourceKind::Plugin { settings, .. } => settings.clone(),
        _ => panic!("no plugin"),
    }
}

fn click(rig: &mut Rig, selector: &'static str) {
    let at = rig.cx.debug_bounds(selector).expect(selector).center();
    rig.cx.simulate_click(at, Modifiers::none());
    rig.cx.run_until_parked();
    super::tests::frames(&mut rig.cx, 1);
}

#[test]
fn a_drag_of_a_setting_is_one_step_of_the_history() {
    let (mut rig, source) = open(SettingValues::new());
    let slider = rig.cx.debug_bounds("setting-size-Slider").unwrap();
    let at = |part: f32| {
        let x = slider.origin.x + slider.size.width * part;
        gpui::point(x, slider.center().y)
    };
    let none = Modifiers::none();
    rig.cx.simulate_mouse_down(at(0.3), MouseButton::Left, none);
    for part in [0.5, 0.6, 0.7, 1.0] {
        rig.cx
            .simulate_mouse_move(at(part), MouseButton::Left, none);
    }
    rig.cx.simulate_mouse_up(at(1.0), MouseButton::Left, none);
    rig.cx.run_until_parked();
    assert_eq!(values(&rig, source)["size"], "10");
    rig.service.undo().unwrap();
    assert!(values(&rig, source).is_empty(), "one step");
}

#[test]
fn a_setting_shows_while_its_condition_holds() {
    let (mut rig, source) = open(SettingValues::new());
    assert!(rig.cx.debug_bounds("setting-font-ChooseFile").is_none());
    click(&mut rig, "setting-own-switch");
    assert_eq!(values(&rig, source)["own"], "true");
    assert!(rig.cx.debug_bounds("setting-font-ChooseFile").is_some());
    assert!(rig.cx.debug_bounds("setting-font-ClearFile").is_none());
}

#[test]
fn tab_goes_through_the_settings() {
    let (mut rig, _) = open(SettingValues::new());
    let order = rig
        .inspector
        .read_with(&rig.cx, |inspector, _| inspector.order.clone());
    let settings = order.iter().filter(|one| matches!(one, Stop::Setting(_)));
    assert_eq!(settings.count(), 3, "a slider, its field and a switch");
    assert_eq!(order[0], Stop::Close);
    assert_eq!(order[1], Stop::Setting(0));
    rig.inspector
        .update(&mut rig.cx, |inspector, cx| inspector.close(cx));
    rig.cx.run_until_parked();
    let empty = rig
        .inspector
        .read_with(&rig.cx, |inspector, _| inspector.order.is_empty());
    assert!(empty);
}

#[test]
fn a_file_that_cannot_be_given_says_why() {
    let set = [("own", "true"), ("font", "C:/Me/gone.ttf")];
    let set = set.map(|(key, value)| (key.to_owned(), value.to_owned()));
    let (mut rig, source) = open(set.into());
    let rows = rig
        .inspector
        .read_with(&rig.cx, |inspector, _| inspector.settings_problems());
    assert_eq!(rows, ["font"]);
    click(&mut rig, "setting-font-ClearFile");
    assert_eq!(values(&rig, source)["font"], "");
}
