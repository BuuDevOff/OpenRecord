//! On/off switch: a sunken track with a 3:1 outline and a pearl knob that
//! catches a specular highlight. When on, the track fills with lit violet
//! glass and a subtle glow; the knob snaps across on a spring, or at once
//! with reduced motion.

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, AnimationExt, BoxShadow, Div, ElementId,
    SpringAnimation, Stateful,
};

use super::panel::{halo, lift, specular};
use super::slider::pearl;
use crate::theme::Palette;
use crate::tokens::{control, elevation, glow, motion, px};

/// Track width, in logical pixels.
const WIDTH: f32 = 44.0;
/// Track height: the smallest control height, a 24 px hit target.
const HEIGHT: f32 = control::SM;
/// Corner radius of a switch: half its height. Focus rings around a
/// switch use it.
pub const SWITCH_RADIUS: f32 = HEIGHT / 2.0;
/// Knob diameter. With the 1 px border and a 2 px gap, the knob sits 3 px
/// from every edge of the track.
const KNOB: f32 = 18.0;
/// Gap between the knob and the inside of the border.
const GAP: f32 = 2.0;

/// Where the knob's left edge sits, from the inside of the track's left
/// border, `at` of the way from off (0) to on (1).
fn knob_left(at: f32) -> f32 {
    GAP + at.clamp(0.0, 1.0) * (WIDTH - 2.0 * (1.0 + GAP) - KNOB)
}

/// A switch. The caller attaches `.on_click(...)` to flip it.
pub fn toggle(id: impl Into<ElementId>, on: bool, palette: &Palette) -> Stateful<Div> {
    let shared = palette.shared;
    // The spring keeps its state under the track's id.
    let knob = div()
        .absolute()
        .top(px(GAP))
        .size(px(KNOB))
        .rounded_full()
        .bg(if on {
            pearl(shared.knob_top, shared.knob_bottom)
        } else {
            pearl(palette.knob_off, palette.knob_off)
        })
        .shadow(vec![lift(elevation::KNOB)])
        .child(specular(KNOB + 2.0));
    #[cfg(test)]
    let knob = knob.debug_selector(|| "toggle-knob".to_owned());
    let knob = knob.with_spring(
        "knob",
        SpringAnimation::new(motion::SNAP).to(if on { 1.0_f32 } else { 0.0 }),
        move |knob, at: f32| knob.left(px(knob_left(at))),
    );
    let track = div()
        .id(id)
        .flex_none()
        .relative()
        .w(px(WIDTH))
        .h(px(HEIGHT))
        .rounded_full()
        .cursor_pointer()
        .border_1();
    if on {
        // Under the pointer the edge lights up; a brighter glow would need
        // a second shadow list on every render.
        let lit = shared.accent_hover;
        track
            .bg(linear_gradient(
                90.0,
                linear_color_stop(shared.accent_bottom, 0.0),
                linear_color_stop(shared.accent_top, 1.0),
            ))
            .border_color(shared.accent_edge)
            .shadow(vec![
                BoxShadow::new(px(0.0), px(1.0), shared.accent_rim).inset(),
                halo(&shared, glow::REST),
            ])
            .hover(move |style| style.border_color(lit))
            .child(knob)
    } else {
        let hover = palette.text_muted;
        track
            .bg(palette.well)
            .border_color(palette.control_border)
            .shadow(vec![BoxShadow::new(px(0.0), px(1.0), palette.well_shade)
                .blur_radius(px(2.0))
                .inset()])
            .hover(move |style| style.border_color(hover))
            .child(knob)
    }
}

#[cfg(test)]
mod tests {
    use gpui::FocusHandle;

    use super::super::headless::{self, bounds, press};
    use super::*;

    #[test]
    fn the_knob_ends_three_pixels_inside_the_track() {
        assert!((knob_left(0.0) - GAP).abs() < f32::EPSILON);
        // On: as far right as the gap and the border allow.
        let on = knob_left(1.0);
        assert!((1.0 + on + KNOB + GAP + 1.0 - WIDTH).abs() < f32::EPSILON);
        // Beyond the ends, the spring's overshoot is clamped.
        assert!((knob_left(1.3) - on).abs() < f32::EPSILON);
        assert!((HEIGHT - 2.0 * (1.0 + GAP) - KNOB).abs() < f32::EPSILON);
    }

