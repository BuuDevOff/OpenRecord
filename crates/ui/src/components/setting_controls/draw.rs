//! How the settings are drawn: a caption, then its control under it; a
//! switch stands beside its caption.

use gpui::{
    canvas, div, prelude::*, relative, ClickEvent, Context, Div, DragMoveEvent, Hsla, KeyDownEvent,
    KeyUpEvent, MouseButton, MouseDownEvent, MouseUpEvent, Render, Role, SharedString, Stateful,
    Window,
};

use super::super::focus_ring::focus_ring;
use super::super::ghost_button::ghost_button;
use super::super::select::{choice, select};
use super::super::toggle::{toggle, SWITCH_RADIUS};
use super::super::OnChange;
use super::color::ColorPart;
use super::{
    part_name, NumberRange, Part, SettingChoice, SettingControl, SettingControls, SettingEvent,
    SettingRow,
};
use crate::locale::{say, Key};
use crate::theme::{Appearance, Palette};
use crate::tokens::{control, font_size, line_height, px, radius, spacing};

/// Height of a slider: what the pointer takes.
const SLIDER: f32 = control::SM;
/// Diameter of its knob.
const KNOB: f32 = 12.0;
/// Thickness of its rail.
const RAIL: f32 = 4.0;
/// Width of the field of a number, and of a color.
const NUMBER_FIELD: f32 = 92.0;
const COLOR_FIELD: f32 = 128.0;
/// Width of the names of a color's sliders, and of their values.
const PART_NAME: f32 = 76.0;
const PART_VALUE: f32 = 32.0;
/// The color shown in the button that opens its sliders.
const SWATCH: (f32, f32) = (28.0, 16.0);
/// About the widest options stand side by side, in the narrowest panel.
const SIDE_BY_SIDE: f32 = 280.0;

/// The slider a drag started on.
#[derive(Clone)]
struct Dragged(super::Place);

/// What a drag shows under the pointer: nothing, the knob moves.
struct NoPreview;

impl Render for NoPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        gpui::Empty
    }
}

/// Where `x` falls on a slider that starts at `left` and is `width` wide.
fn position_at(x: f32, left: f32, width: f32) -> f64 {
    let knob = f32::from(px(KNOB));
    let span = (width - knob).max(1.0);
    f64::from(((x - left - knob / 2.0) / span).clamp(0.0, 1.0))
}

fn caption(text: SharedString, color: Hsla) -> Div {
    div()
        .min_w_0()
        .text_size(px(font_size::CAPTION))
        .line_height(px(line_height::CAPTION))
        .text_color(color)
        .child(text)
}

/// Whether `options` are few and short enough to stand side by side.
fn side_by_side(options: &[SettingChoice]) -> bool {
    let characters: usize = options.iter().map(|one| one.label.chars().count()).sum();
    let count = u16::try_from(options.len()).unwrap_or(u16::MAX);
    let characters = u16::try_from(characters).unwrap_or(u16::MAX);
    count <= 4 && f32::from(characters) * 7.5 + f32::from(count) * 30.0 <= SIDE_BY_SIDE
}

/// The rail, its lit part and the knob, at `position` from 0 to 1.
fn slider_parts(position: f64, palette: &Palette) -> Div {
    #[expect(clippy::cast_possible_truncation, reason = "from 0 to 1")]
    let position = relative(position as f32);
    let top = px((SLIDER - RAIL) / 2.0);
    let rail = div()
        .absolute()
        .left_0()
        .top(top)
        .h(px(RAIL))
        .rounded_full();
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(KNOB / 2.0))
        .right(px(KNOB / 2.0))
        .child(
            rail.right_0()
                .bg(palette.well)
                .border_1()
                .border_color(palette.control_border),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .top(top)
                .h(px(RAIL))
                .w(position)
                .rounded_full()
                .bg(palette.shared.accent),
        )
        .child(
            div()
                .absolute()
                .left(position)
                .ml(px(-KNOB / 2.0))
                .top(px((SLIDER - KNOB) / 2.0))
                .size(px(KNOB))
                .rounded_full()
                .bg(palette.raised_hover)
                .border_1()
                .border_color(palette.lit_edge),
        )
}

