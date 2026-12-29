//! How the mixer's strips are drawn (TASK.md 6.5, ADR-0074).
//!
//! Each strip is a column of glass: its name, the stereo meter (the
//! engine's peak in a lighter shade behind its RMS, and the hold marks)
//! beside the fader, the fader's readout, and four keys: mute, solo, the
//! headphones that listen to a source ([`super::monitor`]) and the
//! clipping light. The device ([`super::devices`]) is under the name, and
//! under the fader the trim of an input (ADR-0110) and the pan of a stereo
//! strip. In a mixer too low for that column ([`fits_tall`]) the device
//! goes beside the name and the trim, the pan and the sends beside the
//! keys, in a wider strip, so that no control covers another. The effects editor of a strip ([`super::draw_effects`]) floats
//! over what is above the mixer. Every
//! control is a Tab stop with the shared
//! focus ring. Drawing formats nothing and builds the same elements
//! whatever the meters read: the texts come from the strip
//! ([`super::rows::StripTexts`]) and the element ids are numbered.

use gpui::{
    actions, anchored, canvas, deferred, div, point, prelude::*, relative, Anchor, ClickEvent,
    Context, Div, DragMoveEvent, Hsla, KeyBinding, KeyDownEvent, MouseButton, MouseDownEvent,
    Render, Role, Stateful, Toggled, Window,
};

use super::devices::{self, MenuKind};
use super::fader;
use super::meter::{MeterView, CHANNELS};
use super::monitor;
use super::pan;
use super::panel::MixerPanel;
use super::rows::StripRow;
use super::trim;
use crate::components::{empty_state, focus_ring, ghost_button};
use crate::locale::{self, service_words, text, Key};
use crate::probe;
use crate::theme::{Appearance, Palette};
use crate::tokens::{control, font_size, line_height, px, radius, spacing};

actions!(
    mixer,
    [
        /// Undo the last change of the audio routing.
        Undo,
        /// Redo the last undone change of the audio routing.
        Redo,
    ]
);

/// Key context of the mixer's strips.
pub const KEY_CONTEXT: &str = "Mixer";

/// Width of a strip: its meter, fader and controls side by side.
const STRIP_WIDTH: f32 = 108.0;
/// Width of the column of a strip's readout and buttons: two buttons and
/// a gap.
const COLUMN: f32 = 52.0;
/// Width of the column beside the keys of a low strip: its trim, pan and
/// sends.
const SIDE: f32 = 104.0;
/// Space between the lines of a strip.
const LINE_GAP: f32 = 2.0;
/// Height of a strip's name, device, readout, keys, trim and pan over one
/// another, with its padding and border: under it a strip without sends is
/// drawn low.
const TALL: f32 = 2.0 * (spacing::XS + 1.0)
    + 3.0 * line_height::CAPTION
    + 2.0 * control::SM
    + 2.0 * PAN_HEIGHT
    + 6.0 * LINE_GAP;
/// Width of one meter bar.
const BAR: f32 = 5.0;
/// Thickness of the fader's slot.
const SLOT: f32 = 4.0;
/// Height of the fader's thumb.
const THUMB: f32 = 12.0;
/// Width of the fader's travel.
const TRAVEL: f32 = 26.0;
/// Height of the pan control.
const PAN_HEIGHT: f32 = 14.0;
/// Size of the pan control's knob, and of an effect slider's.
pub(super) const PAN_KNOB: f32 = 10.0;
/// Width of the pan's readout, enough for "R100".
const PAN_READOUT: f32 = 30.0;
/// Width of the trim's readout, enough for "-23.5 dB".
const TRIM_READOUT: f32 = 40.0;
/// Gap between the mixer and the effects editor floating over it.
const EDITOR_OFFSET: f32 = 6.0;
/// Room the effects editor keeps from the window's edges.
pub(super) const EDITOR_MARGIN: f32 = 8.0;
/// Steps of the meter from which it is drawn in the warning colour:
/// -12 dBFS.
const WARN_STEPS: u16 = 192;
/// Steps of the meter drawn in the clipping colour: full scale.
const CLIP_STEPS: u16 = super::meter::STEPS;
/// Opacity of the peak part of a bar, drawn behind the solid RMS part.
const PEAK_OPACITY: f32 = 0.45;

/// Where the mixer's keys apply: in the mixer, but not in a text field,
/// whose undo and redo are its own.
const EDIT_PREDICATE: &str = "Mixer && !TextInput";

