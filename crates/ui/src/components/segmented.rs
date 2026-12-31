//! Segmented control: a sunken well of mutually exclusive options and one
//! lit violet glass thumb that slides to the selected option.
//!
//! The control is one Tab stop, a radio group: Left and Up pick the
//! option before, Right and Down the one after, Home and End the first
//! and the last. The thumb follows on a critically damped spring, or
//! jumps with reduced motion. It is painted from the bounds the options
//! were laid out at, so each option keeps the width of its label.
//!
//! A screen reader meets a radio group holding the focus, named by the
//! caller (`.aria_label(...)` on the returned well). Each option is a
//! radio button named by its label, with its place among the options,
//! and the selected one is reported as the focused one while the group
//! has the focus, so each key reads the new choice out.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    canvas, div, fill, linear_color_stop, linear_gradient, prelude::*, AnimationExt, Bounds,
    BoxShadow, Div, ElementId, FocusHandle, FontWeight, KeyDownEvent, Pixels, Role, SharedString,
    SpringAnimation, Stateful, Toggled,
};

use super::focus_ring::focus_ring;
use super::panel::{halo, lift};
use super::OnChange;
use crate::theme::Palette;
use crate::tokens::{
    control, elevation, font_size, glow, line_height, motion, px, radius, spacing,
};

/// Padding of the well around the options.
const INSET: f32 = 2.0;
/// Height of an option: the medium control height.
const OPTION_HEIGHT: f32 = control::MD;
/// Corner radius of an option and of the thumb: concentric with the
/// well, whose radius they take less its border and inset.
const OPTION_RADIUS: f32 = radius::MD - 1.0 - INSET;

// The well, an option plus the inset and the 1 px border on each side,
// is a large control.
const _: () = {
    let well = OPTION_HEIGHT + 2.0 * (INSET + 1.0);
    assert!(well == control::LG);
    assert!(OPTION_HEIGHT >= control::MIN_TARGET);
};

/// The option a key moves the selection to, from `selected` of `count`
/// options, or `None` for keys the control leaves to others.
pub fn segment_for_key(selected: usize, count: usize, key: &str) -> Option<usize> {
    let last = count.checked_sub(1)?;
    match key {
        "left" | "up" => Some(selected.saturating_sub(1).min(last)),
        "right" | "down" => Some(selected.saturating_add(1).min(last)),
        "home" => Some(0),
        "end" => Some(last),
        _ => None,
    }
}

/// `index` as a spring target.
fn position(index: usize) -> f32 {
    f32::from(u16::try_from(index).unwrap_or(u16::MAX))
}

/// Where the thumb is drawn at `at`, an option index that is fractional
/// while the thumb slides, over options laid out at `options`: between
/// the two options around `at`, as far from one to the other as `at` is.
/// A well allowed to wrap lays its options out on several rows, so the
/// thumb moves down as well as across.
fn thumb_bounds(at: f32, options: &[Bounds<Pixels>]) -> Option<Bounds<Pixels>> {
    let first = *options.first()?;
    let (mut from, mut to, mut t) = (first, first, 0.0);
    let mut start = 0.0_f32;
    for pair in options.windows(2) {
        (from, to) = (pair[0], pair[1]);
        t = (at - start).clamp(0.0, 1.0);
        if at <= start + 1.0 {
            break;
        }
        start += 1.0;
    }
    let mut bounds = from;
    bounds.origin.x = from.origin.x + (to.origin.x - from.origin.x) * t;
    bounds.origin.y = from.origin.y + (to.origin.y - from.origin.y) * t;
    bounds.size.width = from.size.width + (to.size.width - from.size.width) * t;
    Some(bounds)
}

