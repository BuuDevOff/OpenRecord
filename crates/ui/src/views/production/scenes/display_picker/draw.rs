//! How the display picker looks (ADR-0196): an opaque panel with the
//! arrangement, the picture with the area on it, the four numbers, the
//! buttons and the cursor switch.

use gpui::{
    canvas, div, img, prelude::*, ClickEvent, Div, FontWeight, Hsla, ImageSource, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Role, SharedString, Stateful,
    Toggled, Window,
};
use openrecord_application::ports::capture::PlacedDisplay;
use openrecord_domain::source::SourceRegion;

use super::model::{self, Field, Rect};
use super::{DisplayPicker, Placed, Still};
use crate::components::{button, floating_room, ghost_button, menu_fill, rim, toggle, ButtonKind};
use crate::locale::{say, say_with, service_words, Key};
use crate::theme::{Appearance, Palette};
use crate::tokens::{font_size, line_height, px, radius, spacing};

/// Width of the panel.
const PANEL_WIDTH: f32 = 360.0;
/// Width of what the panel holds.
const INNER_WIDTH: f32 = PANEL_WIDTH - 2.0 * spacing::M;
/// Height of the box the arrangement is drawn in.
const ARRANGEMENT_HEIGHT: f32 = 84.0;
/// Height of the box the picture is drawn in: a 16:9 display fills it.
const PICTURE_HEIGHT: f32 = INNER_WIDTH * 9.0 / 16.0;
/// Opacity of the shade over the part of the display left out.
const SHADE_ALPHA: f32 = 0.55;

fn caption(text: impl Into<SharedString>, color: Hsla) -> Div {
    div()
        .text_size(px(font_size::CAPTION))
        .line_height(px(line_height::CAPTION))
        .text_color(color)
        .child(text.into())
}

fn placed_at(rect: Rect) -> Div {
    div()
        .absolute()
        .left(px(rect.x))
        .top(px(rect.y))
        .w(px(rect.width))
        .h(px(rect.height))
}

