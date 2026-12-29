//! The patchbay's buttons, over the top of the graph: what the keys and
//! the menus do, in reach of someone who knows neither.

use gpui::{div, prelude::*, ClickEvent, Context, Div, FocusHandle, Role, Window};
use openrecord_domain::audio_routing::node_editor::geometry::point;
use openrecord_domain::audio_routing::node_editor::ZOOM_STEP;

use super::super::draw::{keep_focus, reachable};
use super::PatchbayView;
use crate::components::{ghost_button, icon_button, menu_fill, tooltip, IconName};
use crate::locale::{fill, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{control, px, radius, spacing};

/// Height the buttons take at the top of the graph.
pub(super) const TOOLS_HEIGHT: f32 = control::MD + 2.0 * spacing::S + 2.0;

/// Width the buttons take from the left of the graph.
pub(super) const TOOLS_WIDTH: f32 = 6.0 * control::MD + 2.0 * spacing::XL + 2.0 * spacing::S + 4.0;

/// One button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tool {
    Add,
    Find,
    Tidy,
    Fit,
    ZoomOut,
    ZoomReset,
    ZoomIn,
}

/// In the order they are drawn.
const TOOLS: [Tool; 7] = [
    Tool::Add,
    Tool::Find,
    Tool::Tidy,
    Tool::Fit,
    Tool::ZoomOut,
    Tool::ZoomReset,
    Tool::ZoomIn,
];

impl Tool {
    /// Its name for the tests.
    const fn id(self) -> &'static str {
        match self {
            Self::Add => "patchbay-tool-add",
            Self::Find => "patchbay-tool-find",
            Self::Tidy => "patchbay-tool-tidy",
            Self::Fit => "patchbay-tool-fit",
            Self::ZoomOut => "patchbay-tool-zoom-out",
            Self::ZoomReset => "patchbay-tool-zoom-reset",
            Self::ZoomIn => "patchbay-tool-zoom-in",
        }
    }

    /// Its icon; the zoom shows its value instead.
    const fn icon(self) -> Option<IconName> {
        Some(match self {
            Self::Add | Self::ZoomIn => IconName::Plus,
            Self::Find => IconName::Search,
            Self::Tidy => IconName::Tidy,
            Self::Fit => IconName::Fullscreen,
            Self::ZoomOut => IconName::Minus,
            Self::ZoomReset => return None,
        })
    }

    const fn says(self) -> Key {
        match self {
            Self::Add => Key::PatchAddTip,
            Self::Find => Key::PatchFindTip,
            Self::Tidy => Key::PatchTidyTip,
            Self::Fit => Key::PatchFitTip,
            Self::ZoomOut => Key::PatchZoomOut,
            Self::ZoomReset => Key::PatchZoomReset,
            Self::ZoomIn => Key::PatchZoomIn,
        }
    }
}

/// The Tab stops of the buttons.
pub(super) type ToolStops = [FocusHandle; TOOLS.len()];

pub(super) fn stops(cx: &gpui::App) -> ToolStops {
    std::array::from_fn(|_| cx.focus_handle().tab_stop(true))
}

impl PatchbayView {
    fn use_tool(&mut self, tool: Tool, window: &mut Window, cx: &mut Context<'_, Self>) {
        let view = self.camera().view;
        let middle = point(view.width * 0.5, view.height * 0.5);
        match tool {
            Tool::Add => {
                let at = self.centre();
                self.open_add(at, window, cx);
            }
            Tool::Find => self.open_find(window, cx),
            Tool::Tidy => self.tidy(cx),
            Tool::Fit => self.fit(cx),
            Tool::ZoomOut => self.zoom_by(1.0 / ZOOM_STEP, middle, cx),
            Tool::ZoomReset => self.zoom_by(1.0 / self.viewport.zoom, middle, cx),
            Tool::ZoomIn => self.zoom_by(ZOOM_STEP, middle, cx),
        }
    }

    pub(super) fn tools(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let keyboard = window.last_input_was_keyboard();
        let zoom = format!("{:.0}%", self.viewport.zoom * 100.0);
        let mut row = div()
            .absolute()
            .top(px(spacing::S))
            .left(px(spacing::S))
            .flex()
            .rounded(px(radius::SM))
            .bg(menu_fill(palette))
            .border_1()
            .border_color(palette.border)
            .occlude();
        for (tool, stop) in TOOLS.into_iter().zip(&self.tools) {
            let said = fill(tool.says(), language, &[("zoom", &zoom)]);
            let button = match tool.icon() {
                Some(icon) => icon_button(tool.id(), icon, false, palette),
                None => ghost_button(tool.id(), false, false, palette)
                    .w(px(spacing::XL * 2.0))
                    .px(px(0.0))
                    .justify_center()
                    .child(zoom.clone()),
            };
            let button = button
                .debug_selector(move || tool.id().to_owned())
                .role(Role::Button)
                .aria_label(said.clone())
                .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                    view.use_tool(tool, window, cx);
                }));
            let button = reachable(keep_focus(button), stop, keyboard, palette, window);
            if matches!(tool, Tool::Tidy | Tool::ZoomOut) {
                row = row.child(div().w(px(1.0)).my(px(spacing::XS)).bg(palette.border));
            }
            row = row.child(tooltip(button, tool.id(), said, stop, palette, window, cx));
        }
        row
    }

    /// The name of what the graph is, for a screen reader.
    pub(super) fn name(language: Language) -> &'static str {
        text(Key::MixerTabPatchbayName, language)
    }
}