/// The mixer's key bindings: undo and redo, as in the scenes rail.
pub fn bind_keys(cx: &mut gpui::App) {
    use super::super::scenes::keys::{REDO_KEYS, UNDO_KEYS};
    let context = Some(EDIT_PREDICATE);
    let mut bindings = Vec::with_capacity(UNDO_KEYS.len() + REDO_KEYS.len());
    bindings.extend(
        UNDO_KEYS
            .iter()
            .map(|keys| KeyBinding::new(keys, Undo, context)),
    );
    bindings.extend(
        REDO_KEYS
            .iter()
            .map(|keys| KeyBinding::new(keys, Redo, context)),
    );
    cx.bind_keys(bindings);
}

/// Whether strips whose tallest sends take `sends` have room for their
/// lines over one another in a mixer `height` high.
fn fits_tall(height: f32, sends: f32) -> bool {
    let sends = if sends > 0.0 { sends + LINE_GAP } else { 0.0 };
    height + 0.5 >= TALL + sends
}

/// What a fader drag carries: the strip it started on.
#[derive(Debug, Clone, Copy)]
struct FaderDrag(usize);

/// What a pan drag carries: the strip it started on.
#[derive(Debug, Clone, Copy)]
struct PanDrag(usize);

/// What a trim drag carries: the strip it started on.
#[derive(Debug, Clone, Copy)]
struct TrimDrag(usize);

/// What a fader drag shows under the pointer: nothing, the thumb moves.
pub(super) struct NoPreview;

impl Render for NoPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        gpui::Empty
    }
}

/// Where on the travel `y` falls, from 0 at the bottom to 1 at the top,
/// for a travel from `top` that is `height` high: the thumb's centre
/// stops half a thumb from each end.
fn travel_position(y: f32, top: f32, height: f32) -> f32 {
    let span = height - THUMB;
    if span <= 0.0 {
        return 0.0;
    }
    (1.0 - (y - top - THUMB / 2.0) / span).clamp(0.0, 1.0)
}

/// Where across the pan control `x` falls, from 0 at the left end to 1 at
/// the right, for a control from `left` that is `width` wide: the knob's
/// centre stops half a knob from each end.
pub(super) fn pan_position(x: f32, left: f32, width: f32) -> f32 {
    let span = width - PAN_KNOB;
    if span <= 0.0 {
        return 0.5;
    }
    ((x - left - PAN_KNOB / 2.0) / span).clamp(0.0, 1.0)
}

/// The colour of a meter bar `steps` high.
fn bar_color(steps: u16, palette: &Palette) -> Hsla {
    if steps >= CLIP_STEPS {
        palette.shared.meter_clip
    } else if steps >= WARN_STEPS {
        palette.shared.meter_warn
    } else {
        palette.shared.meter_ok
    }
}

/// One bar of a meter: the peak `level` in a lighter shade, the `rms`
/// solid over it, and the hold mark. Always the same three elements.
fn bar(level: u16, rms: u16, hold: u16, palette: &Palette) -> Div {
    div()
        .relative()
        .w(px(BAR))
        .h_full()
        .rounded(px(1.0))
        .bg(palette.well)
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .h(relative(MeterView::fraction(level)))
                .bg(bar_color(level, palette).opacity(PEAK_OPACITY)),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .h(relative(MeterView::fraction(rms)))
                .bg(bar_color(rms, palette)),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(relative(MeterView::fraction(hold)))
                .h(px(1.0))
                .bg(if hold == 0 {
                    palette.well
                } else {
                    palette.text_muted
                }),
        )
}

/// The stereo meter: one bar per channel drawn, always two elements so
/// that the tree has the same shape whatever is measured.
fn meter(shown: &MeterView, palette: &Palette) -> Div {
    let mut meter = div().flex().flex_none().gap(px(2.0)).h_full();
    for index in 0..CHANNELS {
        let drawn = usize::from(shown.channels.max(1));
        // A mono meter draws its one channel on both bars.
        let channel = if index < drawn { index } else { 0 };
        meter = meter.child(bar(
            shown.level[channel],
            shown.rms[channel],
            shown.hold[channel],
            palette,
        ));
    }
    meter
}

/// `element` as a Tab stop: it tracks `focus` and draws the focus ring
/// while the keyboard moved the focus to it.
pub(super) fn reachable(
    element: Stateful<Div>,
    focus: &gpui::FocusHandle,
    keyboard: bool,
    palette: &Palette,
    window: &Window,
) -> Stateful<Div> {
    let element = element.relative().track_focus(focus);
    if keyboard && focus.is_focused(window) {
        element.child(focus_ring(radius::SM, 1.0, palette))
    } else {
        element
    }
}

