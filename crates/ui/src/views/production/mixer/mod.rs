//! Mixer dock under the preview or at the foot of the right rail
//! (TASK.md 11.4, ADR-0041) and its strips (TASK.md 6.5, ADR-0074,
//! ADR-0110 for an input's trim and ADR-0154 for its monitoring). It
//! folds to its header bar.
//!
//! The dock is drawn by Production, with the pointer light of its other
//! panels; the strips are their own view ([`MixerPanel`]), drawn from its
//! cache unless it changed, so the meters redraw it alone. A tab of the
//! dock's header shows the routing as a patchbay instead (TASK.md 6.1y,
//! ADR-0151, [`dock`]).

mod dock;
#[cfg(test)]
mod dock_tests;
mod draw;
mod draw_effects;
mod editor;
mod effects;
mod fader;
mod label;
#[cfg(test)]
mod label_tests;
mod meter;
mod monitor;
mod pan;
mod panel;
mod patchbay;
mod preset_files;
mod routes;
mod rows;
#[cfg(test)]
mod strip_layout_tests;
#[cfg(test)]
mod tests;
mod trim;

use gpui::{div, prelude::*, px, Context, Div, Role, Stateful, Window};
use openrecord_application::ports::panel_windows::PanelKind;
use openrecord_application::ports::workspace::MixerDock;

pub(super) use self::dock::DockTabs;
pub(super) use self::draw::bind_keys;
pub(super) use self::panel::MixerPanel;
use super::actions::MIXER;
use super::hotkeys::shown_shortcut;
use super::layout::panel_header;
use super::{ProductionEvent, ProductionView};
use crate::components::{ghost_button, glass_panel, tab_stop};
use crate::locale::{self, text, Key};
use crate::theme::Palette;
use crate::tokens::radius;
use crate::views::settings::{AudioDevicesDialog, CloseDevices};

/// Render the mixer dock.
pub(super) fn render(
    view: &ProductionView,
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, ProductionView>,
) -> Div {
    let layout = view.workspace.layout();
    let collapsed = layout.collapsed.mixer;
    let language = locale::language(cx);
    let said = |key| text(key, language);
    let (dock_label, dock_name) = match layout.mixer_dock {
        MixerDock::Bottom => (said(Key::MixerDockRight), said(Key::MixerDockRightName)),
        MixerDock::Right => (said(Key::MixerDockBelow), said(Key::MixerDockBelowName)),
    };
    let dock = ghost_button("mixer-dock", false, false, palette)
        .role(Role::Button)
        .aria_label(dock_name)
        .on_click(cx.listener(|view, _, _, cx| view.toggle_mixer_dock(cx)))
        .child(dock_label);
    let fold = ghost_button("mixer-toggle", false, false, palette)
        .role(Role::Button)
        .aria_label(said(if collapsed {
            Key::MixerShowName
        } else {
            Key::MixerHideName
        }))
        .aria_expanded(!collapsed)
        .aria_keyshortcuts(shown_shortcut(cx, MIXER).aria)
        .on_click(cx.listener(|view, _, _, cx| view.toggle_mixer(cx)))
        .child(said(if collapsed {
            Key::MixerShow
        } else {
            Key::MixerHide
        }));
    let header = panel_header(said(Key::MixerTitle), palette)
        .child(dock::tabs(view, palette, window, cx))
        .child(devices_button(palette, window, cx))
        .child(tab_stop(
            dock,
            "mixer-dock",
            radius::SM,
            palette,
            window,
            cx,
        ))
        .children(view.panels.button(PanelKind::Mixer, cx))
        .child(tab_stop(
            fold,
            "mixer-toggle",
            radius::SM,
            palette,
            window,
            cx,
        ));
    let panel = glass_panel(palette)
        .children(view.light.overlay(palette))
        .flex_none()
        .child(header);
    if collapsed {
        panel
    } else {
        // Sized by the workspace; at its lowest the strips are cut rather
        // than pushing out of the panel.
        let read = window.is_a11y_active();
        panel
            .min_h(px(0.0))
            .overflow_hidden()
            .child(dock::content(view, read, cx))
    }
}

/// The button that opens the audio devices: what comes in, what is heard
/// and where the mix goes (ADR-0361), in both routing modes.
fn devices_button(
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, ProductionView>,
) -> Stateful<Div> {
    let language = locale::language(cx);
    let button = ghost_button("mixer-devices", false, false, palette)
        .debug_selector(|| "mixer-devices".to_owned())
        .role(Role::Button)
        .aria_label(text(Key::MixerDevicesName, language))
        .on_click(cx.listener(|view, _, _, cx| view.open_devices(cx)))
        .child(text(Key::MixerDevices, language));
    tab_stop(button, "mixer-devices", radius::SM, palette, window, cx)
}

impl ProductionView {
    /// Show the audio devices over the tab, in the main window.
    pub(in crate::views) fn open_devices(&mut self, cx: &mut Context<'_, Self>) {
        if self.devices.is_some() {
            return;
        }
        let dialog = cx.new(AudioDevicesDialog::new);
        cx.subscribe(&dialog, |view, _, _: &CloseDevices, cx| {
            // The focus goes back to the tab as it is drawn without it.
            view.devices = None;
            view.request_redraw(cx);
        })
        .detach();
        self.devices = Some(dialog);
        cx.emit(ProductionEvent::ShowProduction);
        self.request_redraw(cx);
    }
}

/// Render the mixer in a window of its own (ADR-0315): the tabs, then the
/// strips or the patchbay, open whatever the dock's folding is.
pub(super) fn render_alone(
    view: &ProductionView,
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, ProductionView>,
) -> Div {
    let read = window.is_a11y_active();
    glass_panel(palette)
        .overflow_hidden()
        .child(
            div()
                .flex()
                .flex_none()
                .child(div().flex_1().child(dock::tabs(view, palette, window, cx)))
                .child(devices_button(palette, window, cx)),
        )
        .child(dock::content(view, read, cx))
}
