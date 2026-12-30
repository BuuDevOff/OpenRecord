//! Mixer dock under the preview or at the foot of the right rail
//! (TASK.md 11.4, ADR-0041) and its strips (TASK.md 6.5, ADR-0074,
//! ADR-0110 for an input's trim and ADR-0427 for listening to a source and
//! for the devices). It folds to its header bar, which says who is heard.
//!
//! The dock is drawn by Production, with the pointer light of its other
//! panels; the strips are their own view ([`MixerPanel`]), drawn from its
//! cache unless it changed, so the meters redraw it alone. A tab of the
//! dock's header shows the routing as a patchbay instead (TASK.md 6.1y,
//! ADR-0151, [`dock`]).

mod devices;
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
mod listen_bar;
mod meter;
mod monitor;
mod pan;
mod panel;
mod patchbay;
mod pick;
mod plugin_effects;
mod preset_files;
mod routes;
mod rows;
#[cfg(test)]
mod strip_layout_tests;
#[cfg(test)]
mod tests;
mod trim;

use gpui::{div, prelude::*, Context, Div, Role, Stateful, StyleRefinement, Window};
use openrecord_application::ports::panel_windows::PanelKind;
use openrecord_application::ports::workspace::{MixerDock, WorkspaceLayout};

pub(super) use self::dock::DockTabs;
pub(super) use self::draw::bind_keys;
pub(super) use self::listen_bar::ListenBar;
use self::listen_bar::Room;
pub(super) use self::panel::{MixerEvent, MixerPanel};
use super::actions::MIXER;
use super::hotkeys::shown_shortcut;
use super::layout::panel_header;
use super::workspace::model::arrange;
use super::{ProductionEvent, ProductionView};
use crate::components::{
    chevron, ghost_button, glass_panel, icon_button, pointer_tooltip, tab_stop, IconName,
    GHOST_HEIGHT,
};
use crate::locale::{self, text, Key};
use crate::theme::Palette;
use crate::tokens::{design, icon_size, px, radius, spacing};
use crate::views::screen_reader;
use crate::views::settings::{AudioDevicesDialog, CloseDevices};

/// The header of the mixer dock: one line of [`GHOST_HEIGHT`].
pub(super) fn header(
    view: &ProductionView,
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, ProductionView>,
) -> Div {
    let layout = view.workspace.layout();
    let collapsed = layout.collapsed.mixer;
    let language = locale::language(cx);
    let said = |key| text(key, language);
    let beside = layout.mixer_dock == MixerDock::Right;
    let (dock_icon, dock_name) = if beside {
        (IconName::Layout, said(Key::MixerDockBelowName))
    } else {
        (IconName::SidebarRight, said(Key::MixerDockRightName))
    };
    let dock = icon_button("mixer-dock", dock_icon, false, palette)
        .aria_label(dock_name)
        .on_click(cx.listener(|view, _, _, cx| view.toggle_mixer_dock(cx)));
    let dock = header_button(dock, "mixer-dock", dock_name, palette, window, cx);
    let fold_name = said(if collapsed {
        Key::MixerShowName
    } else {
        Key::MixerHideName
    });
    let fold = ghost_button("mixer-toggle", false, false, palette)
        .w(px(GHOST_HEIGHT))
        .px(px(0.0))
        .aria_label(fold_name)
        .aria_expanded(!collapsed)
        .aria_keyshortcuts(shown_shortcut(cx, MIXER).aria)
        .on_click(cx.listener(|view, _, _, cx| view.toggle_mixer(cx)))
        .child(chevron(!collapsed, icon_size::MD, palette.text_muted));
    let fold = header_button(fold, "mixer-toggle", fold_name, palette, window, cx);
    let own_line = own_line(&layout);
    let docked = view.panels.docked(layout, view.right_rail_used());
    let width = arrange(&docked, window_room(window), 0.0).stage_width;
    let room = match (beside, own_line) {
        (false, _) => room_in(width),
        (true, true) => Room::Short,
        (true, false) => Room::Icon,
    };
    view.listen_bar.update(cx, |bar, cx| bar.set_room(room, cx));
    let bar = view.listen_bar.clone();
    let tabbed = DockTabs::patchbay_offered(cx);
    let tight = !beside && width < TIGHT;
    let title = panel_header(said(Key::MixerTitle), palette);
    let header = if beside {
        title
    } else {
        // The title gives its room to who is heard.
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing::S))
            // The tabs say what the panel is as well.
            .children((!(tight && tabbed)).then(|| div().flex_none().child(title)))
    };
    // Without room for this one, the menus of who is heard and of adding a
    // source both end with it.
    let crowded = tight || (beside && tabbed);
    let devices = (!crowded).then(|| devices_button(palette, window, cx));
    header
        .child(dock::tabs(view, palette, window, cx))
        .children((!own_line).then(|| bar.clone()))
        .children(devices)
        .child(dock)
        .children(view.panels.button(PanelKind::Mixer, cx))
        .child(fold)
}