/// A press on a strip button keeps the focus where it is, as the
/// transport bar's buttons do; the keyboard reaches it with Tab.
pub(super) fn keep_focus(element: Stateful<Div>) -> Stateful<Div> {
    element.on_mouse_down(MouseButton::Left, |_, window, cx| {
        window.prevent_default();
        cx.stop_propagation();
    })
}

/// The slot, the 0 dB mark and the thumb of a fader at `position`.
fn fader_parts(position: f32, unity: f32, palette: &Palette) -> [Div; 3] {
    let inset = || {
        div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(THUMB / 2.0))
            .bottom(px(THUMB / 2.0))
    };
    let slot = inset().child(
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px((TRAVEL - SLOT) / 2.0))
            .w(px(SLOT))
            .rounded_full()
            .bg(palette.well)
            .border_1()
            .border_color(palette.control_border),
    );
    let mark = inset().child(
        div()
            .absolute()
            .left(px(4.0))
            .right(px(4.0))
            .bottom(relative(unity))
            .h(px(1.0))
            .bg(palette.text_faint),
    );
    let thumb = inset().child(
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(relative(position))
            .mb(px(-THUMB / 2.0))
            .h(px(THUMB))
            .rounded(px(3.0))
            .bg(palette.raised_hover)
            .border_1()
            .border_color(palette.shared.accent_edge)
            .child(
                div()
                    .absolute()
                    .left(px(3.0))
                    .right(px(3.0))
                    .top(px(THUMB / 2.0 - 1.5))
                    .h(px(1.0))
                    .bg(palette.shared.accent),
            ),
    );
    [slot, mark, thumb]
}

/// The fader of strip `index`: its slot, the 0 dB mark and the thumb.
fn fader(
    index: usize,
    row: &StripRow,
    keyboard: bool,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, MixerPanel>,
) -> Stateful<Div> {
    let position = fader::position(row.strip.gain);
    let unity = fader::position(1.0);
    let travel = row.travel.clone();
    let measure = canvas(
        move |laid_out, _, _| travel.set(Some(laid_out)),
        |_, (), _, _| {},
    )
    .absolute()
    .size_full();
    let pressed = row.travel.clone();
    let element = div()
        .id(("mixer-fader", index))
        .debug_selector(move || format!("mixer-fader-{index}"))
        .flex_none()
        .w(px(TRAVEL))
        .h_full()
        .rounded(px(radius::SM))
        .cursor_pointer()
        .role(Role::Slider)
        .aria_label(row.texts.fader.clone())
        .aria_value(row.texts.gain.clone())
        .aria_numeric_value(f64::from(
            fader::gain_to_db(row.strip.gain).unwrap_or(f32::NEG_INFINITY),
        ))
        .aria_min_numeric_value(f64::from(fader::FLOOR_DB))
        .aria_max_numeric_value(f64::from(fader::TOP_DB))
        .child(measure)
        .children(fader_parts(position, unity, palette))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |panel, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                if let Some(bounds) = pressed.get() {
                    let at = travel_position(
                        f32::from(event.position.y),
                        f32::from(bounds.origin.y),
                        f32::from(bounds.size.height),
                    );
                    panel.drag_fader(index, at, true, cx);
                }
                panel.focus_fader_later(index, window, cx);
            }),
        )
        .on_drag(FaderDrag(index), |_, _, _, cx| cx.new(|_| NoPreview))
        .on_drag_move(
            cx.listener(move |panel, event: &DragMoveEvent<FaderDrag>, _, cx| {
                if event.drag(cx).0 != index {
                    return;
                }
                let at = travel_position(
                    f32::from(event.event.position.y),
                    f32::from(event.bounds.origin.y),
                    f32::from(event.bounds.size.height),
                );
                panel.drag_fader(index, at, false, cx);
            }),
        )
        .on_click(cx.listener(move |panel, event: &ClickEvent, _, cx| {
            if event.click_count() >= 2 {
                panel.reset_fader(index, cx);
            }
        }))
        .on_key_down(cx.listener(move |panel, event: &KeyDownEvent, _, cx| {
            let modifiers = event.keystroke.modifiers;
            if modifiers.control || modifiers.alt || modifiers.platform {
                return;
            }
            if panel.fader_key(index, &event.keystroke.key, event.is_held, cx) {
                cx.stop_propagation();
            }
        }));
    reachable(element, &row.focus.fader, keyboard, palette, window)
}