impl DisplayPicker {
    fn header(palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let close = ghost_button("display-picker-close", false, false, palette)
            .role(Role::Button)
            .aria_label(say(Key::PickerCloseName))
            .child(say(Key::PickerClose))
            .on_click(cx.listener(|picker, _: &ClickEvent, _, cx| picker.close(cx)));
        div()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(font_size::TITLE))
                    .line_height(px(line_height::TITLE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.text)
                    .child(say(Key::PickerTitle)),
            )
            .child(close)
    }

    fn arrangement(&self, palette: &Palette, window: &Window, cx: &mut Context<'_, Self>) -> Div {
        let well = div()
            .id("display-arrangement")
            .relative()
            .w(px(INNER_WIDTH))
            .h(px(ARRANGEMENT_HEIGHT))
            .rounded(px(radius::SM))
            .bg(palette.well);
        let Placed::Listed(displays) = &self.placed else {
            let text = match &self.placed {
                Placed::Failed(reason) => service_words(reason),
                _ => say(Key::RailLookingForDisplays).to_owned(),
            };
            return div()
                .flex()
                .flex_col()
                .gap(px(spacing::XS))
                .child(well)
                .child(caption(text, palette.text_muted));
        };
        let chosen = self.chosen().map(|display| display.target.key.clone());
        let tiles = model::arrange(displays, INNER_WIDTH, ARRANGEMENT_HEIGHT);
        let mut well = well
            .role(Role::RadioGroup)
            .aria_label(say(Key::PickerDisplays));
        for (index, (display, rect)) in displays.iter().zip(tiles).enumerate() {
            let selected = chosen.as_deref() == Some(display.target.key.as_str());
            well = well.child(self.tile(index, display, rect, selected, palette, window, cx));
        }
        let text = match (self.chosen(), &self.current) {
            (Some(display), _) => {
                let size = display.pixel_size;
                format!(
                    "{} · {} × {}",
                    display.target.label, size.width, size.height
                )
            }
            (None, Some(current)) if current.target.is_some() => {
                say(Key::RailDisplayMissing).to_owned()
            }
            _ => say(Key::PickerChoose).to_owned(),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(spacing::XS))
            .child(well)
            .child(caption(text, palette.text_muted))
    }

    /// Display number `index` of the arrangement, drawn at `rect`.
    #[allow(clippy::too_many_arguments)] // one tile's look and its place
    fn tile(
        &self,
        index: usize,
        display: &PlacedDisplay,
        rect: Rect,
        selected: bool,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let size = display.pixel_size;
        let spoken = say_with(
            if display.primary {
                Key::PickerMainDisplay
            } else {
                Key::PickerDisplay
            },
            &[
                ("number", &(index + 1).to_string()),
                ("width", &size.width.to_string()),
                ("height", &size.height.to_string()),
            ],
        );
        let focused = self
            .tiles
            .get(index)
            .is_some_and(|focus| focus.is_focused(window));
        let border = if focused {
            palette.focus_ring
        } else if selected {
            palette.shared.accent
        } else {
            palette.control_border
        };
        let mut tile = placed_at(rect)
            .id(("display-tile", index))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(radius::SM))
            .border_2()
            .border_color(border)
            .bg(if selected {
                palette.selected
            } else {
                palette.raised
            })
            .text_size(px(font_size::CAPTION))
            .text_color(if selected {
                palette.accent_text
            } else {
                palette.text_muted
            })
            .cursor_pointer()
            .role(Role::RadioButton)
            .aria_label(spoken)
            .aria_toggled(Toggled::from(selected))
            .child((index + 1).to_string())
            .on_click(cx.listener(move |picker, _: &ClickEvent, _, cx| {
                picker.choose(index, cx);
            }));
        if let Some(focus) = self.tiles.get(index) {
            tile = tile.track_focus(focus);
        }
        #[cfg(test)]
        {
            tile = tile.debug_selector(move || format!("display-tile-{index}"));
        }
        tile
    }

    fn picture(&self, palette: &Palette, cx: &mut Context<'_, Self>) -> Option<Div> {
        let size = self.chosen()?.pixel_size;
        let (width, height) = model::fit(size, INNER_WIDTH, PICTURE_HEIGHT);
        let laid_out = std::rc::Rc::clone(&self.picture);
        let pressed = std::rc::Rc::clone(&self.picture);
        let moved = std::rc::Rc::clone(&self.picture);
        let mut picture = div()
            .id("display-picture")
            .relative()
            .w(px(width))
            .h(px(height))
            .overflow_hidden()
            .bg(palette.canvas_deep)
            .cursor_crosshair()
            .role(Role::Image)
            .aria_label(say(Key::PickerPicture))
            .child(
                canvas(
                    move |bounds, _, _| laid_out.set(Some(bounds)),
                    |_, (), _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |picker, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if let Some(bounds) = pressed.get() {
                        let at = event.position - bounds.origin;
                        picker.press(f32::from(at.x), f32::from(at.y));
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(move |picker, event: &MouseMoveEvent, _, cx| {
                if picker.drag.is_none() || event.pressed_button != Some(MouseButton::Left) {
                    return;
                }
                if let Some(bounds) = moved.get() {
                    let at = event.position - bounds.origin;
                    picker.drag_to(f32::from(at.x), f32::from(at.y), cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|picker, _: &MouseUpEvent, _, cx| picker.release(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|picker, _: &MouseUpEvent, _, cx| picker.release(cx)),
            );
        #[cfg(test)]
        {
            picture = picture.debug_selector(|| "display-picture".to_owned());
        }
        picture = match &self.still {
            Still::Shown { image, .. } => picture.child(
                img(ImageSource::Render(image.clone()))
                    .absolute()
                    .size_full(),
            ),
            Still::Loading(_) => picture.child(
                div()
                    .absolute()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(caption(say(Key::PickerTakingPicture), palette.text_faint)),
            ),
            Still::Failed { reason, .. } => picture.child(
                div()
                    .absolute()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(px(spacing::S))
                    .child(caption(service_words(reason), palette.text_faint)),
            ),
            Still::None => picture,
        };
        if let Some(region) = self.drawing().or_else(|| self.shown_region()) {
            picture = shade(picture, region, (width, height), size, palette);
        }
        Some(
            div()
                .w(px(INNER_WIDTH))
                .h(px(PICTURE_HEIGHT))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(radius::SM))
                .bg(palette.well)
                .child(picture),
        )
    }

    fn fields(&self, palette: &Palette) -> Div {
        let mut row = div().flex().gap(px(spacing::S)).w(px(INNER_WIDTH));
        for (input, field) in self.fields.iter().zip(Field::ALL) {
            row = row.child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.0))
                    .gap(px(2.0))
                    .child(caption(say(field.label()), palette.text_muted))
                    .child(input.clone()),
            );
        }
        row
    }

    fn actions(&self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let available = self.chosen().is_some();
        let mut apply = button(
            "display-picker-apply",
            say(Key::PickerKeepArea),
            ButtonKind::Primary,
            !available,
            palette,
        );
        let mut whole = button(
            "display-picker-whole",
            say(Key::PickerWhole),
            ButtonKind::Secondary,
            !available,
            palette,
        );
        if available {
            apply = apply.on_click(cx.listener(|picker, _: &ClickEvent, _, cx| {
                picker.apply_fields(cx);
            }));
            whole = whole.on_click(cx.listener(|picker, _: &ClickEvent, _, cx| {
                picker.whole_display(cx);
            }));
        }
        div()
            .flex()
            .gap(px(spacing::S))
            .child(
                apply
                    .role(Role::Button)
                    .aria_label(say(Key::PickerKeepArea)),
            )
            .child(
                whole
                    .role(Role::Button)
                    .aria_label(say(Key::PickerKeepWhole)),
            )
    }

    fn cursor(&self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let on = self.current.as_ref().is_some_and(|current| current.cursor);
        div()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(font_size::BODY))
                    .text_color(palette.text)
                    .child(say(Key::PickerCursor)),
            )
            .child(
                toggle("display-picker-cursor", on, palette)
                    .role(Role::Switch)
                    .aria_label(say(Key::PickerCursor))
                    .aria_toggled(Toggled::from(on))
                    .on_click(cx.listener(|picker, _: &ClickEvent, _, cx| {
                        picker.toggle_cursor(cx);
                    })),
            )
    }
}