/// A segmented control over `options`, with `selected` highlighted, or none
/// of them when it is past the last.
/// Picking another option, with the pointer or the keys, calls
/// `on_select` with its index once. `focus` makes the control a Tab stop;
/// `ringed` draws the focus ring, when the keyboard moved the focus there.
pub fn segmented(
    id: impl Into<SharedString>,
    options: &[SharedString],
    selected: usize,
    focus: &FocusHandle,
    ringed: bool,
    palette: &Palette,
    on_select: &OnChange<usize>,
) -> Stateful<Div> {
    let id: SharedString = id.into();
    let count = options.len();
    // Bounds of the well's children this frame: the thumb layer, then
    // the options. The thumb is painted after they are known.
    let laid_out: Rc<RefCell<Vec<Bounds<Pixels>>>> = Rc::default();
    let measured = Rc::clone(&laid_out);
    let on_key = on_select.clone();
    let mut well = div()
        .on_children_prepainted(move |children, _, _| *measured.borrow_mut() = children)
        .id(ElementId::from((id.clone(), usize::MAX)))
        .track_focus(focus)
        .role(Role::RadioGroup)
        .relative()
        .self_start()
        // Without room for one row, the options go on on the next.
        .max_w_full()
        .flex()
        .flex_wrap()
        .gap(px(2.0))
        .p(px(INSET))
        .rounded(px(radius::MD))
        .bg(palette.well)
        .border_1()
        .border_color(palette.control_border)
        .shadow(vec![BoxShadow::new(px(0.0), px(1.0), palette.well_shade)
            .blur_radius(px(2.0))
            .inset()])
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            let keystroke = &event.keystroke;
            if keystroke.modifiers.modified() {
                return;
            }
            if let Some(next) = segment_for_key(selected, count, keystroke.key.as_str()) {
                cx.stop_propagation();
                if next != selected {
                    on_key(next, window, cx);
                }
            }
        })
        .child(thumb(selected, count, laid_out, palette));
    #[cfg(test)]
    {
        well = well.debug_selector(|| "segmented-well".to_owned());
    }
    for (index, label) in options.iter().enumerate() {
        let option = option(&id, index, label, index == selected, palette, on_select)
            .aria_position_in_set(index + 1)
            .aria_size_of_set(count);
        // GPUI honours the claim only while the well has the focus.
        well = well.child(if index == selected {
            option.aria_active_descendant()
        } else {
            option
        });
    }
    if ringed {
        well.child(focus_ring(radius::MD, 1.0, palette))
    } else {
        well
    }
}

/// One option: a radio button whose label is its name.
fn option(
    id: &SharedString,
    index: usize,
    label: &SharedString,
    chosen: bool,
    palette: &Palette,
    on_select: &OnChange<usize>,
) -> Stateful<Div> {
    let on_select = on_select.clone();
    let option = div()
        .id(ElementId::from((id.clone(), index)))
        .role(Role::RadioButton)
        .aria_label(label.clone())
        .aria_toggled(if chosen { Toggled::True } else { Toggled::False })
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(OPTION_HEIGHT))
        .px(px(spacing::M + 2.0))
        .rounded(px(OPTION_RADIUS))
        .text_size(px(font_size::BODY))
        .line_height(px(line_height::BODY))
        // One weight for every state, so selecting never shifts widths.
        .font_weight(FontWeight::MEDIUM)
        .child(label.clone());
    if chosen {
        let option = option.text_color(palette.shared.on_accent);
        #[cfg(test)]
        let option = option.debug_selector(|| "segment-selected".to_owned());
        option
    } else {
        let (text, hover) = (palette.text, palette.raised);
        option
            .cursor_pointer()
            .text_color(palette.text_muted)
            .hover(move |style| style.text_color(text).bg(hover))
            .on_click(move |_, window, cx| on_select(index, window, cx))
    }
}

