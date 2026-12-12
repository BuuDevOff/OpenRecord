//! Percentage slider. GPUI has no slider, so the track is made of one
//! hit area per step: pressing or dragging over a step selects it, and the
//! arrow, Home and End keys move the value when the slider has focus.

use gpui::{
    div, prelude::*, AnyElement, BoxShadow, ElementId, FocusHandle, KeyDownEvent, MouseButton,
    SharedString,
};

use super::OnChange;
use crate::theme::{Palette, Percent};
use crate::tokens::{font_size, px, radius};

const STEPS: u8 = 100 / Percent::STEP;

/// Value a key moves the slider to, or `None` for keys it ignores.
pub fn slider_step_for_key(value: Percent, key: &str) -> Option<Percent> {
    match key {
        "left" | "down" => Some(value.stepped(-1)),
        "right" | "up" => Some(value.stepped(1)),
        "pageup" => Some(value.stepped(4)),
        "pagedown" => Some(value.stepped(-4)),
        "home" => Some(Percent::new(0)),
        "end" => Some(Percent::new(100)),
        _ => None,
    }
}

/// A slider showing `value`; every change goes to `on_change`.
pub fn slider(
    id: impl Into<SharedString>,
    value: Percent,
    focus: &FocusHandle,
    palette: &Palette,
    on_change: &OnChange<Percent>,
) -> AnyElement {
    let id: SharedString = id.into();
    let selected = value.get() / Percent::STEP;

    let mut track = div().flex().items_center().w_full().h(px(22.0));
    for step in 0..=STEPS {
        let filled = step <= selected;
        let is_thumb = step == selected;
        let step_value = Percent::new(step * Percent::STEP);
        let on_press = on_change.clone();
        let on_drag = on_change.clone();
        let line = div().w_full().h(px(4.0)).bg(if filled {
            palette.shared.accent
        } else {
            palette.track
        });
        let mut cell = div()
            .id(ElementId::from((id.clone(), usize::from(step))))
            .relative()
            .flex()
            .items_center()
            .flex_1()
            .h_full()
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                on_press(step_value, window, cx);
            })
            .on_mouse_move(move |event, window, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    on_drag(step_value, window, cx);
                }
            })
            .child(line);
        if is_thumb {
            cell = cell.child(
                div()
                    .absolute()
                    .size(px(14.0))
                    .rounded_full()
                    .bg(palette.shared.on_accent)
                    .border_2()
                    .border_color(palette.shared.accent)
                    .shadow(vec![BoxShadow::new(px(0.0), px(0.0), palette.shared.glow)
                        .blur_radius(palette.shared.glow_radius)]),
            );
        }
        track = track.child(cell);
    }

    let on_key = on_change.clone();
    div()
        .id(ElementId::from((id, usize::MAX)))
        .track_focus(focus)
        .flex()
        .items_center()
        .gap(px(12.0))
        .w_full()
        .p(px(2.0))
        .rounded(px(radius::SM))
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            if let Some(next) = slider_step_for_key(value, event.keystroke.key.as_str()) {
                on_key(next, window, cx);
                cx.stop_propagation();
            }
        })
        .child(div().flex_1().child(track))
        .child(
            div()
                .w(px(44.0))
                .text_size(px(font_size::BODY))
                .text_color(palette.text)
                .child(format!("{} %", value.get())),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_move_the_value_by_steps_and_clamp() {
        let value = Percent::new(50);
        assert_eq!(slider_step_for_key(value, "right"), Some(Percent::new(55)));
        assert_eq!(slider_step_for_key(value, "left"), Some(Percent::new(45)));
        assert_eq!(slider_step_for_key(value, "pageup"), Some(Percent::new(70)));
        assert_eq!(slider_step_for_key(value, "home"), Some(Percent::new(0)));
        assert_eq!(slider_step_for_key(value, "end"), Some(Percent::new(100)));
        assert_eq!(
            slider_step_for_key(Percent::new(100), "up"),
            Some(Percent::new(100))
        );
        assert_eq!(slider_step_for_key(value, "a"), None);
    }

    #[test]
    fn the_track_covers_every_step() {
        assert_eq!(STEPS, 20);
    }
}
