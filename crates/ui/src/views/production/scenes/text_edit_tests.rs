//! Editing a text source's text in the source list (ADR-0139): Edit text…
//! opens the one-line field on the item's row, holding the text with its
//! line breaks written `\n`; Enter saves it as one undo step, a text past
//! the limit keeps the field open with the reason, and Escape leaves the
//! text as it was. Production runs in GPUI's test window (ADR-0040) over
//! the sample scenes kept in memory, nothing on screen.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    px, size, Entity, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton, TestAppContext,
    VisualTestContext,
};
use openrecord_application::in_memory::InMemorySceneRepository;
use openrecord_application::services::scene::SceneService;
use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::scene::limits::MAX_TEXT_CHARS;

use super::menus::Command;
use super::source_settings::item_text;
use super::{demo, Pane, RenameTarget, ScenesRail};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::selection::ItemOn;
use crate::views::production::ProductionView;

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);
/// "Main camera", the active sample scene, and its "Lower third" text,
/// in the Brand group.
const MAIN_CAMERA: SceneId = SceneId::from_raw(20);
const LOWER_THIRD: SceneItemId = SceneItemId::from_raw(25);

struct Opened {
    cx: VisualTestContext,
    rail: Entity<ScenesRail>,
    service: Arc<SceneService>,
}

fn open() -> Opened {
    let repository = Arc::new(InMemorySceneRepository::with(demo::sample()));
    let service = Arc::new(SceneService::new(repository).expect("the sample scenes load"));
    let mut services = UiServices::in_memory();
    services.scenes.service = Arc::clone(&service);
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    cx.run_until_parked();
    frames(&mut cx, 30);
    let rail = view.read_with(&cx, |view, _| view.scenes.clone());
    Opened { cx, rail, service }
}

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
    }
}

fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = Keystroke::parse(key).expect("a key name");
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(KeyUpEvent { keystroke });
    frames(cx, 2);
}

fn edit_text(o: &mut Opened) {
    o.rail.update_in(&mut o.cx, |rail, window, cx| {
        rail.run_command(Command::EditText(ItemOn::pc(LOWER_THIRD)), window, cx);
    });
    frames(&mut o.cx, 2);
}

/// The text in the field, if it is open on the Lower third's text, and
/// whether it has the focus.
fn field(o: &mut Opened) -> Option<(String, bool)> {
    let focused = o.cx.update(|window, cx| window.focused(cx));
    o.rail.read_with(&o.cx, |rail, cx| {
        let rename = rail.rename.as_ref()?;
        assert_eq!(
            rename.target,
            RenameTarget::Text(MAIN_CAMERA, ItemOn::pc(LOWER_THIRD))
        );
        let input = rename.input.read(cx);
        let handle = gpui::Focusable::focus_handle(input, cx);
        Some((input.text().to_owned(), focused.as_ref() == Some(&handle)))
    })
}

fn error(o: &Opened) -> Option<String> {
    o.rail.read_with(&o.cx, |rail, _| {
        rail.rename
            .as_ref()
            .and_then(|rename| rename.error.as_ref().map(ToString::to_string))
    })
}

fn stored(o: &Opened) -> String {
    item_text(&o.service.snapshot(), MAIN_CAMERA, LOWER_THIRD).expect("a text source")
}

#[test]
fn the_text_is_edited_in_place_with_written_line_breaks() {
    let mut o = open();
    assert_eq!(stored(&o), "Live from the studio");

    edit_text(&mut o);
    assert_eq!(
        field(&mut o),
        Some(("Live from the studio".to_owned(), true)),
        "the field holds the text, all selected, and has the focus"
    );
    o.cx.simulate_input("On air\\nback at 9 \\\\ 10");
    frames(&mut o.cx, 1);
    press(&mut o.cx, "enter");
    assert_eq!(field(&mut o), None, "Enter closes the field");
    assert_eq!(stored(&o), "On air\nback at 9 \\ 10");

    // The field shows the line break as it was typed.
    edit_text(&mut o);
    assert_eq!(
        field(&mut o).map(|(text, _)| text),
        Some("On air\\nback at 9 \\\\ 10".to_owned())
    );
    press(&mut o.cx, "escape");
    assert_eq!(field(&mut o), None);

    // One undo step brings the old text back.
    o.service.undo().unwrap();
    assert_eq!(stored(&o), "Live from the studio");
}

#[test]
fn a_text_past_the_limit_keeps_the_field_open_and_escape_keeps_the_text() {
    let mut o = open();
    edit_text(&mut o);
    let long = "x".repeat(MAX_TEXT_CHARS + 1);
    o.cx.simulate_input(&long);
    frames(&mut o.cx, 1);
    press(&mut o.cx, "enter");
    let reason = error(&o).expect("the reason is shown");
    assert!(reason.contains("4096"), "{reason}");
    assert!(field(&mut o).is_some(), "the field stays open");
    press(&mut o.cx, "escape");
    assert_eq!(field(&mut o), None);
    assert_eq!(stored(&o), "Live from the studio");
}

/// A right click on another row opens its menu and keeps what was typed,
/// as a click elsewhere does; a text refused says why.
#[test]
fn a_right_click_elsewhere_saves_the_text_typed() {
    let mut o = open();
    let right_click = |o: &mut Opened| {
        let row = o.cx.debug_bounds("scene-row-40").expect("the row is drawn");
        o.cx.simulate_mouse_down(row.center(), MouseButton::Right, Modifiers::none());
        o.cx.simulate_mouse_up(row.center(), MouseButton::Right, Modifiers::none());
        frames(&mut o.cx, 2);
    };
    edit_text(&mut o);
    o.cx.simulate_input("On air");
    frames(&mut o.cx, 1);
    right_click(&mut o);
    assert_eq!(stored(&o), "On air");
    assert_eq!(field(&mut o), None);
    assert!(o.rail.read_with(&o.cx, |rail, _| rail.menu_open()));
    o.service.undo().unwrap();
    assert_eq!(stored(&o), "Live from the studio", "one undo step");

    press(&mut o.cx, "escape");
    o.service.set_active(MAIN_CAMERA).unwrap();
    frames(&mut o.cx, 2);
    edit_text(&mut o);
    o.cx.simulate_input(&"x".repeat(MAX_TEXT_CHARS + 1));
    frames(&mut o.cx, 1);
    right_click(&mut o);
    assert_eq!(stored(&o), "Live from the studio");
    let notice = o.rail.read_with(&o.cx, |rail, _| rail.notice.clone());
    assert!(notice.is_some_and(|(pane, _)| pane == Pane::Sources));
}
