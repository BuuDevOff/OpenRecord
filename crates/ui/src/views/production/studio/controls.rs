//! How the studio mode controls are drawn (ADR-0416): in the header of
//! the Preview, and in a strip under the Preview and the Program while
//! studio mode is on.
//!
//! The header holds only buttons: the stage's arrow keys move the selected
//! source, and they come before the keys of what stands in the stage. The
//! canvas choice and the settings, which take the arrow keys, are drawn by
//! the stage's host instead, beside the stage.

use std::rc::Rc;

use gpui::{
    anchored, deferred, div, point, prelude::*, Anchor, App, Context, Div, Render, Role,
    SharedString, Stateful, Toggled, Window,
};
use openrecord_domain::studio::StudioCanvas;

use super::super::actions::{CANVAS, STUDIO_MODE, SWAP, TRANSITION};
use super::super::hotkeys::shown_shortcut;
use super::super::transport::reachable;
use super::{StudioBar, TARGETS, TARGET_LABELS};
use crate::components::{
    button, ghost_button, icon, segmented, tooltip, ButtonKind, IconName, OnChange, GHOST_HEIGHT,
};
use crate::locale::{say, Key};
use crate::theme::{Appearance, Palette};
use crate::tokens::{font_size, icon_size, px, radius, spacing};

/// Least width of the lines saying what each canvas shows; narrower, they
/// take a row of their own.
const LINES_WIDTH: f32 = 180.0;
/// Space kept between the settings and the window's edges.
const WINDOW_MARGIN: f32 = 8.0;

/// How much the controls of the Preview's header write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::views::production) enum HeaderRoom {
    /// Every control has its label.
    Full,
    /// The canvases' switches are icons, the transition is named alone.
    Short,
    /// Every control is an icon.
    Tight,
}

impl HeaderRoom {
    /// The room of a header `width` design pixels wide, which holds fewer
    /// controls while studio mode is `on`.
    pub(in crate::views::production) fn of(width: f32, on: bool) -> Self {
        let (full, short) = if on { (300.0, 215.0) } else { (560.0, 360.0) };
        if width >= full {
            Self::Full
        } else if width >= short {
            Self::Short
        } else {
            Self::Tight
        }
    }
}

/// A command button of the strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Command {
    Swap,
    Transition,
}

impl Render for StudioBar {
    /// The controls in the header of the Preview.
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = cx.global::<Appearance>().settings.palette();
        let enabled = self.service.is_enabled();
        // A scene picked out of studio mode goes on air with the
        // transition too; in studio mode it stands beside Transition.
        let settings =
            (!enabled).then(|| self.settings_button(self.room, false, &palette, window, cx));
        div()
            .flex()
            .min_w(px(0.0))
            .items_center()
            .gap(px(spacing::XS))
            .debug_selector(|| "studio-bar".to_owned())
            .child(self.mode_button(enabled, &palette, window, cx))
            .children(settings)
    }
}

impl StudioBar {
    /// What stands under the Preview and the Program: the commands while
    /// studio mode is on, and what went wrong.
    pub(in crate::views::production) fn strip(
        &self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let palette = cx.global::<Appearance>().settings.palette();
        let enabled = self.service.is_enabled();
        let trouble = self.settings_trouble(&palette, cx);
        let error = self
            .error
            .as_ref()
            .filter(|_| enabled)
            .map(ToString::to_string);
        if !enabled && trouble.is_none() {
            return None;
        }
        let commands = enabled.then(|| self.commands(&palette, window, cx));
        let error = error.map(|error| {
            div()
                .id("studio-error")
                .text_size(px(font_size::CAPTION))
                .text_color(palette.error_text)
                .role(Role::Alert)
                .child(error)
        });
        Some(
            div()
                .flex()
                .flex_none()
                .flex_col()
                .gap(px(spacing::XS))
                .pt(px(spacing::S))
                .children(commands)
                .children(error)
                .children(trouble),
        )
    }

    /// The transition settings while they are open, over the canvases: by
    /// the button that opens them, wherever studio mode puts it. The
    /// parent is the top right corner of the canvases out of studio mode,
    /// the bottom right one in it.
    pub(in crate::views::production) fn settings_popover(&self, cx: &App) -> Option<Div> {
        let settings = self.settings_shown(cx)?;
        let below = !self.service.is_enabled();
        let (anchor, offset) = if below {
            (Anchor::TopRight, spacing::XS)
        } else {
            (Anchor::BottomRight, -spacing::XS)
        };
        let floating = deferred(
            anchored()
                .anchor(anchor)
                .offset(point(px(0.0), px(offset)))
                .snap_to_window_with_margin(px(WINDOW_MARGIN))
                .child(settings),
        )
        .with_priority(1);
        let corner = div().absolute().child(floating);
        Some(if below {
            // Under the header, whose last button is the projectors'.
            corner
                .top(px(spacing::M + GHOST_HEIGHT))
                .right(px(spacing::M))
        } else {
            corner.top(px(spacing::S)).right_0()
        })
    }

