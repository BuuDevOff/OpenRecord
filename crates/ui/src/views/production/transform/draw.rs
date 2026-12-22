//! How the transform editor is drawn (ADR-0272).
//!
//! An opaque panel, as the source inspector is: a heading with what is
//! edited and a Close button, then one section per group of values. Every
//! control is a Tab stop with the shared focus ring, and Tab and
//! Shift+Tab go round the panel's controls in the order they are drawn.
//! The texts come from the catalog in the chosen language.

pub(super) mod scale;

use gpui::{
    div, prelude::*, ClickEvent, Context, Div, FontWeight, KeyDownEvent, KeyUpEvent, MouseButton,
    MouseDownEvent, Role, SharedString, Stateful, Toggled, Window,
};
use openrecord_domain::scene::Alignment;

use super::model::{alignment_name, fit_name, Field, Target, FITS};
use super::{
    CloseTransform, RedoTransform, Shown, Stop, TransformEditor, UndoTransform, KEY_CONTEXT,
    OVERLAY_TOP,
};
use crate::components::{focus_ring, ghost_button, menu_fill};
use crate::locale::{text, Key, Language};
use crate::theme::{Appearance, Palette};
use crate::tokens::{font_size, line_height, px, radius, spacing};
use crate::views::production::arrange::Align;

/// Width of the panel.
const WIDTH: f32 = 340.0;
/// Most the panel grows before it scrolls.
const MAX_HEIGHT: f32 = 820.0;
/// Width of a field's short label.
const LABEL: f32 = 44.0;
/// Width of a field.
const FIELD: f32 = 84.0;
/// Side of an alignment square.
const PIN: f32 = 18.0;

fn caption(text: impl Into<SharedString>, color: gpui::Hsla) -> Div {
    div()
        .flex_none()
        .text_size(px(font_size::CAPTION))
        .line_height(px(line_height::CAPTION))
        .text_color(color)
        .child(text.into())
}

