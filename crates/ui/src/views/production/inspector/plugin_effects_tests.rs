//! The effects of plugins in the inspector (ADR-0467), in a headless window:
//! offered with the filters, set by real controls on the one item, and said
//! to be off or broken when they are.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{
    div, prelude::*, px, size, Context, Entity, Modifiers, MouseButton, TestAppContext,
    VisualTestContext, Window,
};
use openrecord_application::ports::card_effects::{
    CardEffectPlugins, EffectSource, FileStamp, InstalledEffect,
};
use openrecord_application::ports::compositor::EffectCompiler;
use openrecord_application::services::card_effects::CardEffects;
use openrecord_application::services::scene::SceneService;
use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::plugin::effect::{
    EffectAction, EffectControl, EffectDescription, EffectHides, EffectPass, EffectPreset,
    EffectSetting,
};
use openrecord_domain::plugin::settings::{LocalText, SettingOption, SettingValues};
use openrecord_domain::plugin::PluginId;
use openrecord_domain::scene::{PluginFilter, SourceFilter};
use openrecord_domain::source::SourceKindTag;

use super::SourceInspector;
use crate::locale::{say, Key, Language, LanguageChoice};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::selection::ItemOn;

fn blur() -> PluginId {
    PluginId::parse("org.example.blur").unwrap()
}

fn text(english: &str, french: &str) -> LocalText {
    let texts = [("en", english), ("fr", french)].map(|(l, t)| (l.to_owned(), t.to_owned()));
    LocalText::new(texts.into()).unwrap()
}

/// A kind, a strength, and an angle for one of the kinds.
fn described(hides: bool) -> EffectDescription {
    let option = |value: &str| SettingOption {
        value: value.into(),
        label: text(value, value),
    };
    let number = |max: f32, default: f32| EffectControl::Number {
        min: 0.0,
        max,
        step: 1.0,
        default,
    };
    let setting = |key: &str, label, control| EffectSetting {
        key: key.into(),
        label,
        control,
        only_when: None,
    };
    let kind = EffectControl::Choice {
        options: vec![option("soft"), option("moving")],
        default: 0,
    };
    let mut angle = setting("angle", text("Angle", "Angle"), number(360.0, 0.0));
    angle.only_when = Some(("kind".into(), "moving".into()));
    EffectDescription {
        shaders: 1,
        passes: vec![EffectPass {
            shader: 0,
            shrink: 1,
            only_when: None,
        }],
        settings: vec![
            setting("kind", text("Kind", "Type"), kind),
            setting(
                "strength",
                text("Strength", "Intensité"),
                number(100.0, 20.0),
            ),
            angle,
        ],
        presets: vec![EffectPreset {
            label: text("Strong", "Fort"),
            values: [("strength".into(), "80".into())].into(),
        }],
        actions: vec![EffectAction {
            id: "hold".into(),
            label: text("Hold", "Figer"),
        }],
        hides: if hides {
            EffectHides::Always
        } else {
            EffectHides::Never
        },
        ..EffectDescription::default()
    }
}

/// The one installed effect, on with the shader it holds, or off.
#[derive(Debug)]
struct Plugins(Mutex<Option<&'static str>>, bool);

impl CardEffectPlugins for Plugins {
    fn card_effects(&self) -> Vec<InstalledEffect> {
        let on = self.0.lock().unwrap().map(|shader| EffectSource {
            description: described(self.1),
            shaders: vec![shader.into()],
        });
        vec![InstalledEffect {
            plugin: blur(),
            name: "Blur".into(),
            described: Some(described(self.1)),
            on,
        }]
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
        match shader {
            "bad" => Err("line 3: no such name".into()),
            _ => Ok(shader.as_bytes().into()),
        }
    }
}

struct Host(Entity<SourceInspector>);

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div().size_full().child(self.0.clone())
    }
}

struct Rig {
    cx: VisualTestContext,
    inspector: Entity<SourceInspector>,
    plugins: Arc<Plugins>,
    effects: CardEffects,
    service: Arc<SceneService>,
    scene: SceneId,
    item: SceneItemId,
}

impl Rig {
    /// The inspector on an item, with the effect added to it.
    fn open(shader: Option<&'static str>, compiler: bool) -> Self {
        Self::with(shader, compiler, false)
    }