/// The slot, the centre mark, the part from the centre to the pan and the
/// knob of a pan control at `position`, inside half a knob of each end.
fn pan_parts(position: f32, palette: &Palette) -> Div {
    let slot_top = (PAN_HEIGHT - SLOT) / 2.0;
    let (from, to) = if position < 0.5 {
        (position, 0.5)
    } else {
        (0.5, position)
    };
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(PAN_KNOB / 2.0))
        .right(px(PAN_KNOB / 2.0))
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
                .left(relative(from))
                .w(relative(to - from))
                .top(px(slot_top))
                .h(px(SLOT))
                .bg(palette.shared.accent),
        )
        .child(
            div()
                .absolute()
                .left(relative(0.5))
                .top(px(2.0))
                .bottom(px(2.0))
                .w(px(1.0))
                .bg(palette.text_faint),
        )
        .child(
            div()
                .absolute()
                .left(relative(position))
                .ml(px(-PAN_KNOB / 2.0))
                .top(px((PAN_HEIGHT - PAN_KNOB) / 2.0))
                .size(px(PAN_KNOB))
                .rounded_full()
                .bg(palette.raised_hover)
                .border_1()
                .border_color(palette.shared.accent_edge),
        )
}

/// The pan control of strip `index` and its readout. A strip that is not
/// stereo has none; its row keeps the height so that strips line up.
fn pan_row(
    index: usize,
    row: &StripRow,
    keyboard: bool,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, MixerPanel>,
) -> Div {
    let line = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(spacing::XS))
        .h(px(PAN_HEIGHT));
    if !row.stereo {
        return line;
    }
    let travel = row.pan_travel.clone();
    let measure = canvas(
        move |laid_out, _, _| travel.set(Some(laid_out)),
        |_, (), _, _| {},
    )
    .absolute()
    .size_full();
    let pressed = row.pan_travel.clone();
    let control = div()
        .id(("mixer-pan", index))
        .debug_selector(move || format!("mixer-pan-{index}"))
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .rounded(px(radius::SM))
        .cursor_pointer()
        .role(Role::Slider)
        .aria_label(row.texts.pan_name.clone())
        .aria_value(row.texts.pan_value.clone())
        .aria_numeric_value(f64::from(row.strip.pan))
        .aria_min_numeric_value(-1.0)
        .aria_max_numeric_value(1.0)
        .child(measure)
        .child(pan_parts(pan::position(row.strip.pan), palette))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |panel, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                if let Some(bounds) = pressed.get() {
                    let at = pan_position(
                        f32::from(event.position.x),
                        f32::from(bounds.origin.x),
                        f32::from(bounds.size.width),
                    );
                    panel.drag_pan(index, at, true, cx);
                }
                panel.focus_pan_later(index, window, cx);
            }),
        )
        .on_drag(PanDrag(index), |_, _, _, cx| cx.new(|_| NoPreview))
        .on_drag_move(
            cx.listener(move |panel, event: &DragMoveEvent<PanDrag>, _, cx| {
                if event.drag(cx).0 != index {
                    return;
                }
                let at = pan_position(
                    f32::from(event.event.position.x),
                    f32::from(event.bounds.origin.x),
                    f32::from(event.bounds.size.width),
                );
                panel.drag_pan(index, at, false, cx);
            }),
        )
        .on_click(cx.listener(move |panel, event: &ClickEvent, _, cx| {
            if event.click_count() >= 2 {
                panel.reset_pan(index, cx);
            }
        }))
        .on_key_down(cx.listener(move |panel, event: &KeyDownEvent, _, cx| {
            let modifiers = event.keystroke.modifiers;
            if modifiers.control || modifiers.alt || modifiers.platform {
                return;
            }
            if panel.pan_key(index, &event.keystroke.key, event.is_held, cx) {
                cx.stop_propagation();
            }
        }));
    line.child(reachable(
        control,
        &row.focus.pan,
        keyboard,
        palette,
        window,
    ))
    .child(
        div()
            .flex_none()
            .w(px(PAN_READOUT))
            .text_right()
            .text_size(px(font_size::CAPTION))
            .line_height(px(line_height::CAPTION))
            .text_color(palette.text_muted)
            .child(row.texts.pan.clone()),
    )
}