/// A text button of the panel.
fn text_button(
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

/// A press on a control keeps the pointer's events to it.
fn keep_press(element: Stateful<Div>) -> Stateful<Div> {
    element.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// The name used in a button's element id for `align`.
fn align_key(align: Align) -> Key {
    match align {
        Align::Left => Key::TransformAlignLeft,
        Align::Center => Key::TransformAlignCenter,
        Align::Right => Key::TransformAlignRight,
        Align::Top => Key::TransformAlignTop,
        Align::Middle => Key::TransformAlignMiddle,
        Align::Bottom => Key::TransformAlignBottom,
    }
}

/// Where `alignment` sits among the nine, for element ids.
fn pin_index(alignment: Alignment) -> usize {
    Alignment::ALL
        .iter()
        .position(|candidate| *candidate == alignment)
        .unwrap_or_default()
}

impl TransformEditor {
    /// `element` as the Tab stop `stop`: it tracks the stop's focus, is
    /// listed in the Tab order, and shows the ring while the keyboard
    /// moved the focus there.
    fn reach(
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
        self.places.insert(stop, self.section);
        self.focus_if_pending(stop, &focus, window, cx);
        let element = element.relative().track_focus(&focus);
        if self.keyboard && focus.is_focused(window) {
            element.child(focus_ring(radius::SM, 1.0, palette))
        } else {
            element
        }
    }

    fn focus_if_pending(
        &mut self,
        stop: Stop,
        focus: &gpui::FocusHandle,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.pending_focus == Some(stop) {
            self.pending_focus = None;
            let focus = focus.clone();
            // Production takes the focus back once a control drawn for the
            // first time is drawn; this runs after it.
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
    }

    /// Move the focus to the next stop in `order`, or the previous one.
    fn cycle(&mut self, back: bool, window: &mut Window, cx: &mut Context<'_, Self>) {
        let order = std::mem::take(&mut self.order);
        let handles: Vec<gpui::FocusHandle> =
            order.iter().map(|stop| self.stop(*stop, cx)).collect();
        let now = handles.iter().position(|focus| focus.is_focused(window));
        let count = handles.len();
        if count > 0 {
            let next = match (now, back) {
                (Some(at), false) => (at + 1) % count,
                (Some(at), true) => (at + count - 1) % count,
                (None, false) => 0,
                (None, true) => count - 1,
            };
            window.focus(&handles[next], cx);
            if let Some(&place) = self.places.get(&order[next]) {
                self.scroll.scroll_to_item(place);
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

    fn on_key_up(&mut self, event: &KeyUpEvent, _: &mut Window, _: &mut Context<'_, Self>) {
        if matches!(event.keystroke.key.as_str(), "up" | "down") {
            self.end_held();
        }
    }

    fn header(
        &mut self,
        title: String,
        order: &mut Vec<Stop>,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = self.language();
        let close = text_button("transform-close", false, false, palette)
            .debug_selector(|| "transform-close".to_owned())
            .role(Role::Button)
            .aria_label(text(Key::TransformCloseName, language))
            .on_click(cx.listener(|editor, _: &ClickEvent, _, cx| editor.close(cx)))
            .child(text(Key::TransformClose, language));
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
                    .child(title),
            )
            .child(close)
    }

    /// The fields `fields` on one line under the caption `title`.
    #[allow(clippy::too_many_arguments)]
    fn field_row(
        &mut self,
        title: Key,
        fields: &[Field],
        target: &Target,
        order: &mut Vec<Stop>,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = self.language();
        let mut line = div().flex().flex_none().flex_wrap().gap(px(spacing::XS));
        for &field in fields {
            line = line.child(self.field(field, target, order, palette, window, cx));
        }
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(2.0))
            .child(caption(text(title, language), palette.text_muted))
            .child(line)
    }

    fn field(
        &mut self,
        field: Field,
        target: &Target,
        order: &mut Vec<Stop>,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = self.language();
        let Some(input) = self.inputs.get(&field).cloned() else {
            return div();
        };
        if target.editable(field) {
            order.push(Stop::Field(field));
            self.places.insert(Stop::Field(field), self.section);
            let focus = self.stop(Stop::Field(field), cx);
            self.focus_if_pending(Stop::Field(field), &focus, window, cx);
        }
        let id = field_id(field);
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
                    .child(field.label(language)),
            )
            .child(
                div()
                    .id(id)
                    .debug_selector(move || id.to_owned())
                    .flex_none()
                    .w(px(FIELD))
                    .capture_key_down(cx.listener(move |editor, event: &KeyDownEvent, _, cx| {
                        let keystroke = &event.keystroke;
                        let modifiers = keystroke.modifiers;
                        let up = match keystroke.key.as_str() {
                            "up" => true,
                            "down" => false,
                            _ => return,
                        };
                        if modifiers.control || modifiers.alt || modifiers.platform {
                            return;
                        }
                        cx.stop_propagation();
                        editor.keyboard = true;
                        editor.step(field, up, modifiers.shift, event.is_held, cx);
                    }))
                    .child(input),
            )
            .child(caption(field.unit(), palette.text_faint))
    }

    /// Nine squares, one per alignment, `current` marked; `stop` makes
    /// the Tab stop of each.
    #[allow(clippy::too_many_arguments)]
    fn pins(
        &mut self,
        prefix: &'static str,
        current: Alignment,
        enabled: bool,
        stop: fn(Alignment) -> Stop,
        order: &mut Vec<Stop>,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = self.language();
        let mut grid = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .w(px(PIN * 3.0 + 4.0))
            .gap(px(2.0));
        for alignment in Alignment::ALL {
            let index = pin_index(alignment);
            let chosen = alignment == current;
            let id = SharedString::from(format!("{prefix}-{index}"));
            let selector = id.clone();
            let element = div()
                .id(id)
                .debug_selector(move || selector.to_string())
                .role(Role::RadioButton)
                .aria_label(alignment_name(alignment, language))
                .aria_toggled(Toggled::from(chosen))
                .flex_none()
                .size(px(PIN))
                .rounded(px(radius::SM))
                .border_1()
                .border_color(if chosen {
                    palette.shared.accent_edge
                } else {
                    palette.control_border
                })
                .bg(if chosen {
                    palette.shared.accent
                } else {
                    palette.well
                });
            grid = grid.child(if enabled {
                let element = element.cursor_pointer().on_click(cx.listener(
                    move |editor, _: &ClickEvent, _, cx| editor.press(stop(alignment), cx),
                ));
                self.reach(
                    keep_press(element),
                    stop(alignment),
                    order,
                    palette,
                    window,
                    cx,
                )
            } else {
                element.opacity(0.45)
            });
        }
        grid
    }

    /// The bounds: none or a fit, then their size and the content's
    /// alignment in them.
    fn bounds_rows(
        &mut self,
        target: &Target,
        enabled: bool,
        order: &mut Vec<Stop>,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = self.language();
        let Target::One(one) = target else {
            return div();
        };
        let current = one.transform.bounds.map(|bounds| bounds.fit);
        let mut choices = div()
            .id("transform-fits")
            .flex()
            .flex_none()
            .flex_wrap()
            .gap(px(2.0))
            .role(Role::RadioGroup)
            .aria_label(text(Key::TransformBounds, language));
        for (index, fit) in FITS.into_iter().enumerate() {
            let chosen = fit == current;
            let element = text_button(("transform-fit", index), chosen, !enabled, palette)
                .debug_selector(move || format!("transform-fit-{index}"))
                .role(Role::RadioButton)
                .aria_label(fit_name(fit, language))
                .aria_toggled(Toggled::from(chosen))
                .child(fit_name(fit, language));
            choices = choices.child(if enabled {
                let element =
                    element.on_click(cx.listener(move |editor, _: &ClickEvent, _, cx| {
                        editor.press(Stop::Fit(fit), cx);
                    }));
                self.reach(
                    keep_press(element),
                    Stop::Fit(fit),
                    order,
                    palette,
                    window,
                    cx,
                )
            } else {
                element
            });
        }
        let mut rows = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(spacing::XS))
            .child(caption(
                text(Key::TransformBounds, language),
                palette.text_muted,
            ))
            .child(choices);
        if let Some(bounds) = one.transform.bounds {
            rows = rows.child(self.field_row(
                Key::TransformBoundsSize,
                &[Field::BoundsWidth, Field::BoundsHeight],
                target,
                order,
                palette,
                window,
                cx,
            ));
            let pins = self.pins(
                "transform-bounds-pin",
                bounds.align,
                enabled,
                Stop::BoundsPin,
                order,
                palette,
                window,
                cx,
            );
            rows = rows
                .child(caption(
                    text(Key::TransformBoundsAlignment, language),
                    palette.text_muted,
                ))
                .child(pins);
        }
        rows
    }

    /// The buttons that align on the canvas, or with each other.
    fn align_rows(
        &mut self,
        several: bool,
        enabled: bool,
        order: &mut Vec<Stop>,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = self.language();
        let mut row = div().flex().flex_none().flex_wrap().gap(px(2.0));
        for (index, align) in Align::ALL.into_iter().enumerate() {
            let label = text(align_key(align), language);
            let element = text_button(("transform-align", index), false, !enabled, palette)
                .debug_selector(move || format!("transform-align-{index}"))
                .role(Role::Button)
                .aria_label(label)
                .child(label);
            row = row.child(if enabled {
                let element =
                    element.on_click(cx.listener(move |editor, _: &ClickEvent, _, cx| {
                        editor.press(Stop::Align(align), cx);
                    }));
                self.reach(
                    keep_press(element),
                    Stop::Align(align),
                    order,
                    palette,
                    window,
                    cx,
                )
            } else {
                element
            });
        }
        let title = if several {
            Key::TransformAlignTogether
        } else {
            Key::TransformAlignOnCanvas
        };
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(2.0))
            .child(caption(text(title, language), palette.text_muted))
            .child(row)
    }

    fn reset(
        &mut self,
        enabled: bool,
        order: &mut Vec<Stop>,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let language = self.language();
        let element = text_button("transform-reset", false, !enabled, palette)
            .debug_selector(|| "transform-reset".to_owned())
            .role(Role::Button)
            .aria_label(text(Key::TransformResetName, language))
            .child(text(Key::TransformReset, language));
        if enabled {
            let element = element.on_click(cx.listener(|editor, _: &ClickEvent, _, cx| {
                editor.press(Stop::Reset, cx);
            }));
            self.reach(keep_press(element), Stop::Reset, order, palette, window, cx)
        } else {
            element
        }
    }

    /// `panel` with `child` as its next child: the stops drawn from now
    /// on are in the one after it.
    fn add(&mut self, panel: Stateful<Div>, child: impl IntoElement) -> Stateful<Div> {
        self.section += 1;
        panel.child(child)
    }

    /// The sections of what is shown.
    fn sections(
        &mut self,
        shown: &Shown,
        mut panel: Stateful<Div>,
        order: &mut Vec<Stop>,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let language = self.language();
        let target = &shown.target;
        let (several, movable) = match target {
            Target::One(one) => (false, !one.locked),
            Target::Several(items) => (true, items.iter().any(|placed| !placed.locked)),
        };
        let mut rows: Vec<(Key, &[Field])> = vec![
            (Key::TransformPosition, &[Field::X, Field::Y]),
            (Key::TransformSize, &[Field::Width, Field::Height]),
        ];
        if !several {
            rows.push((Key::TransformRotation, &[Field::Rotation]));
        }
        for (title, fields) in rows {
            let row = self.field_row(title, fields, target, order, palette, window, cx);
            panel = self.add(panel, row);
        }
        let mut notes = Vec::new();
        if let Target::One(one) = target {
            if !one.group {
                let pins_enabled = movable && one.placed.is_some();
                panel = self.add(
                    panel,
                    caption(text(Key::TransformAlignment, language), palette.text_muted),
                );
                let pins = self.pins(
                    "transform-pin",
                    one.transform.alignment,
                    pins_enabled,
                    Stop::Pin,
                    order,
                    palette,
                    window,
                    cx,
                );
                panel = self.add(panel, pins);
                let crop = self.field_row(
                    Key::TransformCrop,
                    &[
                        Field::CropLeft,
                        Field::CropTop,
                        Field::CropRight,
                        Field::CropBottom,
                    ],
                    target,
                    order,
                    palette,
                    window,
                    cx,
                );
                panel = self.add(panel, crop);
                let bounds = self.bounds_rows(target, pins_enabled, order, palette, window, cx);
                panel = self.add(panel, bounds);
            }
            if one.placed.is_none() {
                notes.push(Key::TransformNotShown);
            }
            if one.locked {
                notes.push(Key::TransformLockedNote);
            }
        } else if let Target::Several(items) = target {
            if items.iter().any(|placed| placed.locked) {
                notes.push(Key::TransformSomeLocked);
            }
        }
        if let Some(scaled) = &shown.scale {
            let row = self.scale_row(scaled, order, palette, window, cx);
            panel = self.add(panel, row);
        }
        for note in notes {
            panel = self.add(panel, caption(text(note, language), palette.text_muted));
        }
        let aligns = match target {
            Target::One(one) => movable && one.placed.is_some(),
            Target::Several(_) => movable,
        };
        let align = self.align_rows(several, aligns, order, palette, window, cx);
        panel = self.add(panel, align);
        let reset = self.reset(movable, order, palette, window, cx);
        self.add(panel, reset)
    }
}

/// The element id and debug selector of the field `field`.
fn field_id(field: Field) -> &'static str {
    match field {
        Field::X => "transform-x",
        Field::Y => "transform-y",
        Field::Width => "transform-width",
        Field::Height => "transform-height",
        Field::Rotation => "transform-rotation",
        Field::CropLeft => "transform-crop-left",
        Field::CropTop => "transform-crop-top",
        Field::CropRight => "transform-crop-right",
        Field::CropBottom => "transform-crop-bottom",
        Field::BoundsWidth => "transform-bounds-width",
        Field::BoundsHeight => "transform-bounds-height",
    }
}

