//! Headless tests of the field's focus ring (ADR-0040).

use gpui::{Bounds, Entity, Modifiers, Pixels, VisualTestContext};

use super::super::focus_ring::RING_ROOM;
use super::super::headless::{self, bounds, centre, frames, press};
use super::*;
use crate::theme::ThemeSettings;

/// A field 300 px wide in a headless window; `secret` makes it a key
/// field with a Show button.
fn open(secret: bool) -> (VisualTestContext, Entity<TextInput>) {
    let (mut cx, host) = headless::open(None::<Entity<TextInput>>, |state, _, _| {
        let field = div().w(gpui::px(300.0));
        match state {
            Some(input) => field.child(input.clone()).into_any_element(),
            None => field.into_any_element(),
        }
    });
    cx.update(|_, cx| {
        cx.set_global(Appearance {
            settings: ThemeSettings::default(),
        });
    });
    let input = host.update(&mut cx, |host, cx| {
        let input = cx.new(|cx| {
            if secret {
                TextInput::secret("Stream key", "Stream key", 64, cx)
            } else {
                TextInput::plain("Name", "Name", 64, cx)
            }
        });
        host.state = Some(input.clone());
        cx.notify();
        input
    });
    cx.run_until_parked();
    frames(&mut cx, 1);
    (cx, input)
}

/// `inner` grown by `by` px on every side.
fn outset(inner: Bounds<Pixels>, by: f32) -> Bounds<Pixels> {
    let by = gpui::px(by);
    Bounds {
        origin: gpui::point(inner.origin.x - by, inner.origin.y - by),
        size: gpui::size(inner.size.width + by * 2.0, inner.size.height + by * 2.0),
    }
}

/// Whether `a` and `b` agree to within half a pixel on every edge.
fn same(a: Bounds<Pixels>, b: Bounds<Pixels>) -> bool {
    let close = |x: Pixels, y: Pixels| (f32::from(x) - f32::from(y)).abs() <= 0.5;
    close(a.left(), b.left())
        && close(a.top(), b.top())
        && close(a.right(), b.right())
        && close(a.bottom(), b.bottom())
}

/// Moves the focus to `focus` as the keyboard does: a key, then the focus
/// change it causes.
fn tab_to(cx: &mut VisualTestContext, focus: &FocusHandle) {
    press(cx, "tab");
    cx.update(|window, cx| window.focus(focus, cx));
    frames(cx, 1);
}

/// The root of a window that shows one field.
struct Moved(Entity<TextInput>);

impl Render for Moved {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div().size_full().child(self.0.clone())
    }
}

/// A panel's field moves with it to another window (ADR-0315): a secret
/// shown there is hidden again as the focus leaves it there.
#[test]
fn a_secret_is_hidden_as_the_focus_leaves_it_in_the_window_it_moved_to() {
    let (mut cx, input) = open(true);
    let shown = input.clone();
    let window = cx.open_window(gpui::size(gpui::px(300.0), gpui::px(200.0)), |_, _| {
        Moved(shown)
    });
    let mut moved = VisualTestContext::from_window(window.into(), &cx);
    let focus = input.read_with(&moved, |input, _| input.focus.clone());
    moved.update(|window, cx| {
        window.activate_window();
        window.focus(&focus, cx);
    });
    frames(&mut moved, 2);
    input.update(&mut moved, |input, cx| input.set_revealed(true, cx));
    frames(&mut moved, 2);
    assert!(input.read_with(&moved, |input, _| input.is_revealed()));
    moved.update(|window, cx| window.blur(cx));
    frames(&mut moved, 2);
    assert!(!input.read_with(&moved, |input, _| input.is_revealed()));
}