    #[test]
    fn the_switch_is_drawn_at_its_token_size_with_the_knob_at_its_ends() {
        for on in [false, true] {
            let palette = headless::palette();
            let (mut cx, _) = headless::open((), move |(), _, _| {
                div()
                    .flex()
                    .child(
                        div()
                            .debug_selector(|| "track".to_owned())
                            .flex_none()
                            .child(toggle("switch", on, &palette)),
                    )
                    .into_any_element()
            });
            let track = bounds(&mut cx, "track");
            let knob = bounds(&mut cx, "toggle-knob");
            // The hit target: the height of a control, at least 24 x 24.
            assert!((f32::from(track.size.height) - control::SM).abs() < 0.01);
            assert!((f32::from(track.size.width) - WIDTH).abs() < 0.01);
            assert!(f32::from(track.size.height) >= control::MIN_TARGET);
            let left = f32::from(knob.origin.x - track.origin.x) - 1.0;
            let expected = knob_left(if on { 1.0 } else { 0.0 });
            assert!((left - expected).abs() < 0.01, "on {on}: knob at {left}");
            let top = f32::from(knob.origin.y - track.origin.y);
            assert!((top - (1.0 + GAP)).abs() < 0.01);
        }
    }

    #[test]
    fn with_reduced_motion_the_knob_lands_at_once() {
        let palette = headless::palette();
        let (mut cx, host) = headless::open(false, move |on, _, _| {
            div()
                .flex()
                .child(
                    div()
                        .debug_selector(|| "track".to_owned())
                        .flex_none()
                        .child(toggle("switch", *on, &palette)),
                )
                .into_any_element()
        });
        let flip = |cx: &mut gpui::VisualTestContext| {
            host.update(cx, |host, cx| {
                host.state = !host.state;
                cx.notify();
            });
        };
        assert_eq!(headless::frames(&mut cx, 30), 0, "nothing moves at rest");
        flip(&mut cx);
        assert!(headless::frames(&mut cx, 60) > 0, "the knob springs across");
        assert_eq!(headless::frames(&mut cx, 60), 0, "and stops asking");

        cx.update(|_, cx| cx.set_reduce_motion(true));
        headless::frames(&mut cx, 1);
        flip(&mut cx);
        assert_eq!(headless::frames(&mut cx, 60), 0, "reduced: no frame asked");
        let track = bounds(&mut cx, "track");
        let knob = bounds(&mut cx, "toggle-knob");
        let left = f32::from(knob.origin.x - track.origin.x) - 1.0;
        assert!((left - knob_left(0.0)).abs() < 0.01, "knob at {left}");
    }

    #[test]
    fn enter_and_space_flip_a_focused_switch() {
        let palette = headless::palette();
        let (mut cx, host) =
            headless::open((false, None::<FocusHandle>), move |(on, focus), _, cx| {
                let Some(focus) = focus.clone() else {
                    return div().into_any_element();
                };
                let entity = cx.entity();
                div()
                    .flex()
                    .child(
                        toggle("switch", *on, &palette)
                            .track_focus(&focus)
                            .on_click(move |_, _, cx| {
                                entity.update(cx, |host, cx| {
                                    host.state.0 = !host.state.0;
                                    cx.notify();
                                });
                            }),
                    )
                    .into_any_element()
            });
        let focus = host.update(&mut cx, |host, cx| {
            let focus = cx.focus_handle();
            host.state.1 = Some(focus.clone());
            cx.notify();
            focus
        });
        cx.update(|window, cx| window.focus(&focus, cx));
        cx.run_until_parked();
        press(&mut cx, "enter");
        assert!(
            host.read_with(&cx, |host, _| host.state.0),
            "Enter turns it on"
        );
        press(&mut cx, "space");
        assert!(
            !host.read_with(&cx, |host, _| host.state.0),
            "Space turns it off"
        );
    }
}