impl SettingControls {
    /// `element` as a stop of the keyboard, with its ring.
    fn reach(
        &mut self,
        element: Stateful<Div>,
        (key, part): (&SharedString, Part),
        corner: f32,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let focus = self.focus(key, part, cx);
        let ringed = focus.is_focused(window) && window.last_input_was_keyboard();
        element
            .relative()
            .track_focus(&focus)
            .when(ringed, |element| {
                element.child(focus_ring(corner, 1.0, palette))
            })
    }

    fn slider_element(
        &mut self,
        row: &SettingRow,
        part: Part,
        (range, value): (NumberRange, f64),
        reset: Option<f64>,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let key = &row.key;
        let place = (key.clone(), part);
        let id = SharedString::from(format!("setting-{key}-{part:?}"));
        let track = self.track(key, part);
        let pressed = std::rc::Rc::clone(&track);
        let (press, follow, keys, double) =
            (place.clone(), place.clone(), place.clone(), key.clone());
        let selector = id.clone();
        let measure = canvas(
            move |laid_out, _, _| track.set(Some(laid_out)),
            |_, (), _, _| {},
        );
        let element = div()
            .id(id)
            .debug_selector(move || selector.to_string())
            .flex_1()
            .min_w_0()
            .h(px(SLIDER))
            .rounded(px(radius::SM))
            .cursor_pointer()
            .role(Role::Slider)
            .aria_label(part_name(&row.label, part))
            .aria_value(range.text(value))
            .aria_numeric_value(value)
            .aria_min_numeric_value(range.min)
            .aria_max_numeric_value(range.max)
            .aria_numeric_value_step(range.step)
            .child(measure.absolute().size_full())
            .child(slider_parts(range.position(value), palette))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |controls, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    controls.release(cx);
                    if let Some(bounds) = pressed.get() {
                        let at = position_at(
                            event.position.x.into(),
                            bounds.origin.x.into(),
                            bounds.size.width.into(),
                        );
                        controls.slide(&press.0, press.1, range.at(at), true, cx);
                    }
                }),
            )
            .on_drag(Dragged(place), |_, _, _, cx| cx.new(|_| NoPreview))
            .on_drag_move(
                cx.listener(move |controls, event: &DragMoveEvent<Dragged>, _, cx| {
                    if event.drag(cx).0 != follow {
                        return;
                    }
                    let at = position_at(
                        event.event.position.x.into(),
                        event.bounds.origin.x.into(),
                        event.bounds.size.width.into(),
                    );
                    controls.slide(&follow.0, follow.1, range.at(at), true, cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|controls, _: &MouseUpEvent, _, cx| controls.release(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|controls, _: &MouseUpEvent, _, cx| controls.release(cx)),
            )
            .on_click(cx.listener(move |controls, event: &ClickEvent, _, cx| {
                if let Some(first) = reset.filter(|_| event.click_count() >= 2) {
                    controls.slide(&double, part, first, false, cx);
                }
            }))
            .on_key_down(cx.listener(move |controls, event: &KeyDownEvent, _, cx| {
                let stroke = &event.keystroke;
                if !stroke.modifiers.modified()
                    && controls.slide_by_key(&keys.0, keys.1, &stroke.key, event.is_held, cx)
                {
                    cx.stop_propagation();
                }
            }))
            .on_key_up(cx.listener(|controls, _: &KeyUpEvent, _, cx| controls.release(cx)));
        self.reach(element, (key, part), radius::SM, palette, window, cx)
    }

    /// The field of `key`, `width` wide or as wide as its row.
    fn field_element(&self, key: &SharedString, width: Option<f32>) -> Div {
        let input = self.fields.get(key).map(|field| field.input.clone());
        let selector = format!("setting-{key}-field");
        div()
            .debug_selector(move || selector.clone())
            .map(|field| match width {
                Some(width) => field.flex_none().w(px(width)),
                None => field.w_full(),
            })
            .children(input)
    }

    fn color_row(
        &mut self,
        row: &SettingRow,
        [red, green, blue, alpha]: [u8; 4],
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let key = row.key.clone();
        let open = self.open.contains(&key);
        let shown = gpui::rgba(u32::from_be_bytes([red, green, blue, alpha]));
        let opens = key.clone();
        let button = self
            .button(row, Part::Swatch, open, palette)
            .aria_expanded(open)
            .on_click(cx.listener(move |controls, _: &ClickEvent, _, cx| {
                controls.open_color(&opens, cx);
            }))
            .child(
                div()
                    .w(px(SWATCH.0))
                    .h(px(SWATCH.1))
                    .rounded(px(radius::SM))
                    .border_1()
                    .border_color(palette.control_border)
                    .bg(shown),
            );
        let button = self.reach(
            button,
            (&key, Part::Swatch),
            radius::SM,
            palette,
            window,
            cx,
        );
        let line = line()
            .child(button)
            .child(self.field_element(&key, Some(COLOR_FIELD)));
        let mut column = div().flex().flex_col().gap(px(spacing::XS)).child(line);
        if !open {
            return column;
        }
        for one in ColorPart::ALL {
            let part = Part::Color(one);
            let Some((range, value)) = self.slider(&key, part) else {
                continue;
            };
            let name = say(match one {
                ColorPart::Hue => Key::SettingHue,
                ColorPart::Saturation => Key::InspectorSaturation,
                ColorPart::Brightness => Key::InspectorBrightness,
                ColorPart::Opacity => Key::InspectorOpacity,
            });
            let slider = self.slider_element(row, part, (range, value), None, palette, window, cx);
            let name = caption(name.into(), palette.text_muted);
            let said = caption(range.text(value.round()).into(), palette.text);
            column = column.child(
                line_of(name.flex_none().w(px(PART_NAME)).truncate(), slider)
                    .child(said.flex_none().w(px(PART_VALUE)).text_right()),
            );
        }
        column
    }

    /// A quiet button of `row`, without what it does.
    #[expect(clippy::unused_self, reason = "read beside the other parts of a row")]
    fn button(
        &self,
        row: &SettingRow,
        part: Part,
        selected: bool,
        palette: &Palette,
    ) -> Stateful<Div> {
        let id = SharedString::from(format!("setting-{}-{part:?}", row.key));
        let selector = id.clone();
        ghost_button(id, selected, false, palette)
            .debug_selector(move || selector.to_string())
            .role(Role::Button)
            .aria_label(part_name(&row.label, part))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    }

    fn file_row(
        &mut self,
        row: &SettingRow,
        name: Option<SharedString>,
        problem: Option<SharedString>,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let key = row.key.clone();
        let chosen = name.is_some();
        let asked = key.clone();
        let choose = self
            .button(row, Part::ChooseFile, false, palette)
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                let key = asked.clone();
                cx.emit(SettingEvent::ChooseFile { key });
            }))
            .child(say(Key::SettingFileChoose));
        let choose = self.reach(
            choose,
            (&key, Part::ChooseFile),
            radius::SM,
            palette,
            window,
            cx,
        );
        let color = if chosen {
            palette.text
        } else {
            palette.text_muted
        };
        let name = name.unwrap_or_else(|| say(Key::SettingFileNone).into());
        let mut buttons = line_of(caption(name, color).flex_1().truncate(), choose);
        if chosen {
            let cleared = key.clone();
            let clear = self
                .button(row, Part::ClearFile, false, palette)
                .on_click(cx.listener(move |controls, _: &ClickEvent, _, cx| {
                    controls.set(&cleared, String::new(), false, cx);
                }))
                .child(say(Key::SettingFileClear));
            let part = (&key, Part::ClearFile);
            buttons = buttons.child(self.reach(clear, part, radius::SM, palette, window, cx));
        }
        let problem = problem.map(|problem| {
            caption(problem, palette.error_text)
                .id(SharedString::from(format!("setting-{key}-problem")))
                .role(Role::Alert)
        });
        div().flex().flex_col().child(buttons).children(problem)
    }

    fn choice_row(
        &mut self,
        row: &SettingRow,
        (options, value): (&[SettingChoice], &str),
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let focus = self.focus(&row.key, Part::Whole, cx);
        let ringed = focus.is_focused(window) && window.last_input_was_keyboard();
        let id = SharedString::from(format!("setting-{}", row.key));
        let labels: Vec<SharedString> = options.iter().map(|one| one.label.clone()).collect();
        // One that went is shown as none, not as the first.
        let chosen = options.iter().position(|one| one.value == value);
        let chosen = chosen.unwrap_or(usize::MAX);
        let (this, key) = (cx.weak_entity(), row.key.clone());
        let values: Vec<String> = options.iter().map(|one| one.value.clone()).collect();
        let pick: OnChange<usize> = std::rc::Rc::new(move |at, _, cx| {
            let Some(value) = values.get(at).cloned() else {
                return;
            };
            this.update(cx, |controls, cx| controls.set(&key, value, false, cx))
                .ok();
        });
        let made = if side_by_side(options) {
            choice(id, &labels, chosen, &focus, ringed, palette, &pick)
        } else {
            select(id, &labels, chosen, &focus, ringed, palette, &pick).filling()
        };
        let selector = format!("setting-{}-choice", row.key);
        div()
            .debug_selector(move || selector.clone())
            .child(made.aria_label(row.label.clone()))
    }

    fn row_element(
        &mut self,
        row: &SettingRow,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let label = caption(row.label.clone(), palette.text_muted);
        let key = &row.key;
        let under = match &row.control {
            SettingControl::Toggle { on } => {
                let (on, flips) = (*on, key.clone());
                let selector = format!("setting-{key}-switch");
                let switch = toggle(SharedString::from(format!("setting-{key}")), on, palette)
                    .debug_selector(move || selector.clone())
                    .aria_label(row.label.clone())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |controls, _: &ClickEvent, _, cx| {
                        controls.set(&flips, (!on).to_string(), false, cx);
                    }));
                let part = (key, Part::Whole);
                let switch = self.reach(switch, part, SWITCH_RADIUS, palette, window, cx);
                return line_of(label.flex_1(), switch);
            }
            SettingControl::Number {
                range,
                default,
                value,
            } => {
                let at = (*range, *value);
                let slider =
                    self.slider_element(row, Part::Slider, at, Some(*default), palette, window, cx);
                line()
                    .child(slider)
                    .child(self.field_element(key, Some(NUMBER_FIELD)))
            }
            SettingControl::Color { value } => self.color_row(row, *value, palette, window, cx),
            SettingControl::Choice { options, value } => {
                self.choice_row(row, (options, value), palette, window, cx)
            }
            SettingControl::Text { .. } => self.field_element(key, None),
            SettingControl::File { name, problem } => {
                self.file_row(row, name.clone(), problem.clone(), palette, window, cx)
            }
        };
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(spacing::XS))
            .child(label)
            .child(under)
    }
}

/// What stands side by side.
fn line() -> Div {
    div().flex().flex_none().items_center().gap(px(spacing::S))
}

fn line_of(first: Div, second: Stateful<Div>) -> Div {
    line().child(first).child(second)
}

impl Render for SettingControls {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        self.watch_fields(window, cx);
        let palette = cx.global::<Appearance>().settings.palette();
        let mut column = div().flex().flex_col().flex_none().gap(px(spacing::S));
        for row in self.rows.clone() {
            let place = std::rc::Rc::clone(self.places.entry(row.key.clone()).or_default());
            let measure = canvas(
                move |laid_out, _, _| place.set(Some(laid_out)),
                |_, (), _, _| {},
            );
            let element = self.row_element(&row, &palette, window, cx).relative();
            column = column.child(element.child(measure.absolute().size_full()));
        }
        column
    }
}