    /// The same with an effect that `hides` its source.
    fn with(shader: Option<&'static str>, compiler: bool, hides: bool) -> Self {
        let mut app = TestAppContext::single();
        // The effects are compiled on a thread of their own.
        app.executor().allow_parking();
        let service = Arc::new(SceneService::in_memory());
        let scene = service.add_scene(Some("Main")).unwrap();
        let color = SourceKindTag::Color.default_kind();
        let (_, item) = service.add_source(scene, color, None).unwrap();
        let filter = SourceFilter::Plugin(PluginFilter::new(blur()));
        service.add_item_filter(scene, item, filter).unwrap();
        let plugins = Arc::new(Plugins(Mutex::new(shader), hides));
        let made = compiler.then(|| Arc::new(Compiler) as Arc<dyn EffectCompiler>);
        let effects = CardEffects::new(Arc::clone(&plugins) as _, made);
        let mut services = UiServices::in_memory();
        services.scenes.service = Arc::clone(&service);
        services.card_effects = effects.clone();
        effects.offer_actions(Arc::clone(&services.plugin_actions));
        app.set_global(services);
        app.set_global(Appearance {
            settings: ThemeSettings::default(),
        });
        let window = app.open_window(size(px(640.0), px(900.0)), |_, cx| {
            Host(cx.new(SourceInspector::new))
        });
        let host = window.root(&mut app).unwrap();
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        let inspector = host.read_with(&cx, |host, _| host.0.clone());
        cx.update(|window, cx| {
            inspector.update(cx, |inspector, cx| {
                inspector.open(scene, ItemOn::pc(item), window, cx);
            });
        });
        effects.refresh();
        Self {
            cx,
            inspector,
            plugins,
            effects,
            service,
            scene,
            item,
        }
    }

    fn draw(&mut self) {
        for _ in 0..2 {
            self.cx.run_until_parked();
            self.cx.update(Window::simulate_next_frame);
        }
        self.cx.run_until_parked();
    }

    /// What the card says of the effect.
    fn said(&self) -> Option<String> {
        self.inspector.read_with(&self.cx, |inspector, _| {
            let row = &inspector.shown.as_ref().unwrap().filters[0];
            row.plugin.as_ref().map(ToString::to_string)
        })
    }