#[test]
fn keyboard_focus_draws_the_shared_ring_around_the_field() {
    let (mut cx, input) = open(false);
    let before = bounds(&mut cx, "text-input-field");
    assert!(cx.debug_bounds("text-input-ring").is_none(), "no ring yet");
    let focus = input.read_with(&cx, |input, _| input.focus.clone());
    tab_to(&mut cx, &focus);
    let ring = cx
        .debug_bounds("text-input-ring")
        .expect("the ring is drawn on keyboard focus");
    let field = bounds(&mut cx, "text-input-field");
    assert!(
        same(field, before),
        "the field moved: {before:?} to {field:?}"
    );
    // The band starts 1 px outside the border and is 2 px wide.
    assert!(
        same(ring, outset(field, RING_ROOM)),
        "ring {ring:?} around field {field:?}"
    );
    assert!(
        (f32::from(field.size.height) - FIELD_HEIGHT).abs() < 0.01,
        "the field keeps its height"
    );
    // Focus leaves: the ring goes.
    cx.update(Window::blur);
    frames(&mut cx, 1);
    assert!(cx.debug_bounds("text-input-ring").is_none(), "ring gone");
}

#[test]
fn a_click_into_the_field_draws_no_ring() {
    let (mut cx, input) = open(false);
    let at = centre(&mut cx, "text-input-field");
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    frames(&mut cx, 1);
    let focused = cx.update(|window, cx| input.read(cx).focus.is_focused(window));
    assert!(focused, "the click focuses the field");
    assert!(
        cx.debug_bounds("text-input-ring").is_none(),
        "mouse focus draws no ring"
    );
}

#[test]
fn keyboard_focus_on_show_rings_the_button_not_the_field() {
    let (mut cx, input) = open(true);
    let field_before = bounds(&mut cx, "text-input-field");
    let focus = input.read_with(&cx, |input, _| input.reveal_focus.clone());
    tab_to(&mut cx, &focus);
    let ring = cx
        .debug_bounds("text-input-reveal-ring")
        .expect("the Show button is ringed on keyboard focus");
    assert!(
        cx.debug_bounds("text-input-ring").is_none(),
        "one ring at a time"
    );
    let field = bounds(&mut cx, "text-input-field");
    assert!(same(field, field_before), "the field moved");
    // The ring stays inside the field, so nothing clips it.
    assert!(
        ring.top() >= field.top() && ring.bottom() <= field.bottom(),
        "ring {ring:?} inside field {field:?}"
    );
    assert!(
        (f32::from(ring.size.height) - (REVEAL_HEIGHT + 2.0 * RING_ROOM)).abs() < 0.51,
        "the ring is {RING_ROOM} px outside the {REVEAL_HEIGHT} px button: {ring:?}"
    );
    // The field's own focus draws the field's ring instead.
    let focus = input.read_with(&cx, |input, _| input.focus.clone());
    tab_to(&mut cx, &focus);
    assert!(cx.debug_bounds("text-input-reveal-ring").is_none());
    assert!(cx.debug_bounds("text-input-ring").is_some());
}

#[test]
fn set_text_replaces_the_text_without_telling_the_owner() {
    let (mut cx, input) = open(false);
    let told = std::rc::Rc::new(std::cell::Cell::new(0));
    let counted = std::rc::Rc::clone(&told);
    let _events = cx.update(|_, cx| {
        cx.subscribe(&input, move |_, _: &TextInputEvent, _| {
            counted.set(counted.get() + 1);
        })
    });
    input.update(&mut cx, |input, cx| input.set_text("1280", cx));
    frames(&mut cx, 1);
    assert_eq!(
        input.read_with(&cx, |input, _| input.text().to_owned()),
        "1280"
    );
    input.update(&mut cx, |input, cx| input.set_text("", cx));
    frames(&mut cx, 1);
    assert_eq!(input.read_with(&cx, |input, _| input.text().to_owned()), "");
    assert_eq!(told.get(), 0, "a value set by the owner is not a change");
}

#[test]
fn the_reveal_button_is_named_in_the_language_of_the_interface() {
    let (mut cx, _input) = open(true);
    cx.update(|_, cx| cx.set_global(crate::locale::Locale::from_system_tags(["fr-FR"])));
    cx.simulate_accessibility_activation();
    cx.update(|window, _| window.refresh());
    frames(&mut cx, 1);
    let tree = cx
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("a screen reader is attached");
    assert!(
        tree.contains("\"label\": \"Afficher stream key\""),
        "the Show button is not named in French: {tree}"
    );
}
