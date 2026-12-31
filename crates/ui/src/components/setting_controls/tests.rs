//! Headless tests of the settings of plugins (ADR-0040).

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{div, point, Modifiers, MouseButton, VisualTestContext};

use super::super::headless::{self, bounds, centre, frames, press};
use super::*;
use crate::theme::{Appearance, ThemeSettings};

type Heard = Rc<RefCell<Vec<SettingEvent>>>;

struct Rig {
    cx: VisualTestContext,
    controls: Entity<SettingControls>,
    heard: Heard,
}

fn row(key: &str, control: SettingControl) -> SettingRow {
    SettingRow {
        key: key.to_owned().into(),
        label: format!("The {key}").into(),
        control,
    }
}

fn amount(value: f64) -> SettingRow {
    let range = NumberRange {
        min: 0.0,
        max: 10.0,
        step: 0.5,
    };
    row(
        "amount",
        SettingControl::Number {
            range,
            default: 2.0,
            value,
        },
    )
}

/// The settings of `rows` in a window, 300 px wide.
fn open(rows: Vec<SettingRow>) -> Rig {
    let (mut cx, host) = headless::open(None::<Entity<SettingControls>>, |state, _, _| {
        let panel = div().w(gpui::px(300.0));
        panel.children(state.clone()).into_any_element()
    });
    cx.update(|_, cx| {
        cx.set_global(Appearance {
            settings: ThemeSettings::default(),
        });
    });
    let heard = Heard::default();
    let told = Rc::clone(&heard);
    let controls = host.update(&mut cx, |host, cx| {
        let controls = cx.new(|cx| {
            let mut controls = SettingControls::new();
            controls.set_rows(rows, cx);
            controls
        });
        cx.subscribe(&controls, move |_, _, event: &SettingEvent, _| {
            told.borrow_mut().push(event.clone());
        })
        .detach();
        host.state = Some(controls.clone());
        cx.notify();
        controls
    });
    cx.run_until_parked();
    frames(&mut cx, 1);
    Rig {
        cx,
        controls,
        heard,
    }
}

fn set(key: &str, value: &str, held: bool) -> SettingEvent {
    SettingEvent::Set {
        key: key.to_owned().into(),
        value: value.to_owned(),
        held,
    }
}

impl Rig {
    fn click(&mut self, selector: &'static str) {
        let at = centre(&mut self.cx, selector);
        self.cx.simulate_click(at, Modifiers::none());
        self.cx.run_until_parked();
    }

    fn heard(&mut self) -> Vec<SettingEvent> {
        self.cx.run_until_parked();
        self.heard.take()
    }

    fn give(&mut self, rows: Vec<SettingRow>) {
        self.controls
            .update(&mut self.cx, |controls, cx| controls.set_rows(rows, cx));
        self.cx.run_until_parked();
    }

    fn written(&mut self, key: &'static str) -> String {
        self.controls.read_with(&self.cx, |controls, cx| {
            controls.fields[key].input.read(cx).text().to_owned()
        })
    }
}

#[test]
fn a_drag_is_one_change_held_until_the_button_is_let_go() {
    let mut rig = open(vec![amount(2.0)]);
    let slider = bounds(&mut rig.cx, "setting-amount-Slider");
    let y = slider.center().y;
    let at = |part: f32| point(slider.origin.x + slider.size.width * part, y);
    let none = Modifiers::none();
    rig.cx.simulate_mouse_down(at(0.5), MouseButton::Left, none);
    for part in [0.55, 0.7, 1.5] {
        rig.cx
            .simulate_mouse_move(at(part), MouseButton::Left, none);
    }
    rig.cx.simulate_mouse_up(at(1.5), MouseButton::Left, none);
    let heard = rig.heard();
    assert_eq!(heard.first(), Some(&set("amount", "5", true)));
    let end = [set("amount", "10", true), SettingEvent::Released];
    assert_eq!(heard[heard.len() - 2..], end);
    assert_eq!(rig.written("amount"), "10");
}

#[test]
fn the_keys_of_a_slider_move_it_by_steps() {
    let mut rig = open(vec![amount(2.0)]);
    let focus = rig.controls.update(&mut rig.cx, |controls, cx| {
        controls.focus_order(cx).swap_remove(0)
    });
    rig.cx.update(|window, cx| window.focus(&focus, cx));
    rig.cx.run_until_parked();
    press(&mut rig.cx, "right");
    press(&mut rig.cx, "home");
    let heard = rig.heard();
    let wanted = [
        set("amount", "2.5", true),
        SettingEvent::Released,
        set("amount", "0", true),
        SettingEvent::Released,
    ];
    assert_eq!(heard, wanted);
}