/// The trim control of strip `index` and its readout, drawn like the pan
/// from its centre (0 dB). A strip that is not an input has none; its row
/// keeps the height so that strips line up.
fn trim_row(
    index: usize,
    row: &StripRow,
    keyboard: bool,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, MixerPanel>,
) -> Div {
    let line = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(spacing::XS))
        .h(px(PAN_HEIGHT));
    let Some(value) = row.trim else {
        return line;
    };
    let travel = row.trim_travel.clone();
    let measure = canvas(
        move |laid_out, _, _| travel.set(Some(laid_out)),
        |_, (), _, _| {},
    )
    .absolute()
    .size_full();
    let pressed = row.trim_travel.clone();
    let control = div()
        .id(("mixer-trim", index))
        .debug_selector(move || format!("mixer-trim-{index}"))
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .rounded(px(radius::SM))
        .cursor_pointer()
        .role(Role::Slider)
        .aria_label(row.texts.trim_name.clone())
        .aria_value(row.texts.trim.clone())
        .aria_numeric_value(f64::from(
            fader::gain_to_db(value).unwrap_or(f32::NEG_INFINITY),
        ))
        .aria_min_numeric_value(f64::from(trim::FLOOR_DB))
        .aria_max_numeric_value(f64::from(trim::TOP_DB))
        .child(measure)
        .child(pan_parts(trim::position(value), palette))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |panel, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                if let Some(bounds) = pressed.get() {
                    let at = pan_position(
                        f32::from(event.position.x),
                        f32::from(bounds.origin.x),
                        f32::from(bounds.size.width),
                    );
                    panel.drag_trim(index, at, true, cx);
                }
                panel.focus_trim_later(index, window, cx);
            }),
        )
        .on_drag(TrimDrag(index), |_, _, _, cx| cx.new(|_| NoPreview))
        .on_drag_move(
            cx.listener(move |panel, event: &DragMoveEvent<TrimDrag>, _, cx| {
                if event.drag(cx).0 != index {
                    return;
                }
                let at = pan_position(
                    f32::from(event.event.position.x),
                    f32::from(event.bounds.origin.x),
                    f32::from(event.bounds.size.width),
                );
                panel.drag_trim(index, at, false, cx);
            }),
        )
        .on_click(cx.listener(move |panel, event: &ClickEvent, _, cx| {
            if event.click_count() >= 2 {
                panel.reset_trim(index, cx);
            }
        }))
        .on_key_down(cx.listener(move |panel, event: &KeyDownEvent, _, cx| {
            let modifiers = event.keystroke.modifiers;
            if modifiers.control || modifiers.alt || modifiers.platform {
                return;
            }
            if panel.trim_key(index, &event.keystroke.key, event.is_held, cx) {
                cx.stop_propagation();
            }
        }));
    line.child(reachable(
        control,
        &row.focus.trim,
        keyboard,
        palette,
        window,
    ))
    .child(
        div()
            .flex_none()
            .w(px(TRIM_READOUT))
            .text_right()
            .text_size(px(font_size::CAPTION))
            .line_height(px(line_height::CAPTION))
            .text_color(palette.text_muted)
            .child(row.texts.trim.clone()),
    )
}

/// A small square button of a strip: the smallest hit target.
pub(super) fn small_button(
    id: (&'static str, usize),
    selected: bool,
    palette: &Palette,
) -> Stateful<Div> {
    ghost_button(id, selected, false, palette)
        .w(px(control::SM))
        .h(px(control::SM))
        .px(px(0.0))
        .text_size(px(font_size::CAPTION))
        .line_height(px(line_height::CAPTION))
}

/// A key of a strip: a [`small_button`] whose edge shows it can be
/// pressed, lit when `on`.
pub(super) fn key_button(id: (&'static str, usize), on: bool, palette: &Palette) -> Stateful<Div> {
    let key = small_button(id, on, palette);
    if on {
        key.bg(palette.selected)
    } else {
        key.bg(palette.well).border_color(palette.control_border)
    }
}

/// The effects button of strip `index`, beside its name: as high as a
/// line of text, so that it takes nothing from the fader. `open` says
/// whether the strip's effects editor is open.
fn effects_button(
    index: usize,
    row: &StripRow,
    open: bool,
    keyboard: bool,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, MixerPanel>,
) -> Stateful<Div> {
    let button = ghost_button(("mixer-effects", index), open, false, palette)
        .flex_none()
        .h(px(line_height::CAPTION))
        .px(px(4.0))
        .text_size(px(font_size::CAPTION))
        .line_height(px(line_height::CAPTION))
        .debug_selector(move || format!("mixer-effects-{index}"))
        .role(Role::Button)
        .aria_label(row.texts.effects.clone())
        .aria_expanded(open)
        .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
            panel.toggle_effects(index, cx);
        }))
        .child("FX");
    reachable(
        keep_focus(button),
        &row.focus.effects,
        keyboard,
        palette,
        window,
    )
}

