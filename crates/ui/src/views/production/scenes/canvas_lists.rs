//! The Sources panel with a list for each canvas, PC then Mobile, each
//! with its count and its own Add button, under one that adds everywhere
//! (ADR-0419).
//!
//! The two share the height of the panel: each takes what its rows need,
//! up to an even share, and what one leaves goes to the other. A list with
//! more rows than its room scrolls alone. When even two rows of each do
//! not fit, in a small window, the panel scrolls as a whole.

use gpui::{div, prelude::*, Anchor, Context, Div, FontWeight, Window};
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};

use super::menus::{add_label, canvas_name, MenuKind};
use super::widgets::{ROW_GAP, SOURCE_ROW_HEIGHT};
use super::{Removal, RenameTarget, ScenesRail};
use crate::components::{
    button_with_icon, focus_ring, ghost_button, icon, ButtonKind, IconName, GHOST_HEIGHT, RING_ROOM,
};
use crate::locale::{say, say_with, Key};
use crate::theme::Palette;
use crate::tokens::{font_size, icon_size, px, radius, spacing};
use crate::views::production::layout::header_count;

/// Border of the buttons, for their focus rings.
const BORDER: f32 = 1.0;
/// Rows a list always has room for, if it has them.
const ROWS_KEPT: usize = 2;
/// Height of the line of a list without rows.
const EMPTY_LINE: f32 = 24.0;

/// Height of a list showing `rows` rows, its header included.
fn height_of(rows: usize) -> f32 {
    #[allow(clippy::cast_precision_loss)] // at most 1,000 rows
    let shown = rows as f32;
    let list = if rows == 0 {
        EMPTY_LINE
    } else {
        shown * (SOURCE_ROW_HEIGHT + ROW_GAP) - ROW_GAP
    };
    GHOST_HEIGHT + spacing::XS + list
}

/// The outline of a canvas: wide for PC, tall for Mobile.
fn canvas_mark(canvas: StudioCanvas, palette: &Palette) -> Div {
    let (width, height) = match canvas {
        StudioCanvas::Pc => (15.0, 10.0),
        StudioCanvas::Mobile => (9.0, 14.0),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(icon_size::MD))
        .child(
            div()
                .w(px(width))
                .h(px(height))
                .rounded(px(2.0))
                .border_1()
                .border_color(palette.text_muted),
        )
}

impl ScenesRail {
    /// The button that adds to both canvases, and to the PC canvas alone
    /// where there is no other.
    pub(super) fn add_everywhere_button(
        &self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let target = CanvasTarget::Both;
        let disabled = self.active.is_none();
        let button = button_with_icon(
            "scene-rail-add-source",
            IconName::Plus,
            say(Key::RailAddEverywhere),
            ButtonKind::Primary,
            disabled,
            palette,
        )
        .w_full()
        .aria_description(if disabled {
            say(Key::RailAddSceneFirst)
        } else {
            say(Key::RailAddOnBoth)
        });
        div()
            .flex_none()
            .child(self.opens_add_menu(button, target, radius::MD, palette, cx))
    }

