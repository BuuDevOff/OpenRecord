//! How the source inspector is drawn (ADR-0144).
//!
//! An opaque panel, as a menu is: a heading with the item's name and a
//! Close button; the blend mode as four choices and the opacity; the buttons that add a
//! filter; then one card per filter in the order they apply. Every
//! control is a Tab stop with the shared focus ring, and Tab and
//! Shift+Tab go round the panel's controls in the order they are drawn.
//! Escape and the undo keys are actions of the panel's key context
//! ([`super::KEY_CONTEXT`]).
//! Drawing formats nothing: the texts come from [`super::model`].

use gpui::{
    canvas, div, prelude::*, relative, ClickEvent, Context, Div, DragMoveEvent, FontWeight,
    KeyDownEvent, KeyUpEvent, MouseButton, MouseDownEvent, MouseUpEvent, Role, SharedString,
    Stateful, Toggled, Window,
};
use openrecord_domain::scene::{BlendMode, MaskChannel};

use super::model::{blend_label, FilterKind, FilterRow, KnobRow, SWATCHES};
use super::{
    CloseInspector, Control, RedoSceneEdit, SourceInspector, Stop, UndoSceneEdit, KEY_CONTEXT,
};
use crate::components::{focus_ring, ghost_button, menu_fill, toggle};
use crate::locale::{say, say_with, Key, Sentence};
use crate::theme::{Appearance, Palette};
use crate::tokens::{font_size, line_height, px, radius, spacing};

/// Width of the panel.
pub(super) const WIDTH: f32 = 340.0;
/// Most the panel grows before it scrolls.
const MAX_HEIGHT: f32 = 560.0;
/// Width of a slider's label.
const LABEL: f32 = 96.0;
/// Width of a slider's readout, enough for "-180°" and "100 %".
const READOUT: f32 = 44.0;
/// Height of a slider.
const SLIDER_HEIGHT: f32 = 16.0;
/// Diameter of a slider's knob.
const KNOB: f32 = 10.0;
/// Thickness of a slider's slot.
const SLOT: f32 = 4.0;
/// Side of a key colour swatch.
const SWATCH: f32 = 14.0;

/// What a slider drag carries: the slider it started on.
#[derive(Debug, Clone, Copy)]
struct KnobDrag(Control);

/// What a slider drag shows under the pointer: nothing, the knob moves.
struct NoPreview;

impl Render for NoPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        gpui::Empty
    }
}

/// Where `x` falls on a slider laid out from `left`, `width` wide: the
/// knob's centre stops half a knob from each end.
fn slider_position(x: f32, left: f32, width: f32) -> f32 {
    let span = (width - KNOB).max(1.0);
    ((x - left - KNOB / 2.0) / span).clamp(0.0, 1.0)
}

pub(super) fn caption(text: impl Into<SharedString>, color: gpui::Hsla) -> Div {
    div()
        .flex_none()
        .text_size(px(font_size::CAPTION))
        .line_height(px(line_height::CAPTION))
        .text_color(color)
        .child(text.into())
}

/// A text button of the panel.
pub(super) fn text_button(
    id: impl Into<gpui::ElementId>,
    selected: bool,
    disabled: bool,
    palette: &Palette,
) -> Stateful<Div> {
    ghost_button(id, selected, disabled, palette)
        .flex_none()
        .text_size(px(font_size::CAPTION))
        .line_height(px(line_height::CAPTION))
}

/// The slot, the filled part and the knob of a slider at `position`,
/// inside half a knob of each end; the fill is faint when `dimmed`.
fn slider_parts(position: f32, dimmed: bool, palette: &Palette) -> Div {
    let fill = if dimmed {
        palette.text_faint
    } else {
        palette.shared.accent
    };
    let slot_top = (SLIDER_HEIGHT - SLOT) / 2.0;
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(KNOB / 2.0))
        .right(px(KNOB / 2.0))
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(slot_top))
                .h(px(SLOT))
                .rounded_full()
                .bg(palette.well)
                .border_1()
                .border_color(palette.control_border),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .w(relative(position))
                .top(px(slot_top))
                .h(px(SLOT))
                .rounded_full()
                .bg(fill),
        )
        .child(
            div()
                .absolute()
                .left(relative(position))
                .ml(px(-KNOB / 2.0))
                .top(px((SLIDER_HEIGHT - KNOB) / 2.0))
                .size(px(KNOB))
                .rounded_full()
                .bg(palette.raised_hover)
                .border_1()
                .border_color(palette.shared.accent_edge),
        )
}