/// The clipping indicator of strip `index`, which a press puts out.
fn clip_button(
    index: usize,
    row: &StripRow,
    keyboard: bool,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, MixerPanel>,
) -> Stateful<Div> {
    let clipped = row.shown.clipped;
    let clip = key_button(("mixer-clip", index), false, palette)
        .debug_selector(move || format!("mixer-clip-{index}"))
        .role(Role::Button)
        .aria_label(row.texts.clip.clone())
        .aria_toggled(if clipped {
            Toggled::True
        } else {
            Toggled::False
        })
        .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
            panel.clear_clip(index, cx);
        }))
        .child(
            div()
                .size(px(8.0))
                .rounded_full()
                .bg(if clipped {
                    palette.shared.meter_clip
                } else {
                    palette.well
                })
                .border_1()
                .border_color(palette.control_border),
        );
    reachable(keep_focus(clip), &row.focus.clip, keyboard, palette, window)
}

/// The readout (with `readout`) and the four keys of strip `index`, in a column beside its
/// fader. A source has its listening switch, with its menu while it is
/// open (`menu`); a bus or a track says whether it is heard.
#[allow(clippy::too_many_arguments)]
fn controls(
    index: usize,
    row: &StripRow,
    blocked: bool,
    menu: Option<Div>,
    readout: bool,
    keyboard: bool,
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, MixerPanel>,
) -> Div {
    let toggled = |on: bool| {
        if on {
            Toggled::True
        } else {
            Toggled::False
        }
    };
    let mute = key_button(("mixer-mute", index), row.strip.muted, palette)
        .debug_selector(move || format!("mixer-mute-{index}"))
        .role(Role::Button)
        .aria_label(row.texts.mute.clone())
        .aria_toggled(toggled(row.strip.muted))
        .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
            panel.toggle_mute(index, cx);
        }))
        .child("M");
    let solo = key_button(("mixer-solo", index), row.strip.solo, palette)
        .debug_selector(move || format!("mixer-solo-{index}"))
        .role(Role::Button)
        .aria_label(row.texts.solo.clone())
        .aria_toggled(toggled(row.strip.solo))
        .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
            panel.toggle_solo(index, cx);
        }))
        .child("S");
    let listen = if row.monitor.is_some() {
        monitor::switch(index, row, blocked, menu, keyboard, palette, window, cx)
    } else {
        super::routes::badge(index, &row.routes, palette)
    };
    let line = || div().flex().flex_none().gap(px(COLUMN - 2.0 * control::SM));
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(COLUMN))
        .gap(px(LINE_GAP))
        .children(readout.then(|| {
            div()
                .flex_none()
                .text_center()
                .text_size(px(font_size::CAPTION))
                .line_height(px(line_height::CAPTION))
                .text_color(palette.text_muted)
                .child(row.texts.gain.clone())
        }))
        .child(
            line()
                .child(reachable(
                    keep_focus(mute),
                    &row.focus.mute,
                    keyboard,
                    palette,
                    window,
                ))
                .child(reachable(
                    keep_focus(solo),
                    &row.focus.solo,
                    keyboard,
                    palette,
                    window,
                )),
        )
        .child(
            line()
                .child(listen)
                .child(clip_button(index, row, keyboard, palette, window, cx)),
        )
}

/// What of the panel strip `index` shows besides its row.
#[allow(clippy::struct_excessive_bools)] // Each is a fact of the strip.
struct Around {
    /// The mixer is low.
    low: bool,
    /// There is room for the fader's readout: a low mixer gives it to the
    /// line above the strips while that one says something.
    readout: bool,
    /// Its effects editor is open.
    effects: bool,
    /// The listening device already plays it.
    blocked: bool,
    /// The menu of its headphones, when open.
    listening: Option<Div>,
    /// The menu of its device, when open.
    device: Option<Div>,
    /// Its name.
    label: super::label::LabelView,
}

