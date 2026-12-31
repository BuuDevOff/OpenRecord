//! Every event here is made up: no test reads a keyboard, and none watches
//! this computer.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use gpui::{div, px, size, TestAppContext, VisualTestContext};
use openrecord_application::ports::input_watch::{
    InputEvent, InputKinds, InputSink, InputWatch, InputWatcher,
};
use openrecord_application::services::input_share::Listener;
use openrecord_application::stand_ins::InMemoryGlobalHotkeys;

use super::*;
use crate::components::TextInput;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::hotkeys::Standing;

type Sink = Arc<Mutex<Option<Arc<dyn InputSink>>>>;

struct Fake(Sink);

impl InputWatcher for Fake {
    fn unavailable(&self) -> Option<InputUnavailable> {
        None
    }

    fn watch(
        &self,
        _: InputKinds,
        sink: Arc<dyn InputSink>,
    ) -> Result<InputWatch, InputUnavailable> {
        sink.private(false);
        *self.0.lock().unwrap() = Some(sink);
        Ok(InputWatch::new(|| {}))
    }
}

struct Host {
    sign: Entity<InputSign>,
    field: Entity<TextInput>,
}

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = cx.global::<Appearance>().settings.palette();
        div()
            .size_full()
            .children(sign(&self.sign, &palette, window, cx))
            .child(self.field.clone())
    }
}

struct Rig {
    share: Arc<InputShare>,
    sink: Sink,
    now: Instant,
}

impl Rig {
    /// What a plugin shown in a scene is told now.
    fn round(&mut self) -> (bool, usize) {
        self.now += Duration::from_millis(20);
        let listener = Listener {
            name: "OR Input Overlay".into(),
            kinds: InputKinds {
                keyboard: true,
                ..InputKinds::default()
            },
            shown: true,
        };
        let round = self.share.round(&[listener], self.now);
        (round.open, round.events.len())
    }

    fn press(&self, down: bool) {
        let sink = self.sink.lock().unwrap().clone().unwrap();
        sink.event(InputEvent::Key { code: "KeyA", down });
    }
}

fn open(cx: &mut TestAppContext) -> (Rig, Entity<Host>, VisualTestContext) {
    let sink = Sink::default();
    let share = Arc::new(InputShare::new(Arc::new(Fake(Arc::clone(&sink)))));
    let inputs = Arc::clone(&share);
    cx.update(|cx| {
        cx.set_global(Appearance {
            settings: ThemeSettings::default(),
        });
        cx.set_global(UiServices {
            inputs,
            global_hotkeys: Arc::new(InMemoryGlobalHotkeys::default()),
            ..UiServices::in_memory()
        });
    });
    let window = cx.open_window(size(px(1200.0), px(300.0)), |_, cx| {
        let sign = cx.new(InputSign::new);
        cx.observe(&sign, |_, _, cx| cx.notify()).detach();
        let field = cx.new(|cx| TextInput::plain("", "Name", 64, cx));
        Host { sign, field }
    });
    let host = window.root(cx).unwrap();
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let rig = Rig {
        share,
        sink,
        now: Instant::now(),
    };
    (rig, host, cx)
}

/// Where the shortcut stands once asked for. The stand-in of the tests
/// follows the rules of Windows, where the Command key of the default keys
/// on macOS is the Windows key, which it refuses.
fn asked() -> Standing {
    if cfg!(target_os = "macos") {
        Standing::Refused
    } else {
        Standing::Active
    }
}

fn standing(cx: &mut VisualTestContext) -> Option<Standing> {
    let shortcuts = cx.update(|_, cx| BackgroundShortcuts::get(cx));
    let id = <crate::views::production::actions::HideInputs as gpui::Action>::name_for_type();
    shortcuts.read_with(cx, |shortcuts, _| shortcuts.standing(id).cloned())
}

#[gpui::test]
fn the_sign_is_there_while_a_plugin_is_told_and_a_press_hides_the_inputs(cx: &mut TestAppContext) {
    let (mut rig, _host, mut cx) = open(cx);
    assert!(cx.debug_bounds("inputs-sign").is_none());
    assert_eq!(standing(&mut cx), None);

    rig.round();
    cx.run_until_parked();
    let sign = cx.debug_bounds("inputs-sign").expect("the sign");
    assert_eq!(
        standing(&mut cx),
        Some(asked()),
        "its shortcut is asked for"
    );

    rig.press(true);
    cx.simulate_click(sign.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(rig.share.status().hidden);
    assert_eq!(rig.round(), (false, 0));
    // The way back stays, with its shortcut.
    let sign = cx.debug_bounds("inputs-sign").expect("the sign");
    assert_eq!(standing(&mut cx), Some(asked()));

    cx.simulate_click(sign.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    rig.round();
    assert_eq!(rig.round(), (true, 0));

    rig.share.round(&[], rig.now);
    cx.run_until_parked();
    assert!(cx.debug_bounds("inputs-sign").is_none());
    assert_eq!(standing(&mut cx), None);
}

#[gpui::test]
fn nothing_is_told_while_a_text_field_has_the_focus(cx: &mut TestAppContext) {
    let (mut rig, host, mut cx) = open(cx);
    rig.round();
    rig.press(true);
    assert_eq!(rig.round(), (true, 1));

    let field = host.read_with(&cx, |host, _| host.field.clone());
    let focus = field.read_with(&cx, gpui::Focusable::focus_handle);
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.run_until_parked();
    rig.press(false);
    rig.press(true);
    assert_eq!(rig.round(), (false, 0));

    cx.update(gpui::Window::blur);
    cx.run_until_parked();
    assert_eq!(rig.round(), (true, 0));
}

#[test]
fn the_sign_says_who_is_told_and_why_nobody_is() {
    let mut status = InputStatus {
        plugins: vec!["A".into(), "B".into()],
        ..InputStatus::default()
    };
    let (_, label, tip) = said(&status, "Ctrl+Shift+F9", Language::English);
    assert_eq!(label, Key::InputsShown);
    assert!(tip.starts_with("A, B sees") && tip.contains("Ctrl+Shift+F9"));
    for problem in [
        InputUnavailable::NotInThisBuild,
        InputUnavailable::Linux,
        InputUnavailable::MacOs,
        InputUnavailable::Failed,
    ] {
        status.problem = Some(problem);
        for language in Language::ALL {
            let (_, label, tip) = said(&status, "", language);
            assert_eq!(label, Key::InputsNotSeen);
            assert!(tip.ends_with(text(why(problem), language)));
        }
    }
    status.hidden = true;
    let (_, label, _) = said(&status, "", Language::French);
    assert_eq!(label, Key::InputsHidden);
}