/// A slider's label, the slider and its readout on one line.
fn slider_line(
    label: &'static str,
    slider: Stateful<Div>,
    readout: SharedString,
    palette: &Palette,
) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(spacing::XS))
        .child(
            div()
                .flex_none()
                .w(px(LABEL))
                .truncate()
                .text_size(px(font_size::CAPTION))
                .line_height(px(line_height::CAPTION))
                .text_color(palette.text_muted)
                .child(label),
        )
        .child(slider)
        .child(
            div()
                .flex_none()
                .w(px(READOUT))
                .text_right()
                .text_size(px(font_size::CAPTION))
                .line_height(px(line_height::CAPTION))
                .text_color(palette.text)
                .child(readout),
        )
}

/// Move the focus to `focus` once the frame is drawn. The Production tab
/// takes the focus back, also once the frame is drawn, when the focus is
/// not inside it in the last frame, which is the case of a control the
/// inspector draws for the first time; this runs after it.
fn focus_later(
    focus: gpui::FocusHandle,
    window: &mut Window,
    cx: &mut Context<'_, SourceInspector>,
) {
    window.defer(cx, move |window, cx| window.focus(&focus, cx));
}

/// A press on a control keeps the pointer's events to it.
pub(super) fn keep_press(element: Stateful<Div>) -> Stateful<Div> {
    element.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

impl SourceInspector {
    /// `element` as the Tab stop `stop`: it tracks the stop's focus, is
    /// listed in the Tab order, and shows the ring while the keyboard
    /// moved the focus there.
    pub(super) fn reach(
        &mut self,
        element: Stateful<Div>,
        stop: Stop,
        order: &mut Vec<Stop>,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let focus = self.stop(stop, cx);
        order.push(stop);
        if self.pending_focus == Some(stop) {
            self.pending_focus = None;
            self.moving_focus = Some(stop);
            focus_later(focus.clone(), window, cx);
            self.reveal(stop);
        }
        let element = element.relative().track_focus(&focus);
        if self.keyboard && focus.is_focused(window) {
            element.child(focus_ring(radius::SM, 1.0, palette))
        } else {
            element
        }
    }

    /// The controls of the animation, the child `row` of the panel, are the
    /// next Tab stops.
    fn reach_animation(&mut self, row: usize, order: &mut Vec<Stop>, cx: &Context<'_, Self>) {
        self.animation_row = row;
        for (index, focus) in self.animation.read(cx).stops(cx).into_iter().enumerate() {
            let stop = Stop::Animation(index);
            self.stops.insert(stop, focus);
            order.push(stop);
        }
    }

    /// When the control that had the focus is gone (its filter was
    /// removed or undone), give the focus to the first Add button, or to
    /// Close, so that the keys keep working in the panel.
    fn keep_focus(&mut self, order: &[Stop], window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(moving) = self.moving_focus.take() {
            self.focused = Some(moving);
            return;
        }
        let now = order
            .iter()
            .copied()
            .find(|stop| self.stops.get(stop).is_some_and(|f| f.is_focused(window)));
        if now.is_none() && self.focused.is_some_and(|stop| !order.contains(&stop)) {
            let fallback = [Stop::Add(FilterKind::ColorCorrection), Stop::Close]
                .into_iter()
                .find(|stop| order.contains(stop));
            if let Some(focus) = fallback.and_then(|stop| self.stops.get(&stop)) {
                focus_later(focus.clone(), window, cx);
                self.focused = fallback;
                return;
            }
        }
        self.focused = now;
    }

    /// Move the focus to the next stop in `order`, or the previous one.
    fn cycle(&mut self, back: bool, window: &mut Window, cx: &mut Context<'_, Self>) {
        let order = std::mem::take(&mut self.order);
        let now = order
            .iter()
            .position(|stop| self.stops.get(stop).is_some_and(|f| f.is_focused(window)));
        let count = order.len();
        if count > 0 {
            let next = match (now, back) {
                (Some(at), false) => (at + 1) % count,
                (Some(at), true) => (at + count - 1) % count,
                (None, false) => 0,
                (None, true) => count - 1,
            };
            if let Some(focus) = self.stops.get(&order[next]) {
                window.focus(focus, cx);
                self.reveal(order[next]);
            }
        }
        self.order = order;
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        let plain = !(modifiers.control || modifiers.alt || modifiers.platform);
        if keystroke.key == "tab" && plain {
            self.keyboard = true;
            cx.stop_propagation();
            self.cycle(modifiers.shift, window, cx);
        } else if matches!(keystroke.key.as_str(), "enter" | "space") {
            self.keyboard = true;
        }
    }

    fn header(
        &mut self,
        name: SharedString,
        order: &mut Vec<Stop>,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let close = text_button("inspector-close", false, false, palette)
            .debug_selector(|| "inspector-close".to_owned())
            .role(Role::Button)
            .aria_label(say(Key::InspectCloseName))
            .on_click(cx.listener(|inspector, _: &ClickEvent, _, cx| inspector.close(cx)))
            .child(say(Key::InspectClose));
        let close = self.reach(keep_press(close), Stop::Close, order, palette, window, cx);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing::XS))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .truncate()
                    .text_size(px(font_size::LABEL))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.text)
                    .child(name),
            )
            .child(close)
    }

    fn blend_row(
        &mut self,
        current: BlendMode,
        order: &mut Vec<Stop>,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let mut choices = div()
            .id("inspector-blend")
            .flex()
            .flex_none()
            .gap(px(2.0))
            .role(Role::RadioGroup)
            .aria_label(say(Key::InspectBlend));
        for (number, mode) in BlendMode::ALL.into_iter().enumerate() {
            let chosen = mode == current;
            let element = text_button(("inspector-blend", number), chosen, false, palette)
                .debug_selector(move || format!("inspector-blend-{number}"))
                .role(Role::RadioButton)
                .aria_label(say_with(
                    Key::InspectBlendName,
                    &[("mode", blend_label(mode))],
                ))
                .aria_toggled(Toggled::from(chosen))
                .on_click(cx.listener(move |inspector, _: &ClickEvent, _, cx| {
                    inspector.set_blend(mode, cx);
                }))
                .child(blend_label(mode));
            choices = choices.child(self.reach(
                keep_press(element),
                Stop::Blend(mode),
                order,
                palette,
                window,
                cx,
            ));
        }
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(spacing::XS))
            .child(caption(say(Key::InspectBlend), palette.text_muted))
            .child(choices)
    }

    fn add_row(
        &mut self,
        full: bool,
        order: &mut Vec<Stop>,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let mut row = div().flex().flex_none().flex_wrap().gap(px(2.0));
        for (number, kind) in FilterKind::ALL.into_iter().enumerate() {
            let element = text_button(("inspector-add", number), false, full, palette)
                .debug_selector(move || format!("inspector-add-{number}"))
                .role(Role::Button)
                .aria_label(kind.add_label())
                .child(kind.add_label());
            row = row.child(if full {
                element
            } else {
                let element =
                    element.on_click(cx.listener(move |inspector, _: &ClickEvent, _, cx| {
                        inspector.add_filter(kind, cx);
                    }));
                self.reach(
                    keep_press(element),
                    Stop::Add(kind),
                    order,
                    palette,
                    window,
                    cx,
                )
            });
        }
        row
    }

    #[allow(clippy::too_many_arguments)]
    fn card_header(
        &mut self,
        slot: usize,
        count: usize,
        row: &FilterRow,
        order: &mut Vec<Stop>,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let title = row.title.clone();
        let number = (slot + 1).to_string();
        let named = |key| say_with(key, &[("filter", &title), ("number", &number)]);
        let switch = toggle(("inspector-switch", slot), row.enabled, palette)
            .debug_selector(move || format!("inspector-switch-{slot}"))
            .role(Role::Switch)
            .aria_label(named(Key::InspectFilterOn))
            .aria_toggled(Toggled::from(row.enabled))
            .on_click(cx.listener(move |inspector, _: &ClickEvent, _, cx| {
                inspector.switch_filter(slot, cx);
            }));
        let switch = self.reach(
            keep_press(switch),
            Stop::Switch(slot),
            order,
            palette,
            window,
            cx,
        );
        let mut header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing::XS))
            .child(switch)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .truncate()
                    .text_size(px(font_size::CAPTION))
                    .line_height(px(line_height::CAPTION))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if row.enabled {
                        palette.text
                    } else {
                        palette.text_muted
                    })
                    .child(title.clone()),
            );
        let buttons: [(&str, &str, Stop, bool); 3] = [
            ("up", say(Key::InspectUp), Stop::Up(slot), slot == 0),
            (
                "down",
                say(Key::InspectDown),
                Stop::Down(slot),
                slot + 1 >= count,
            ),
            ("remove", say(Key::InspectRemove), Stop::Remove(slot), false),
        ];
        for (name, label, stop, disabled) in buttons {
            let element = text_button(
                SharedString::from(format!("inspector-{name}-{slot}")),
                false,
                disabled,
                palette,
            )
            .debug_selector(move || format!("inspector-{name}-{slot}"))
            .role(Role::Button)
            .aria_label(match stop {
                Stop::Up(_) => named(Key::InspectUpName),
                Stop::Down(_) => named(Key::InspectDownName),
                _ => named(Key::InspectRemoveName),
            })
            .child(label);
            header = header.child(if disabled {
                element
            } else {
                let element = element.on_click(cx.listener(
                    move |inspector, _: &ClickEvent, _, cx| match stop {
                        Stop::Up(_) => inspector.move_filter(slot, true, cx),
                        Stop::Down(_) => inspector.move_filter(slot, false, cx),
                        _ => inspector.remove_filter(slot, cx),
                    },
                ));
                self.reach(keep_press(element), stop, order, palette, window, cx)
            });
        }
        header
    }

    #[allow(clippy::too_many_arguments)]
    fn slider(
        &mut self,
        slot: Option<usize>,
        row: &KnobRow,
        dimmed: bool,
        order: &mut Vec<Stop>,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let control = Control {
            slot,
            knob: row.knob,
        };
        let range = row.knob.range();
        let name = slot.map_or_else(
            || "inspector-opacity".to_owned(),
            |slot| format!("inspector-knob-{slot}-{}", row.knob.label()),
        );
        let selector = name.clone();
        let track = self.track(control);
        let pressed = std::rc::Rc::clone(&track);
        let parts = slider_parts(row.position, dimmed, palette);
        let element = div()
            .id(SharedString::from(name))
            .debug_selector(move || selector.clone())
            .relative()
            .flex_1()
            .min_w(px(0.0))
            .h(px(SLIDER_HEIGHT))
            .rounded(px(radius::SM))
            .cursor_pointer()
            .role(Role::Slider)
            .aria_label(row.spoken.clone())
            .aria_value(row.readout.clone())
            .aria_numeric_value(f64::from(row.value))
            .aria_min_numeric_value(f64::from(*range.start()))
            .aria_max_numeric_value(f64::from(*range.end()))
            .child(
                canvas(
                    move |laid_out, _, _| track.set(Some(laid_out)),
                    |_, (), _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(parts)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |inspector, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    inspector.keyboard = false;
                    if let Some(bounds) = pressed.get() {
                        let at = slider_position(
                            f32::from(event.position.x),
                            f32::from(bounds.origin.x),
                            f32::from(bounds.size.width),
                        );
                        inspector.drag_to(control, at, true, cx);
                    }
                    inspector.pending_focus = Some(Stop::Knob(control));
                    window.refresh();
                }),
            )
            .on_drag(KnobDrag(control), |_, _, _, cx| cx.new(|_| NoPreview))
            .on_drag_move(
                cx.listener(move |inspector, event: &DragMoveEvent<KnobDrag>, _, cx| {
                    if event.drag(cx).0 != control {
                        return;
                    }
                    let at = slider_position(
                        f32::from(event.event.position.x),
                        f32::from(event.bounds.origin.x),
                        f32::from(event.bounds.size.width),
                    );
                    inspector.drag_to(control, at, false, cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|inspector, _: &MouseUpEvent, _, cx| inspector.release(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|inspector, _: &MouseUpEvent, _, cx| inspector.release(cx)),
            )
            .on_click(cx.listener(move |inspector, event: &ClickEvent, _, cx| {
                if event.click_count() >= 2 {
                    inspector.reset_knob(control, cx);
                }
            }))
            .on_key_down(cx.listener(move |inspector, event: &KeyDownEvent, _, cx| {
                let modifiers = event.keystroke.modifiers;
                if modifiers.control || modifiers.alt || modifiers.platform {
                    return;
                }
                if inspector.knob_key(control, &event.keystroke.key, event.is_held, cx) {
                    inspector.keyboard = true;
                    cx.stop_propagation();
                }
            }))
            .on_key_up(cx.listener(|inspector, _: &KeyUpEvent, _, cx| inspector.release(cx)));
        let element = self.reach(element, Stop::Knob(control), order, palette, window, cx);
        slider_line(row.knob.label(), element, row.readout.clone(), palette)
    }

    fn swatches(
        &mut self,
        slot: usize,
        key: [u8; 3],
        order: &mut Vec<Stop>,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let mut row = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing::XS))
            .child(
                div()
                    .flex_none()
                    .w(px(LABEL))
                    .child(caption(say(Key::InspectKeyColor), palette.text_muted)),
            );
        for (number, (name, colour)) in SWATCHES.into_iter().enumerate() {
            let chosen = colour == key;
            let [r, g, b] = colour;
            let fill = gpui::rgb(u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b));
            let element = text_button(
                SharedString::from(format!("inspector-swatch-{slot}-{number}")),
                chosen,
                false,
                palette,
            )
            .debug_selector(move || format!("inspector-swatch-{slot}-{number}"))
            .role(Role::RadioButton)
            .aria_label(say_with(Key::InspectKeyColorName, &[("name", say(name))]))
            .aria_toggled(Toggled::from(chosen))
            .on_click(cx.listener(move |inspector, _: &ClickEvent, _, cx| {
                inspector.set_key_colour(slot, colour, cx);
            }))
            .child(
                div()
                    .flex_none()
                    .size(px(SWATCH))
                    .rounded(px(radius::SM))
                    .border_1()
                    .border_color(palette.control_border)
                    .bg(fill),
            )
            .child(say(name));
            row = row.child(self.reach(
                keep_press(element),
                Stop::Swatch(slot, number),
                order,
                palette,
                window,
                cx,
            ));
        }
        row
    }

    #[allow(clippy::too_many_arguments)]
    fn mask_file_row(
        &mut self,
        slot: usize,
        file_name: Option<SharedString>,
        order: &mut Vec<Stop>,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let has_file = file_name.is_some();
        let choose = text_button(("inspector-choose", slot), false, false, palette)
            .debug_selector(move || format!("inspector-choose-{slot}"))
            .role(Role::Button)
            .aria_label(say(Key::InspectChooseName))
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                SourceInspector::choose_mask(slot, cx);
            }))
            .child(say(Key::InspectChoose));
        let choose = self.reach(
            keep_press(choose),
            Stop::Choose(slot),
            order,
            palette,
            window,
            cx,
        );
        let mut file_row = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing::XS))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .truncate()
                    .text_size(px(font_size::CAPTION))
                    .line_height(px(line_height::CAPTION))
                    .text_color(if has_file {
                        palette.text
                    } else {
                        palette.text_muted
                    })
                    .child(file_name.unwrap_or_else(|| say(Key::InspectNoImage).into())),
            )
            .child(choose);
        if has_file {
            let clear = text_button(("inspector-clear", slot), false, false, palette)
                .debug_selector(move || format!("inspector-clear-{slot}"))
                .role(Role::Button)
                .aria_label(say(Key::InspectClearName))
                .on_click(cx.listener(move |inspector, _: &ClickEvent, _, cx| {
                    inspector.set_mask_file(slot, None, cx);
                }))
                .child(say(Key::InspectClear));
            file_row = file_row.child(self.reach(
                keep_press(clear),
                Stop::Clear(slot),
                order,
                palette,
                window,
                cx,
            ));
        }
        file_row
    }

    #[allow(clippy::too_many_arguments)]
    fn mask_rows(
        &mut self,
        slot: usize,
        file_row: Div,
        channel: MaskChannel,
        invert: bool,
        order: &mut Vec<Stop>,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let mut channels = div()
            .id(("inspector-channels", slot))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.0))
            .role(Role::RadioGroup)
            .aria_label(say(Key::InspectMaskChannel))
            .child(
                div()
                    .flex_none()
                    .w(px(LABEL))
                    .child(caption(say(Key::InspectChannel), palette.text_muted)),
            );
        for (number, (value, label)) in [
            (MaskChannel::Alpha, Key::InspectAlpha),
            (MaskChannel::Luma, Key::InspectLuma),
        ]
        .into_iter()
        .enumerate()
        {
            let chosen = value == channel;
            let element = text_button(
                SharedString::from(format!("inspector-channel-{slot}-{number}")),
                chosen,
                false,
                palette,
            )
            .debug_selector(move || format!("inspector-channel-{slot}-{number}"))
            .role(Role::RadioButton)
            .aria_label(say_with(
                Key::InspectMaskChannelName,
                &[("name", say(label))],
            ))
            .aria_toggled(Toggled::from(chosen))
            .on_click(cx.listener(move |inspector, _: &ClickEvent, _, cx| {
                inspector.change_mask(slot, |mask| mask.channel = value, cx);
            }))
            .child(say(label));
            channels = channels.child(self.reach(
                keep_press(element),
                Stop::Channel(slot, value),
                order,
                palette,
                window,
                cx,
            ));
        }
        let flip = toggle(("inspector-invert", slot), invert, palette)
            .debug_selector(move || format!("inspector-invert-{slot}"))
            .role(Role::Switch)
            .aria_label(say(Key::InspectInvertName))
            .aria_toggled(Toggled::from(invert))
            .on_click(cx.listener(move |inspector, _: &ClickEvent, _, cx| {
                inspector.change_mask(slot, |mask| mask.invert = !invert, cx);
            }));
        let flip = self.reach(
            keep_press(flip),
            Stop::Invert(slot),
            order,
            palette,
            window,
            cx,
        );
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(spacing::XS))
            .child(file_row)
            .child(channels)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(spacing::XS))
                    .child(
                        div()
                            .flex_none()
                            .w(px(LABEL))
                            .child(caption(say(Key::InspectInvert), palette.text_muted)),
                    )
                    .child(flip),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn card(
        &mut self,
        slot: usize,
        count: usize,
        row: &FilterRow,
        order: &mut Vec<Stop>,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let mut card = div()
            .id(("inspector-filter", slot))
            .debug_selector(move || format!("inspector-filter-{slot}"))
            .role(Role::Group)
            .aria_label(row.spoken.clone())
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(spacing::XS))
            .p(px(spacing::XS))
            .rounded(px(radius::SM))
            .border_1()
            .border_color(palette.border)
            .child(self.card_header(slot, count, row, order, palette, window, cx));
        if let Some(key) = row.key {
            card = card.child(self.swatches(slot, key, order, palette, window, cx));
        }
        if let Some(words) = row.plugin.clone() {
            card = card.child(
                div()
                    .id(("inspector-plugin", slot))
                    .debug_selector(move || format!("inspector-plugin-{slot}"))
                    .role(Role::Status)
                    .text_size(px(font_size::CAPTION))
                    .line_height(px(line_height::CAPTION))
                    .text_color(palette.text_muted)
                    .child(words),
            );
        }
        if let Some(effect) = &row.effect {
            card = card.child(self.effect_section(slot, effect, order, palette, window, cx));
        }
        for knob in &row.knobs {
            card =
                card.child(self.slider(Some(slot), knob, !row.enabled, order, palette, window, cx));
        }
        if let Some(mask) = &row.mask {
            let file_row =
                self.mask_file_row(slot, mask.file_name.clone(), order, palette, window, cx);
            card = card.child(self.mask_rows(
                slot,
                file_row,
                mask.channel,
                mask.invert,
                order,
                palette,
                window,
                cx,
            ));
        }
        card
    }
}