/// Strip `index`: its name and its device over its meter, its fader and
/// its keys, then its trim, its pan and its sends
/// ([`super::rows::sends`]), under them or, in a low mixer, beside them.
fn strip(
    index: usize,
    row: &StripRow,
    around: Around,
    keyboard: bool,
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, MixerPanel>,
) -> Div {
    let low = around.low;
    let swatch = row.color.unwrap_or(palette.shared.accent);
    let width = if low {
        STRIP_WIDTH + spacing::XS + SIDE
    } else {
        STRIP_WIDTH
    };
    let keys = controls(
        index,
        row,
        around.blocked,
        around.listening,
        around.readout,
        keyboard,
        palette,
        window,
        cx,
    );
    let menu = around.device;
    let device = row
        .device
        .as_ref()
        .map(|line| devices::device_button(index, row, line, menu, keyboard, palette, window, cx));
    // The lines after the keys, in the order Tab follows either way.
    let after = [
        trim_row(index, row, keyboard, palette, window, cx),
        pan_row(index, row, keyboard, palette, window, cx),
    ];
    let sends = super::rows::sends::draw(index, row, keyboard, palette, window, cx);
    let name = super::label::name(
        index,
        row,
        swatch,
        around.label,
        keyboard,
        palette,
        window,
        cx,
    );
    let effects = effects_button(index, row, around.effects, keyboard, palette, window, cx);
    let line = || {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing::XS))
            .h(px(line_height::CAPTION))
    };
    let strip = div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(LINE_GAP))
        .w(px(width))
        .h_full()
        .min_h(px(0.0))
        .p(px(spacing::XS))
        .rounded(px(radius::MD))
        .bg(palette.raised)
        .border_1()
        .border_color(palette.border);
    let body = div()
        .flex()
        .flex_1()
        .min_h(px(0.0))
        .gap(px(spacing::XS))
        .child(meter(&row.shown, palette))
        .child(fader(index, row, keyboard, palette, window, cx))
        .child(keys);
    if low {
        let side = div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(SIDE))
            .gap(px(LINE_GAP))
            .children(after)
            .children(sends);
        strip
            .child(line().child(name).children(device).child(effects))
            .child(body.child(side))
    } else {
        // A strip without a device keeps the line, so that strips line up.
        strip
            .child(line().child(name).child(effects))
            .child(line().children(device))
            .child(body)
            .children(after)
            .children(sends)
    }
}