#[test]
fn a_number_is_taken_once_it_is_typed_whole() {
    let mut rig = open(vec![amount(2.0)]);
    rig.click("setting-amount-field");
    rig.cx.simulate_keystrokes("secondary-a");
    rig.cx.simulate_input("7,3");
    assert_eq!(rig.heard(), [], "not while it is typed");
    press(&mut rig.cx, "enter");
    assert_eq!(rig.heard(), [set("amount", "7.5", false)]);
    assert_eq!(rig.written("amount"), "7.5", "as it was taken");
    rig.cx.simulate_keystrokes("secondary-a");
    rig.cx.simulate_input("lots");
    press(&mut rig.cx, "enter");
    assert_eq!(rig.heard(), []);
    assert_eq!(rig.written("amount"), "7.5", "what is no number goes");
}

#[test]
fn a_text_is_taken_as_it_is_typed_and_a_long_one_is_not() {
    let text = |value: &str| {
        row(
            "title",
            SettingControl::Text {
                value: value.into(),
                max_chars: 3,
            },
        )
    };
    let mut rig = open(vec![text("")]);
    rig.click("setting-title-field");
    rig.cx.simulate_input("h");
    rig.cx.simulate_input("é");
    let typed = [set("title", "h", true), set("title", "hé", true)];
    assert_eq!(rig.heard(), typed);
    rig.cx.simulate_input("llo");
    let last = [set("title", "hél", true)];
    assert_eq!(rig.heard(), last, "three characters at most");
    assert_eq!(rig.written("title"), "héllo", "shown as wrong, not cut");
    press(&mut rig.cx, "enter");
    assert_eq!(rig.heard(), [SettingEvent::Released]);
    assert_eq!(rig.written("title"), "hél");
    // What changes elsewhere, by an undo, is shown.
    rig.give(vec![text("old")]);
    assert_eq!(rig.written("title"), "old");
}

#[test]
fn a_color_opens_its_sliders() {
    let color = SettingControl::Color {
        value: [255, 0, 0, 255],
    };
    let mut rig = open(vec![row("tint", color)]);
    assert!(rig.cx.debug_bounds("setting-tint-Color(Hue)").is_none());
    rig.click("setting-tint-Swatch");
    assert_eq!(rig.heard(), [], "nothing changed");
    let order = |rig: &mut Rig| {
        let of = |controls: &mut SettingControls, cx: &mut Context<'_, SettingControls>| {
            controls.focus_order(cx)
        };
        rig.controls.update(&mut rig.cx, of)
    };
    let stops = order(&mut rig);
    assert_eq!(stops.len(), 6, "the button, the field and four sliders");
    rig.cx.update(|window, cx| window.focus(&stops[5], cx));
    rig.cx.run_until_parked();
    press(&mut rig.cx, "home");
    let seen = [set("tint", "#ff000000", true), SettingEvent::Released];
    assert_eq!(rig.heard(), seen);
    assert_eq!(rig.written("tint"), "#ff000000");
    rig.click("setting-tint-field");
    rig.cx.simulate_keystrokes("secondary-a");
    rig.cx.simulate_input("7C3AED");
    press(&mut rig.cx, "enter");
    assert_eq!(rig.heard(), [set("tint", "#7c3aedff", false)]);
}

#[test]
fn a_switch_a_choice_and_a_file_say_what_is_asked() {
    let options = ["a", "b"].map(|value| SettingChoice {
        value: value.into(),
        label: value.to_owned().into(),
    });
    let rows = vec![
        row("on", SettingControl::Toggle { on: false }),
        row(
            "kind",
            SettingControl::Choice {
                options: options.into(),
                value: "a".into(),
            },
        ),
        row(
            "font",
            SettingControl::File {
                name: Some("font.ttf".into()),
                problem: None,
            },
        ),
    ];
    let mut rig = open(rows);
    rig.click("setting-on-switch");
    rig.click("setting-font-ChooseFile");
    rig.click("setting-font-ClearFile");
    let font = SharedString::from("font");
    let wanted = [
        set("on", "true", false),
        SettingEvent::ChooseFile { key: font },
        set("font", "", false),
    ];
    assert_eq!(rig.heard(), wanted);
    let stops = |rig: &mut Rig| {
        rig.controls
            .update(&mut rig.cx, SettingControls::focus_order)
    };
    let order = stops(&mut rig);
    assert_eq!(order.len(), 3, "nothing left to remove");
    rig.cx.update(|window, cx| window.focus(&order[1], cx));
    rig.cx.run_until_parked();
    press(&mut rig.cx, "right");
    assert_eq!(rig.heard(), [set("kind", "b", false)]);
}

#[test]
fn what_the_view_refuses_is_put_back() {
    let mut rig = open(vec![amount(2.0)]);
    rig.click("setting-amount-Slider");
    assert_eq!(rig.heard().len(), 2);
    assert_eq!(rig.written("amount"), "5");
    rig.give(vec![amount(2.0)]);
    assert_eq!(rig.written("amount"), "2");
    rig.give(Vec::new());
    let empty = |controls: &SettingControls, _: &gpui::App| {
        controls.is_empty() && controls.fields.is_empty() && controls.focuses.is_empty()
    };
    assert!(rig.controls.read_with(&rig.cx, empty));
}