/// The layer the thumb is painted on, under the options. A spring moves
/// the thumb's position, an option index, to `selected`.
fn thumb(
    selected: usize,
    count: usize,
    laid_out: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    palette: &Palette,
) -> impl IntoElement {
    let shared = palette.shared;
    div().absolute().top_0().left_0().size_full().with_spring(
        "segmented-thumb",
        SpringAnimation::new(motion::GLIDE).to(position(selected)),
        move |layer, at: f32| {
            let paint = move |_, (), window: &mut gpui::Window, _: &mut gpui::App| {
                if selected >= count {
                    return;
                }
                let children = laid_out.borrow();
                let Some(bounds) = children
                    .get(1..=count)
                    .and_then(|options| thumb_bounds(at, options))
                else {
                    return;
                };
                let corners = px(OPTION_RADIUS).into();
                window.paint_drop_shadows(
                    bounds,
                    corners,
                    &[lift(elevation::CONTROL), halo(&shared, glow::REST)],
                );
                window.paint_quad(
                    fill(
                        bounds,
                        linear_gradient(
                            180.0,
                            linear_color_stop(shared.accent, 0.0),
                            linear_color_stop(shared.accent_bottom, 1.0),
                        ),
                    )
                    .corner_radii(corners),
                );
                window.paint_inset_shadows(
                    bounds,
                    corners,
                    &[BoxShadow::new(px(0.0), px(1.0), shared.accent_rim).inset()],
                );
            };
            layer.child(canvas(|_, _, _| {}, paint).absolute().size_full())
        },
    )
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::{point, size, Entity, VisualTestContext};

    use super::super::headless::{self, bounds, frames};
    use super::*;
    use crate::views::a11y_audit;

    #[test]
    fn keys_move_one_option_and_home_and_end_jump_to_the_ends() {
        assert_eq!(segment_for_key(1, 4, "right"), Some(2));
        assert_eq!(segment_for_key(1, 4, "down"), Some(2));
        assert_eq!(segment_for_key(1, 4, "left"), Some(0));
        assert_eq!(segment_for_key(1, 4, "up"), Some(0));
        assert_eq!(segment_for_key(3, 4, "right"), Some(3));
        assert_eq!(segment_for_key(0, 4, "left"), Some(0));
        assert_eq!(segment_for_key(2, 4, "home"), Some(0));
        assert_eq!(segment_for_key(0, 4, "end"), Some(3));
        assert_eq!(segment_for_key(0, 4, "tab"), None);
        assert_eq!(segment_for_key(0, 0, "right"), None);
    }

    fn at(x: f32, width: f32) -> Bounds<Pixels> {
        Bounds {
            origin: point(gpui::px(x), gpui::px(3.0)),
            size: size(gpui::px(width), gpui::px(OPTION_HEIGHT)),
        }
    }

    #[test]
    fn the_thumb_slides_between_options_of_any_width() {
        let options = [at(3.0, 40.0), at(45.0, 80.0), at(127.0, 60.0)];
        assert_eq!(thumb_bounds(0.0, &options), Some(options[0]));
        assert_eq!(thumb_bounds(1.0, &options), Some(options[1]));
        assert_eq!(thumb_bounds(2.0, &options), Some(options[2]));
        // Half-way from the second option to the third.
        assert_eq!(thumb_bounds(1.5, &options), Some(at(86.0, 70.0)));
        // A spring overshoots: the thumb stays over the options.
        assert_eq!(thumb_bounds(2.2, &options), Some(options[2]));
        assert_eq!(thumb_bounds(-0.1, &options), Some(options[0]));
        assert_eq!(thumb_bounds(0.4, &options[..1]), Some(options[0]));
        assert_eq!(thumb_bounds(0.0, &[]), None);
    }

    #[test]
    fn the_thumb_follows_an_option_onto_the_next_row() {
        // A wrapped well: the third option starts a second row.
        let mut below = at(3.0, 60.0);
        below.origin.y = gpui::px(3.0 + OPTION_HEIGHT + 2.0);
        let options = [at(3.0, 40.0), at(45.0, 80.0), below];
        assert_eq!(thumb_bounds(2.0, &options), Some(below));
        assert_eq!(thumb_bounds(1.0, &options), Some(options[1]));
        // Half-way, it is half-way down too.
        let mid = thumb_bounds(1.5, &options).expect("options laid out");
        assert_eq!(mid.origin.y, gpui::px(3.0 + 1.0 + OPTION_HEIGHT / 2.0));
        assert_eq!(mid.origin.x, gpui::px(24.0));
    }

    /// The host of the headless tests: the selection, every change
    /// reported, and the control's focus.
    struct State {
        selected: usize,
        changes: Rc<RefCell<Vec<usize>>>,
        focus: Option<FocusHandle>,
    }

    /// A focused segmented control over three options, the first selected.
    fn open() -> (VisualTestContext, Entity<headless::Host<State>>) {
        let palette = headless::palette();
        let options: [SharedString; 3] = [
            SharedString::new_static("Acrylic"),
            SharedString::new_static("Mica"),
            SharedString::new_static("Opaque"),
        ];
        let (mut cx, host) = headless::open(
            State {
                selected: 0,
                changes: Rc::default(),
                focus: None,
            },
            move |state, _, cx| {
                let Some(focus) = state.focus.clone() else {
                    return div().into_any_element();
                };
                let changes = Rc::clone(&state.changes);
                let entity = cx.entity();
                let on_select: OnChange<usize> = Rc::new(move |index, _, cx| {
                    changes.borrow_mut().push(index);
                    entity.update(cx, |host, cx| {
                        host.state.selected = index;
                        cx.notify();
                    });
                });
                segmented(
                    "test",
                    &options,
                    state.selected,
                    &focus,
                    false,
                    &palette,
                    &on_select,
                )
                .into_any_element()
            },
        );
        let focus = host.update(&mut cx, |host, cx| {
            let focus = cx.focus_handle();
            host.state.focus = Some(focus.clone());
            cx.notify();
            focus
        });
        cx.update(|window, cx| window.focus(&focus, cx));
        cx.run_until_parked();
        (cx, host)
    }

    fn changes(cx: &VisualTestContext, host: &Entity<headless::Host<State>>) -> Vec<usize> {
        host.read_with(cx, |host, _| host.state.changes.borrow().clone())
    }

    #[test]
    fn arrow_right_selects_the_next_option_once_and_home_and_end_jump() {
        let (mut cx, host) = open();
        cx.simulate_keystrokes("right");
        assert_eq!(changes(&cx, &host), [1], "one change for one key");
        cx.simulate_keystrokes("end");
        assert_eq!(changes(&cx, &host), [1, 2]);
        // At the end, End and Right change nothing and report nothing.
        cx.simulate_keystrokes("end right");
        assert_eq!(changes(&cx, &host), [1, 2]);
        cx.simulate_keystrokes("home");
        assert_eq!(changes(&cx, &host), [1, 2, 0]);
        assert_eq!(host.read_with(&cx, |host, _| host.state.selected), 0);
    }

    #[test]
    fn a_screen_reader_reads_every_option_and_the_choice_each_key_makes() {
        let (mut cx, _) = open();
        cx.simulate_accessibility_activation();
        frames(&mut cx, 2);
        let tree = a11y_audit::tree(&mut cx);
        let options: Vec<_> = tree
            .nodes
            .iter()
            .filter(|node| node.role == "RadioButton")
            .filter_map(|node| node.name())
            .collect();
        assert_eq!(options, ["Acrylic", "Mica", "Opaque"]);
        assert_eq!(
            tree.focused().map(|well| well.role.as_str()),
            Some("RadioGroup")
        );
        let read = |cx: &mut VisualTestContext| {
            a11y_audit::tree(cx)
                .active_descendant()
                .and_then(|option| option.name().map(str::to_owned))
        };
        assert_eq!(read(&mut cx).as_deref(), Some("Acrylic"));
        cx.simulate_keystrokes("end");
        frames(&mut cx, 1);
        assert_eq!(read(&mut cx).as_deref(), Some("Opaque"));
    }

    #[test]
    fn a_choice_past_the_last_option_selects_none() {
        let (mut cx, host) = open();
        host.update(&mut cx, |host, cx| {
            host.state.selected = 3;
            cx.notify();
        });
        frames(&mut cx, 2);
        assert!(cx.debug_bounds("segment-selected").is_none());
        cx.simulate_keystrokes("left");
        assert_eq!(changes(&cx, &host), [2]);
        assert!(cx.debug_bounds("segment-selected").is_some());
    }

    #[test]
    fn the_control_is_drawn_at_its_token_heights() {
        let (mut cx, _) = open();
        let well = bounds(&mut cx, "segmented-well");
        let option = bounds(&mut cx, "segment-selected");
        assert!((f32::from(well.size.height) - control::LG).abs() < 0.01);
        assert!((f32::from(option.size.height) - control::MD).abs() < 0.01);
        // Every option is a hit target of at least 24 x 24 (WCAG 2.5.8).
        assert!(f32::from(option.size.height) >= control::MIN_TARGET);
        assert!(f32::from(option.size.width) >= control::MIN_TARGET);
    }

    #[test]
    fn the_thumb_animates_only_while_it_slides() {
        let (mut cx, _) = open();
        assert_eq!(frames(&mut cx, 30), 0, "nothing moves at rest");
        cx.simulate_keystrokes("right");
        assert!(frames(&mut cx, 60) > 0, "the thumb slides");
        assert_eq!(frames(&mut cx, 60), 0, "and stops asking for frames");
        cx.update(|_, cx| cx.set_reduce_motion(true));
        frames(&mut cx, 1);
        cx.simulate_keystrokes("right");
        assert_eq!(frames(&mut cx, 60), 0, "reduce motion: the thumb jumps");
    }
}