impl Render for TransformEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        if !self.open {
            self.order.clear();
            return div().id("transform-closed");
        }
        let palette = cx.global::<Appearance>().settings.palette();
        let language: Language = self.language();
        // As high as the window leaves room for below the panel's top.
        let room = window.viewport_size().height - px(OVERLAY_TOP + spacing::L);
        let shown = self.shown.clone();
        let mut order = Vec::new();
        self.places.clear();
        self.section = 0;
        let title = shown.as_ref().map_or_else(
            || text(Key::TransformTitle, language).to_owned(),
            |shown| shown.title.clone(),
        );
        let header = self.header(title.clone(), &mut order, &palette, window, cx);
        let mut panel = div()
            .id("transform")
            .debug_selector(|| "transform".to_owned())
            .role(Role::Dialog)
            .aria_label(crate::locale::fill(
                Key::TransformDialogName,
                language,
                &[("name", &title)],
            ))
            .track_focus(&self.focus)
            .occlude()
            .flex()
            .flex_col()
            .w(px(WIDTH))
            .max_h(if room < px(MAX_HEIGHT) {
                room
            } else {
                px(MAX_HEIGHT)
            })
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
                cx.listener(|editor, _: &MouseDownEvent, _, _| editor.keyboard = false),
            )
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(|editor, _: &CloseTransform, window, cx| {
                editor.escape(window, cx);
            }))
            .on_action(cx.listener(|editor, _: &UndoTransform, _, cx| {
                editor.step_history(true, cx);
            }))
            .on_action(cx.listener(|editor, _: &RedoTransform, _, cx| {
                editor.step_history(false, cx);
            }))
            .on_key_down(cx.listener(Self::on_key))
            .on_key_up(cx.listener(Self::on_key_up))
            .child(header);
        self.section = 1;
        panel = match &shown {
            Some(shown) => self.sections(shown, panel, &mut order, &palette, window, cx),
            None => panel.child(caption(
                text(Key::TransformNothing, language),
                palette.text_muted,
            )),
        };
        // The stop asked for is not drawn (a locked item's fields, or no
        // selection): the first stop takes the focus, so the keys reach
        // the panel.
        if self.pending_focus.take().is_some() {
            if let Some(first) = order.first().copied() {
                let focus = self.stop(first, cx);
                window.defer(cx, move |window, cx| window.focus(&focus, cx));
            }
        }
        if let Some(notice) = self.notice.clone() {
            panel = panel.child(
                caption(notice, palette.error_text)
                    .id("transform-notice")
                    .debug_selector(|| "transform-notice".to_owned())
                    .role(Role::Alert),
            );
        }
        self.order = order;
        panel
    }
}