/// A layer over the strips that notes how high they are laid out, and has
/// the panel drawn again when that changes how they are drawn.
fn measure(low: bool, sends: f32, cx: &mut Context<'_, MixerPanel>) -> impl IntoElement {
    let panel = cx.entity().downgrade();
    canvas(
        move |laid_out, _, cx| {
            let now = !fits_tall(crate::tokens::design(laid_out.size.height), sends);
            if now != low {
                cx.defer(move |cx| {
                    let _ = panel.update(cx, |panel, cx| {
                        panel.low = now;
                        cx.notify();
                    });
                });
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_full()
}

impl MixerPanel {
    /// The effects editor, open: it floats over what is above the mixer,
    /// from its top left corner.
    fn floating_editor(
        &self,
        keyboard: bool,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        self.effects.as_ref().map(|editor| {
            let editor = super::draw_effects::editor(editor, keyboard, palette, window, cx);
            div().absolute().top_0().left_0().child(
                deferred(
                    anchored()
                        .anchor(Anchor::BottomLeft)
                        .offset(point(px(0.0), px(-EDITOR_OFFSET)))
                        .snap_to_window_with_margin(px(EDITOR_MARGIN))
                        .child(editor),
                )
                .with_priority(1),
            )
        })
    }
}

impl Render for MixerPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let _probe = probe::enter(probe::View::MixerPanel);
        if let Some(focus) = self.pending_focus.take() {
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
        let palette = cx.global::<Appearance>().settings.palette();
        let language = locale::language(cx);
        if self.loaded && self.said_in != language {
            // The language changed: say the strips again in it.
            self.said_in = language;
            self.reload(cx);
            if let Some(editor) = self.effects.as_mut() {
                editor.reword();
            }
        }
        let keyboard = window.last_input_was_keyboard();
        let root = div()
            .relative()
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(|panel, _: &Undo, _, cx| panel.history(false, cx)))
            .on_action(cx.listener(|panel, _: &Redo, _, cx| panel.history(true, cx)))
            .size_full()
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .gap(px(spacing::XS));
        if !self.available() {
            return root.child(empty_state(
                text(Key::MixerUnavailable, language),
                service_words(&self.unavailable),
                &palette,
            ));
        }
        if self.loaded && self.strips.is_empty() {
            return root.child(empty_state(
                text(Key::MixerEmpty, language),
                text(Key::MixerEmptyDetail, language),
                &palette,
            ));
        }
        let error = self.message();
        let open = self.effects.as_ref().map(|editor| editor.node);
        let low = self.low;
        let sends = self
            .strips
            .iter()
            .map(super::rows::sends::height)
            .fold(0.0, f32::max);
        let strips: Vec<Div> = self
            .strips
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let menu = |kind, cx: &mut Context<'_, Self>| -> Option<Div> {
                    self.strip_menu_view(row, kind, &palette, window, cx)
                };
                let around = Around {
                    low,
                    readout: !low || error.is_none(),
                    effects: open == Some(row.node),
                    blocked: self.feeds_back(row.node),
                    listening: menu(MenuKind::Listening, cx),
                    device: menu(MenuKind::Device, cx),
                    label: self.label_view(row),
                };
                strip(index, row, around, keyboard, &palette, window, cx)
            })
            .collect();
        let editor = self.floating_editor(keyboard, &palette, window, cx);
        root.children(error.map(|error| {
            div()
                .id("mixer-error")
                .flex_none()
                .truncate()
                .text_size(px(font_size::CAPTION))
                .text_color(palette.error_text)
                .role(Role::Alert)
                .child(error)
        }))
        .child(
            div()
                .relative()
                .flex()
                .flex_1()
                .min_h(px(0.0))
                .child(measure(low, sends, cx))
                .child(
                    div()
                        .id("mixer-strips")
                        .flex()
                        .flex_1()
                        .min_w(px(0.0))
                        .min_h(px(0.0))
                        .gap(px(spacing::S))
                        .overflow_x_scroll()
                        .children(strips),
                ),
        )
        .children(editor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_travel_runs_from_the_bottom_to_the_top_inside_half_a_thumb() {
        // A 112 px travel at y = 100: the thumb's centre runs from 106 to
        // 206.
        assert!((travel_position(206.0, 100.0, 112.0) - 0.0).abs() < 1e-6);
        assert!((travel_position(106.0, 100.0, 112.0) - 1.0).abs() < 1e-6);
        assert!((travel_position(156.0, 100.0, 112.0) - 0.5).abs() < 1e-6);
        assert!((travel_position(400.0, 100.0, 112.0)).abs() < 1e-6);
        assert!((travel_position(0.0, 100.0, 112.0) - 1.0).abs() < 1e-6);
        assert!((travel_position(150.0, 100.0, 8.0)).abs() < 1e-6);
    }

    #[test]
    fn strips_are_tall_only_where_every_line_has_room() {
        assert!((TALL - 146.0).abs() < 1e-6, "{TALL}");
        assert!(fits_tall(TALL, 0.0));
        assert!(!fits_tall(TALL - 1.0, 0.0));
        assert!(!fits_tall(TALL, 16.0));
        assert!(fits_tall(TALL + 18.0, 16.0));
    }

    #[test]
    fn the_pan_runs_across_the_control_inside_half_a_knob() {
        // A 70 px control at x = 100: the knob's centre runs from 105 to
        // 165.
        assert!((pan_position(105.0, 100.0, 70.0)).abs() < 1e-6);
        assert!((pan_position(165.0, 100.0, 70.0) - 1.0).abs() < 1e-6);
        assert!((pan_position(135.0, 100.0, 70.0) - 0.5).abs() < 1e-6);
        assert!((pan_position(0.0, 100.0, 70.0)).abs() < 1e-6);
        assert!((pan_position(400.0, 100.0, 70.0) - 1.0).abs() < 1e-6);
        assert!((pan_position(101.0, 100.0, 6.0) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn the_bar_warns_from_twelve_below_full_scale_and_clips_at_it() {
        let palette = crate::theme::ThemeSettings::default().palette();
        assert_eq!(bar_color(0, &palette), palette.shared.meter_ok);
        assert_eq!(bar_color(WARN_STEPS - 1, &palette), palette.shared.meter_ok);
        assert_eq!(bar_color(WARN_STEPS, &palette), palette.shared.meter_warn);
        assert_eq!(bar_color(CLIP_STEPS, &palette), palette.shared.meter_clip);
    }
}