    fn wait_for(&mut self, wanted: &str) {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            self.draw();
            if self.said().as_deref() == Some(wanted) {
                return;
            }
            assert!(Instant::now() < deadline, "{:?}", self.said());
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn click(&mut self, selector: &'static str) {
        self.draw();
        let at = self.cx.debug_bounds(selector);
        let at = at.unwrap_or_else(|| panic!("no {selector}")).center();
        self.cx.simulate_click(at, Modifiers::none());
        self.draw();
    }

    fn values(&self) -> SettingValues {
        let scenes = self.service.snapshot();
        let item = scenes.item(self.scene, self.item).unwrap();
        match &item.filters[0] {
            SourceFilter::Plugin(made) => made.settings.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn labels(&self) -> Vec<String> {
        self.inspector.read_with(&self.cx, |inspector, _| {
            let row = &inspector.shown.as_ref().unwrap().filters[0];
            let effect = row.effect.as_ref().unwrap();
            let rows = effect.settings.iter();
            rows.map(|row| row.label.to_string()).collect()
        })
    }

    fn change(
        &mut self,
        change: impl FnOnce(&mut SourceInspector, &mut Context<'_, SourceInspector>),
    ) {
        self.inspector.update(&mut self.cx, change);
        self.draw();
    }
}

fn values(of: &[(&str, &str)]) -> SettingValues {
    let owned = of.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned()));
    owned.collect()
}

#[test]
fn an_effect_has_real_controls_whose_values_are_those_of_the_item() {
    let mut rig = Rig::open(Some("good"), true);
    rig.wait_for(say(Key::EffectReady));
    assert_eq!(
        rig.labels(),
        ["Kind", "Strength"],
        "no angle for a soft one"
    );
    assert!(rig.cx.debug_bounds("inspector-effect-0").is_some());

    // A drag is one step back, whatever it went through.
    let set = |key: &'static str, value: &str, held| crate::components::SettingEvent::Set {
        key: key.into(),
        value: value.into(),
        held,
    };
    for value in ["30", "45", "61"] {
        let event = set("strength", value, true);
        rig.change(|inspector, cx| inspector.on_effect_setting(0, event, cx));
        assert_eq!(rig.values(), values(&[("strength", value)]), "live");
    }
    let released = crate::components::SettingEvent::Released;
    rig.change(|inspector, cx| inspector.on_effect_setting(0, released, cx));
    rig.service.undo().unwrap();
    rig.draw();
    assert_eq!(rig.values(), SettingValues::new());

    let event = set("kind", "moving", false);
    rig.change(|inspector, cx| inspector.on_effect_setting(0, event, cx));
    assert_eq!(rig.labels(), ["Kind", "Strength", "Angle"]);

    // The labels follow the language.
    rig.cx.update(|_, cx| {
        crate::locale::choose(LanguageChoice::Fixed(Language::French), cx);
    });
    rig.change(SourceInspector::sync);
    assert_eq!(rig.labels(), ["Type", "Intensité", "Angle"]);
    rig.cx.update(|_, cx| {
        crate::locale::choose(LanguageChoice::Fixed(Language::English), cx);
    });
}

#[test]
fn presets_reset_and_actions_are_pressed_on_the_card() {
    let mut rig = Rig::open(Some("good"), true);
    rig.wait_for(say(Key::EffectReady));
    rig.change(|inspector, cx| inspector.take_preset(0, 0, cx));
    assert_eq!(rig.values(), values(&[("strength", "80")]));
    let preset = |rig: &Rig| {
        rig.inspector.read_with(&rig.cx, |inspector, _| {
            let row = &inspector.shown.as_ref().unwrap().filters[0];
            row.effect.as_ref().unwrap().preset
        })
    };
    assert_eq!(preset(&rig), Some(0));
    rig.click("inspector-effect-reset-0");
    assert_eq!(rig.values(), SettingValues::new());
    assert_eq!(preset(&rig), None);
    assert!(rig.cx.debug_bounds("inspector-effect-reset-0").is_none());

    let before = rig.effects.generation();
    rig.click("inspector-effect-action-0-0");
    assert_eq!(rig.effects.generation(), before + 1, "the effect was asked");
}

#[test]
fn a_slider_dragged_with_the_mouse_changes_the_item() {
    let mut rig = Rig::open(Some("good"), true);
    rig.wait_for(say(Key::EffectReady));
    rig.draw();
    let track = rig.cx.debug_bounds("setting-strength-Slider");
    let Some(track) = track else {
        panic!("no slider");
    };
    let at = track.center();
    rig.cx
        .simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    rig.cx
        .simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    rig.draw();
    let set: f32 = rig.values()["strength"].parse().unwrap();
    assert!((set - 50.0).abs() <= 1.0, "{set}");
}

#[test]
fn the_card_says_why_an_effect_is_not_drawn_and_keeps_its_values() {
    let mut rig = Rig::open(Some("bad"), true);
    let failed = say(Key::EffectFailed).replace("{error}", "line 3: no such name");
    rig.wait_for(&failed);
    let kept = SourceFilter::Plugin(PluginFilter {
        settings: values(&[("strength", "7")]),
        ..PluginFilter::new(blur())
    });
    rig.service
        .set_item_filter(rig.scene, rig.item, 0, kept, None)
        .unwrap();
    *rig.plugins.0.lock().unwrap() = None;
    rig.effects.refresh();
    rig.wait_for(say(Key::InspectPluginOff));
    assert_eq!(rig.values(), values(&[("strength", "7")]));
    assert_eq!(rig.labels(), Vec::<String>::new());

    let mut none = Rig::open(Some("good"), false);
    none.wait_for(say(Key::EffectNotHere));
}

#[test]
fn the_card_says_that_the_source_is_hidden_why_and_offers_to_try_again() {
    let mut rig = Rig::with(Some("bad"), true, true);
    let hidden = say(Key::RefusedItemHidden);
    rig.wait_for(&format!("{hidden} line 3: no such name"));
    // Kept with the filter as soon as it is set, for when the plugin goes.
    let event = crate::components::SettingEvent::Set {
        key: "strength".into(),
        value: "7".into(),
        held: false,
    };
    rig.change(|inspector, cx| inspector.on_effect_setting(0, event, cx));
    let scenes = rig.service.snapshot();
    let filters = &scenes.item(rig.scene, rig.item).unwrap().filters;
    assert!(matches!(&filters[0], SourceFilter::Plugin(made) if made.hides));

    *rig.plugins.0.lock().unwrap() = Some("good");
    rig.effects.refresh();
    rig.wait_for(say(Key::EffectReady));
    assert!(rig.cx.debug_bounds("inspector-effect-again-0").is_none());
    *rig.plugins.0.lock().unwrap() = None;
    rig.effects.refresh();
    let off = format!("{hidden} {}", say(Key::EffectWhyOff));
    rig.wait_for(&off);
    *rig.plugins.0.lock().unwrap() = Some("good");
    rig.click("inspector-effect-again-0");
    rig.wait_for(say(Key::EffectReady));

    // Switched off by hand, nothing is hidden.
    *rig.plugins.0.lock().unwrap() = None;
    rig.effects.refresh();
    rig.wait_for(&off);
    rig.service
        .set_item_filter_enabled(rig.scene, rig.item, 0, false)
        .unwrap();
    rig.wait_for(say(Key::InspectPluginOff));
}