impl Render for SourceInspector {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let Some(shown) = self.shown.clone() else {
            self.order.clear();
            return div().id("inspector-closed");
        };
        let palette = cx.global::<Appearance>().settings.palette();
        let mut order = Vec::new();
        let header = self.header(shown.name.clone(), &mut order, &palette, window, cx);
        let mut panel = div()
            .id("inspector")
            .debug_selector(|| "inspector".to_owned())
            .role(Role::Dialog)
            .aria_label(say_with(Key::InspectTitle, &[("name", &shown.name)]))
            .track_focus(&self.focus)
            .occlude()
            .flex()
            .flex_col()
            .w(px(WIDTH))
            .max_h(px(MAX_HEIGHT))
            .gap(px(spacing::S))
            .p(px(spacing::S))
            .rounded(px(radius::MD))
            .bg(menu_fill(&palette))
            .border_1()
            .border_color(palette.border)
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|inspector, _: &MouseDownEvent, _, _| inspector.keyboard = false),
            )
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(|inspector, _: &CloseInspector, _, cx| inspector.close(cx)))
            .on_action(cx.listener(|inspector, _: &UndoSceneEdit, _, cx| {
                inspector.step_history(true, cx);
            }))
            .on_action(cx.listener(|inspector, _: &RedoSceneEdit, _, cx| {
                inspector.step_history(false, cx);
            }))
            .on_key_down(cx.listener(Self::on_key))
            .child(header);
        // What the source is doing, under the heading (ADR-0197).
        let status = self.status_line(&mut order, &palette, window, cx);
        let status_rows = usize::from(status.is_some());
        panel = panel.children(status);
        let instances = shown.instances.clone().map(|words| {
            caption(words, palette.text_muted)
                .id("inspector-instances")
                .debug_selector(|| "inspector-instances".to_owned())
                .role(Role::Status)
        });
        let instance_rows = usize::from(instances.is_some());
        panel = panel.children(instances);
        let settings = self.settings_section(&mut order, &palette, window, cx);
        let setting_rows = usize::from(settings.is_some());
        panel = panel.children(settings);
        if shown.source {
            let full = shown.filters.len() >= openrecord_domain::scene::limits::MAX_FILTERS;
            panel = panel
                .child(self.blend_row(shown.blend, &mut order, &palette, window, cx))
                .child(self.slider(
                    None,
                    &shown.opacity,
                    false,
                    &mut order,
                    &palette,
                    window,
                    cx,
                ))
                .child(caption(say(Key::InspectFilters), palette.text_muted))
                .child(self.add_row(full, &mut order, &palette, window, cx));
            let plugins = self.add_plugins(full, &mut order, &palette, window, cx);
            // Heading, status, instances, settings, blend mode, opacity, caption and
            // Add buttons come first.
            self.first_card =
                5 + status_rows + instance_rows + setting_rows + usize::from(plugins.is_some());
            panel = panel.children(plugins);
            if shown.filters.is_empty() {
                panel = panel.child(caption(say(Key::InspectNoFilter), palette.text_muted));
            }
            let count = shown.filters.len();
            for (slot, row) in shown.filters.iter().enumerate() {
                panel = panel.child(self.card(slot, count, row, &mut order, &palette, window, cx));
            }
        } else {
            panel = panel.child(caption(say(Key::InspectNoSource), palette.text_muted));
        }
        // After the filters, or the line that says there is none.
        let filters = shown
            .source
            .then_some(self.first_card + shown.filters.len().max(1));
        let row = filters.unwrap_or(2 + status_rows + instance_rows);
        self.reach_animation(row, &mut order, cx);
        panel = panel.child(self.animation.clone());
        if let Some(notice) = self.notice.as_ref().map(Sentence::said) {
            panel = panel.child(
                caption(notice, palette.error_text)
                    .id("inspector-notice")
                    .debug_selector(|| "inspector-notice".to_owned())
                    .role(Role::Alert),
            );
        }
        self.keep_focus(&order, window, cx);
        self.order = order;
        panel
    }
}
