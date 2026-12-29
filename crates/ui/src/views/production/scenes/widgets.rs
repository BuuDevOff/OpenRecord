//! Small pieces shared by the two panels of the scenes rail.

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, BoxShadow, Context, Div, FontWeight, Hsla,
    Role, SharedString, Stateful, Toggled, Window,
};

use crate::components::{icon, status_dot, IconName, StatusTone};
use crate::theme::{Appearance, Palette};
use crate::tokens::{font_size, px, radius, spacing};

/// Height of a scene row.
pub(super) const SCENE_ROW_HEIGHT: f32 = 32.0;
/// Height of a source row: a name over a caption.
pub(super) const SOURCE_ROW_HEIGHT: f32 = 40.0;
/// Gap between rows.
pub(super) const ROW_GAP: f32 = 2.0;
/// Side of the eye and lock buttons of a source row.
pub(super) const ROW_BUTTON: f32 = 24.0;
/// Side of an icon.
pub(super) const ICON: f32 = 16.0;
/// How far the streak stops short of the top and bottom of its row.
const STREAK_INSET: f32 = 7.0;

/// A 2 px vertical streak of violet light along the left edge of a
/// selected row, brightest at its centre, as in the Settings rail.
pub(super) fn streak(row_height: f32, palette: &Palette) -> Div {
    let core = palette.shared.accent_hover;
    let faded = Hsla { a: 0.0, ..core };
    let half = |from: Hsla, to: Hsla| {
        div().flex_1().w_full().bg(linear_gradient(
            180.0,
            linear_color_stop(from, 0.0),
            linear_color_stop(to, 1.0),
        ))
    };
    // The streak keeps the Settings proportions on taller rows.
    let inset = (STREAK_INSET * row_height / SCENE_ROW_HEIGHT).round();
    div()
        .absolute()
        .left_0()
        .top(px(inset))
        .bottom(px(inset))
        .w(px(2.0))
        .flex()
        .flex_col()
        .shadow(vec![BoxShadow::new(px(0.0), px(0.0), palette.shared.glow)
            .blur_radius(palette.shared.glow_radius)])
        .child(half(faded, core))
        .child(half(core, faded))
}

/// A square icon button of a source row that switches a flag: the eye
/// (shown) or the lock. The caller attaches the click handler.
pub(super) fn flag_button(
    id: impl Into<gpui::ElementId>,
    icon_name: IconName,
    color: Hsla,
    label: impl Into<SharedString>,
    on: bool,
    palette: &Palette,
) -> Stateful<Div> {
    let hover = palette.raised_hover;
    div()
        .id(id)
        .role(Role::Switch)
        .aria_label(label)
        .aria_toggled(Toggled::from(on))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(ROW_BUTTON))
        .rounded(px(radius::SM))
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .child(icon(icon_name, ICON, color))
}

/// A square icon button of a source row that runs something: what its menu
/// button is. The caller attaches the click handler.
pub(super) fn row_button(
    id: impl Into<gpui::ElementId>,
    icon_name: IconName,
    label: impl Into<SharedString>,
    palette: &Palette,
) -> Stateful<Div> {
    let hover = palette.raised_hover;
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(ROW_BUTTON))
        .rounded(px(radius::SM))
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .child(icon(icon_name, ICON, palette.text_muted))
}

/// A one-line note in faint caption text.
pub(super) fn caption(text: impl Into<SharedString>, palette: &Palette) -> Div {
    div()
        .flex_none()
        .text_size(px(font_size::CAPTION))
        .line_height(px(16.0))
        .text_color(palette.text_faint)
        .child(text.into())
}

/// What a command did, after a quiet dot.
pub(super) fn told_line(text: impl Into<SharedString>, palette: &Palette) -> Stateful<Div> {
    let text = text.into();
    line_after(StatusTone::Neutral, text.clone(), palette)
        .id("scene-rail-told")
        .role(Role::Status)
        .aria_label(text)
}

/// A problem, after a red dot.
pub(super) fn error_line(text: impl Into<SharedString>, palette: &Palette) -> Div {
    line_after(StatusTone::Danger, text.into(), palette)
}

fn line_after(tone: StatusTone, text: SharedString, palette: &Palette) -> Div {
    div()
        .flex()
        .flex_none()
        .items_start()
        .gap(px(6.0))
        .text_size(px(font_size::CAPTION))
        .line_height(px(16.0))
        .text_color(palette.text_muted)
        .child(div().pt(px(5.0)).child(status_dot(tone, palette)))
        .child(div().flex_1().min_w(px(0.0)).child(text))
}

/// What follows the pointer while a row is dragged: the row's name on a
/// small slab of glass.
#[derive(Debug)]
pub(super) struct DragPreview {
    label: SharedString,
}

impl DragPreview {
    pub(super) fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
        }
    }
}

impl Render for DragPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = cx.global::<Appearance>().settings.palette();
        div()
            .flex()
            .items_center()
            .h(px(SCENE_ROW_HEIGHT))
            .max_w(px(208.0))
            .px(px(spacing::M))
            .rounded(px(radius::MD))
            .bg(palette.panel_strong)
            .border_1()
            .border_color(palette.shared.accent_edge)
            .shadow(vec![
                BoxShadow::new(px(0.0), px(8.0), palette.shared.drop).blur_radius(px(24.0))
            ])
            .text_size(px(font_size::BODY))
            .font_weight(FontWeight::MEDIUM)
            .text_color(palette.text)
            .opacity(0.92)
            .child(div().truncate().child(self.label.clone()))
    }
}