    /// The list of `canvas`, under its name, its count and its Add button.
    pub(super) fn canvas_section(
        &self,
        canvas: StudioCanvas,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let rows = self.rows_on(canvas).unwrap_or_default();
        let count = self.scene_on(canvas).map_or(0, |scene| {
            openrecord_domain::scene::walk(scene.items_on(canvas)).count()
        });
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing::S))
            .h(px(GHOST_HEIGHT))
            .child(canvas_mark(canvas, palette))
            .child(
                div()
                    .text_size(px(font_size::LABEL))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.text)
                    .child(canvas_name(canvas)),
            )
            .child(header_count(count.to_string(), palette))
            .child(div().flex_1())
            .child(self.add_to_canvas_button(canvas, palette, cx));
        let list = if rows.is_empty() {
            div()
                .flex_none()
                .text_size(px(font_size::CAPTION))
                .line_height(px(EMPTY_LINE))
                .text_color(palette.text_faint)
                .child(say_with(
                    Key::RailNoSourcesOn,
                    &[("canvas", canvas_name(canvas))],
                ))
                .into_any_element()
        } else {
            self.tree(canvas, &rows, palette, window, cx)
                .into_any_element()
        };
        // A field or a question in the list makes it taller than its rows.
        let capped = !self.has_guest(canvas);
        let section = div()
            .flex()
            .flex_col()
            .flex_1()
            .gap(px(spacing::XS))
            .min_h(px(height_of(rows.len().min(ROWS_KEPT))))
            .when(capped, |section| section.max_h(px(height_of(rows.len()))))
            .child(header)
            .child(list);
        #[cfg(test)]
        let section = section.debug_selector(move || match canvas {
            StudioCanvas::Pc => "sources-of-pc".to_owned(),
            StudioCanvas::Mobile => "sources-of-mobile".to_owned(),
        });
        section
    }

    /// Whether a field or a question is open in the list of `canvas`.
    fn has_guest(&self, canvas: StudioCanvas) -> bool {
        let field = self.rename.as_ref().is_some_and(|rename| {
            matches!(
                rename.target,
                RenameTarget::Item(_, item)
                    | RenameTarget::Text(_, item)
                    | RenameTarget::Page(_, item, _) if item.canvas == canvas
            )
        });
        field || matches!(self.removal, Some(Removal::Items(_, on, _)) if on == canvas)
    }

    fn add_to_canvas_button(
        &self,
        canvas: StudioCanvas,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement {
        let target = CanvasTarget::One(canvas);
        let id = match canvas {
            StudioCanvas::Pc => "scene-rail-add-to-pc",
            StudioCanvas::Mobile => "scene-rail-add-to-mobile",
        };
        let button = ghost_button(id, self.adds_to(target), false, palette)
            .border_color(palette.control_border)
            .aria_label(add_label(target))
            .child(icon(IconName::Plus, icon_size::SM, palette.text_muted))
            .child(say(Key::RailAdd));
        self.opens_add_menu(button, target, radius::SM, palette, cx)
    }

    /// Whether the menu that adds to `target` is open.
    pub(super) fn adds_to(&self, target: CanvasTarget) -> bool {
        self.menu
            .as_ref()
            .is_some_and(|open| open.kind == MenuKind::AddSource(target))
    }

    /// `button`, opening the menu that adds to `target`, or closing it; it
    /// does nothing without a scene.
    pub(super) fn opens_add_menu(
        &self,
        button: gpui::Stateful<Div>,
        target: CanvasTarget,
        corner: f32,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<Div> {
        let kind = MenuKind::AddSource(target);
        let button = button.relative().aria_expanded(self.adds_to(target));
        #[cfg(test)]
        let button = button.debug_selector(move || match target {
            CanvasTarget::Both => "scene-rail-add-source".to_owned(),
            CanvasTarget::One(StudioCanvas::Pc) => "scene-rail-add-to-pc".to_owned(),
            CanvasTarget::One(StudioCanvas::Mobile) => "scene-rail-add-to-mobile".to_owned(),
        });
        if self.active.is_none() {
            return button;
        }
        let focus = self.focus.add(target);
        let opener = focus.clone();
        let mut button = button.track_focus(focus).on_click(cx.listener(
            move |rail, event: &gpui::ClickEvent, _, cx| {
                rail.toggle_header_menu(kind, opener.clone(), event, cx);
            },
        ));
        if self.visible_focus.as_ref() == Some(focus) {
            button = button.child(focus_ring(corner, BORDER, palette));
        }
        button.children(self.element_menu(kind, Anchor::TopRight, palette, cx))
    }

    /// Both lists under the button that adds everywhere.
    pub(super) fn both_lists(
        &self,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement {
        let pc = self.canvas_section(StudioCanvas::Pc, palette, window, cx);
        let mobile = self.canvas_section(StudioCanvas::Mobile, palette, window, cx);
        let rule = div().flex_none().h(px(1.0)).w_full().bg(palette.border);
        let lists = div().id("source-lists");
        #[cfg(test)]
        let lists = lists.debug_selector(|| "source-lists".to_owned());
        lists
            .flex()
            .flex_col()
            .flex_1()
            .gap(px(spacing::S))
            .min_h(px(0.0))
            .overflow_y_scroll()
            .m(px(-RING_ROOM))
            .p(px(RING_ROOM))
            .child(self.add_everywhere_button(palette, cx))
            .child(pc)
            .child(rule)
            .child(mobile)
    }
}