/// `picture` with the part of the display outside `region` shaded and
/// the region outlined.
fn shade(
    picture: gpui::Stateful<Div>,
    region: SourceRegion,
    drawn: (f32, f32),
    display: openrecord_domain::canvas::Size,
    palette: &Palette,
) -> gpui::Stateful<Div> {
    let kept = model::on_picture(region, drawn, display);
    let dim = Hsla {
        a: SHADE_ALPHA,
        ..palette.canvas_deep
    };
    let (width, height) = drawn;
    let bands = [
        Rect {
            x: 0.0,
            y: 0.0,
            width,
            height: kept.y,
        },
        Rect {
            x: 0.0,
            y: kept.y + kept.height,
            width,
            height: (height - kept.y - kept.height).max(0.0),
        },
        Rect {
            x: 0.0,
            y: kept.y,
            width: kept.x,
            height: kept.height,
        },
        Rect {
            x: kept.x + kept.width,
            y: kept.y,
            width: (width - kept.x - kept.width).max(0.0),
            height: kept.height,
        },
    ];
    let mut picture = picture;
    for band in bands {
        if band.width > 0.0 && band.height > 0.0 {
            picture = picture.child(placed_at(band).bg(dim));
        }
    }
    picture.child(
        placed_at(kept)
            .border_2()
            .border_color(palette.shared.accent),
    )
}

impl Render for DisplayPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = cx.global::<Appearance>().settings.palette();
        let header = Self::header(&palette, cx);
        let arrangement = self.arrangement(&palette, window, cx);
        let picture = self.picture(&palette, cx);
        let fields = self.fields(&palette);
        let actions = self.actions(&palette, cx);
        let cursor = self.cursor(&palette, cx);
        let lift =
            gpui::BoxShadow::new(px(0.0), px(8.0), palette.shared.drop).blur_radius(px(24.0));
        div()
            .id("display-picker")
            .occlude()
            .track_focus(&self.focus)
            .role(Role::Dialog)
            .aria_label(say(Key::PickerTitle))
            .debug_selector(|| "display-picker".to_owned())
            .w(px(PANEL_WIDTH))
            .max_h(floating_room(window, spacing::S).height)
            .overflow_y_scroll()
            .p(px(spacing::M))
            .rounded(px(radius::MD))
            .bg(menu_fill(&palette))
            .border_1()
            .border_color(palette.border)
            .shadow(vec![rim(palette.specular), lift])
            .text_size(px(font_size::BODY))
            .on_key_down(cx.listener(|picker, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    picker.close(cx);
                }
            }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(spacing::S))
                    .child(header)
                    .child(arrangement)
                    .children(picture)
                    .child(fields)
                    .child(actions)
                    .child(cursor)
                    .children(
                        self.notice
                            .clone()
                            .map(|notice| caption(notice, palette.error_text)),
                    )
                    .child(caption(say(Key::PickerNote), palette.text_faint)),
            )
    }
}