/// Whether who is heard has a line of its own under the header. The rail is
/// too narrow for it beside the rest: it has that line, or its headphones
/// alone where the mixer is low.
fn own_line(layout: &WorkspaceLayout) -> bool {
    layout.mixer_dock == MixerDock::Right
        && !layout.collapsed.mixer
        && layout.mixer >= ROOM_FOR_LINE
}

/// Render the mixer dock.
pub(super) fn render(
    view: &ProductionView,
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, ProductionView>,
) -> Div {
    let layout = view.workspace.layout();
    let read = window.is_a11y_active();
    let panel = glass_panel(palette)
        .children(view.light.overlay("mixer", palette))
        .flex_none()
        .child(screen_reader::cached(
            view.kept.mixer_header.clone(),
            StyleRefinement::default()
                .w_full()
                .h(px(GHOST_HEIGHT))
                .flex_none(),
            read,
        ))
        .children(
            own_line(&layout).then(|| div().flex().flex_none().child(view.listen_bar.clone())),
        );
    if layout.collapsed.mixer {
        panel
    } else {
        // Sized by the workspace; at its lowest the strips are cut rather
        // than pushing out of the panel.
        panel
            .min_h(px(0.0))
            .overflow_hidden()
            .child(dock::content(view, read, cx))
    }
}

/// Under this width the mixer says who is heard in the fewest words.
const WORDY: f32 = 1120.0;
/// Under this width its header keeps only what nothing else says.
const TIGHT: f32 = 800.0;

/// The room of the listening line in a mixer `width` wide, in design pixels.
fn room_in(width: f32) -> Room {
    if width < WORDY {
        Room::Short
    } else {
        Room::Wide
    }
}

/// The width of the window inside its margins, in design pixels.
fn window_room(window: &Window) -> f32 {
    design(window.viewport_size().width) - 2.0 * spacing::L
}

/// From this height on, a mixer in the rail has a line for who is heard.
const ROOM_FOR_LINE: u16 = 220;

/// A button of the header that is an icon: a Tab stop whose tooltip says
/// what it does.
fn header_button(
    button: Stateful<Div>,
    key: &'static str,
    name: &'static str,
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, ProductionView>,
) -> Stateful<Div> {
    let button = tab_stop(button, key, radius::SM, palette, window, cx);
    pointer_tooltip(button, (key, 0_usize), name, palette, window, cx)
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
    let room = room_in(window_room(window));
    view.listen_bar.update(cx, |bar, cx| bar.set_room(room, cx));
    glass_panel(palette)
        .overflow_hidden()
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(spacing::S))
                .child(dock::tabs(view, palette, window, cx))
                .child(view.listen_bar.clone())
                .child(devices_button(palette, window, cx)),
        )
        .child(dock::content(view, read, cx))
}
