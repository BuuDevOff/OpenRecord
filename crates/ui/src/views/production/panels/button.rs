//! The button of a panel's header that opens the panel in its own window.
//! A view of its own, so that a header drawn without the window, and the
//! scenes rail, which knows nothing of the workspace, can hold it.

use gpui::{
    div, prelude::*, App, Context, FocusHandle, MouseButton, Role, SharedString, WeakEntity, Window,
};
use openrecord_application::ports::panel_windows::PanelKind;

use super::{available, name, ProductionView};
use crate::components::{focus_ring, icon_button, tooltip, IconName};
use crate::locale::{self, fill, text, Key};
use crate::theme::Appearance;
use crate::tokens::radius;

/// Opens one panel in its own window.
pub(in crate::views::production) struct DetachButton {
    kind: PanelKind,
    production: WeakEntity<ProductionView>,
    focus: FocusHandle,
}

impl DetachButton {
    pub(super) fn new(
        kind: PanelKind,
        production: WeakEntity<ProductionView>,
        cx: &mut App,
    ) -> Self {
        Self {
            kind,
            production,
            focus: cx.focus_handle().tab_stop(true),
        }
    }

    /// Whether the keyboard is on the button.
    #[cfg(test)]
    pub(super) fn is_focused(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }
}

impl Render for DetachButton {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let kind = self.kind;
        let docked = self
            .production
            .upgrade()
            .is_some_and(|view| !view.read(cx).panels.is_out(kind));
        if !docked || !available(cx) {
            return div().into_any_element();
        }
        let palette = cx.global::<Appearance>().settings.palette();
        let language = locale::language(cx);
        let label: SharedString = fill(
            Key::PanelWindowOpenName,
            language,
            &[("panel", name(kind, language))],
        )
        .into();
        let selector = format!("panel-detach-{}", kind.id());
        let production = self.production.clone();
        let button = icon_button("panel-detach", IconName::Detach, false, &palette)
            .relative()
            .flex_none()
            .track_focus(&self.focus)
            .role(Role::Button)
            .aria_label(label)
            .debug_selector(move || selector.clone())
            // The press leaves the focus where it is, as the other quiet
            // buttons' does, and does not reach a rail under it.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(move |_, _, cx| {
                let _ = production.update(cx, |view, cx| view.detach_panel(kind, cx));
            });
        let button = tooltip(
            button,
            "panel-detach-tip",
            text(Key::PanelWindowOpen, language),
            &self.focus,
            &palette,
            window,
            cx,
        );
        if self.focus.is_focused(window) && window.last_input_was_keyboard() {
            button
                .child(focus_ring(radius::SM, 1.0, &palette))
                .into_any_element()
        } else {
            button.into_any_element()
        }
    }
}