    /// The row of commands: the canvases, what each shows, then Swap, the
    /// transition and Transition.
    fn commands(&self, palette: &Palette, window: &mut Window, cx: &mut Context<'_, Self>) -> Div {
        let lines = StudioCanvas::ALL.map(|canvas| {
            let line: SharedString = self.canvas_line(canvas).into();
            div()
                .id((
                    "studio-canvas-line",
                    usize::from(canvas == StudioCanvas::Mobile),
                ))
                .truncate()
                .role(Role::Status)
                .aria_label(line.clone())
                .child(line)
        });
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(spacing::S))
            .debug_selector(|| "studio-commands".to_owned())
            .child(self.canvas_choice(palette, window, cx))
            .child(
                div()
                    .flex_1()
                    .min_w(px(LINES_WIDTH))
                    .px(px(spacing::XS))
                    .text_size(px(font_size::CAPTION))
                    .line_height(px(14.0))
                    .text_color(palette.text_muted)
                    .children(lines),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(spacing::S))
                    .child(self.command_button(Command::Swap, palette, window, cx))
                    .child(self.settings_button(HeaderRoom::Short, true, palette, window, cx))
                    .child(self.command_button(Command::Transition, palette, window, cx)),
            )
    }

    /// The button that turns studio mode on and off, lit while it is on.
    fn mode_button(
        &self,
        enabled: bool,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let keys = shown_shortcut(cx, STUDIO_MODE);
        let name = say(Key::PanelStudioMode);
        let color = if enabled {
            palette.accent_text
        } else {
            palette.text_muted
        };
        let mut element = ghost_button("studio-mode", enabled, false, palette)
            .role(Role::Switch)
            .aria_label(name)
            .aria_toggled(Toggled::from(enabled))
            .aria_keyshortcuts(keys.aria)
            .debug_selector(|| "studio-mode".to_owned())
            .child(icon(IconName::Layout, icon_size::SM, color));
        if self.room != HeaderRoom::Tight {
            element = element.child(div().whitespace_nowrap().child(name));
        }
        let element = reachable(element, &self.focus.mode, radius::SM, palette, window)
            .on_click(cx.listener(|bar, _, _, cx| bar.toggle_mode(cx)));
        let said = format!("{name} ({})", keys.label);
        tooltip(
            element,
            "studio-mode-tip",
            said,
            &self.focus.mode,
            palette,
            window,
            cx,
        )
    }

    fn canvas_choice(
        &self,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let labels: Vec<SharedString> = TARGET_LABELS
            .iter()
            .map(|label| SharedString::new_static(say(*label)))
            .collect();
        let selected = TARGETS
            .iter()
            .position(|target| *target == self.target)
            .unwrap_or_default();
        let bar = cx.weak_entity();
        let on_select: OnChange<usize> = Rc::new(move |index, _, cx| {
            if let Some(target) = TARGETS.get(index).copied() {
                // The bar goes away only with its view.
                let _ = bar.update(cx, |bar, cx| bar.set_target(target, cx));
            }
        });
        let ringed = self.focus.canvas.is_focused(window) && window.last_input_was_keyboard();
        segmented(
            "studio-canvas",
            &labels,
            selected,
            &self.focus.canvas,
            ringed,
            palette,
            &on_select,
        )
        .aria_label(say(Key::PanelStudioCanvases))
        .aria_keyshortcuts(shown_shortcut(cx, CANVAS).aria)
    }

    fn command_button(
        &self,
        command: Command,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let (id, label, kind, focus, shortcut) = match command {
            Command::Swap => (
                "studio-swap",
                say(Key::PanelSwap),
                ButtonKind::Secondary,
                &self.focus.swap,
                SWAP,
            ),
            Command::Transition => (
                "studio-transition",
                say(Key::PanelTransition),
                ButtonKind::Primary,
                &self.focus.transition,
                TRANSITION,
            ),
        };
        let element = button(id, label, kind, false, palette)
            .role(Role::Button)
            .aria_label(label)
            .aria_keyshortcuts(shown_shortcut(cx, shortcut).aria)
            .debug_selector(move || id.to_owned());
        reachable(element, focus, radius::MD, palette, window).on_click(cx.listener(
            move |bar, _, _, cx| match command {
                Command::Swap => bar.swap(cx),
                Command::Transition => bar.transition(cx),
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_narrow_header_writes_less_and_studio_mode_needs_less() {
        for (width, off, on) in [
            (800.0, HeaderRoom::Full, HeaderRoom::Full),
            (400.0, HeaderRoom::Short, HeaderRoom::Full),
            (250.0, HeaderRoom::Tight, HeaderRoom::Short),
            (150.0, HeaderRoom::Tight, HeaderRoom::Tight),
        ] {
            assert_eq!(HeaderRoom::of(width, false), off, "{width}");
            assert_eq!(HeaderRoom::of(width, true), on, "{width}");
        }
    }
}
