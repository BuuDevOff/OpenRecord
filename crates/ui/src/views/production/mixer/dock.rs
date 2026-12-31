//! What the mixer dock shows: the strips, or the routing as a patchbay
//! (TASK.md 6.1y, ADR-0135, ADR-0151).
//!
//! Both edit the same routing through the same service, so only one is
//! shown at a time and the one brought forward reads the routing again.
//! The patchbay is made the first time its tab is chosen; hiding it keeps
//! its viewport in the routing at once. The meters run for the one shown
//! only ([`DockTabs::sync_metering`]).
//!
//! The patchbay follows the routing mode (TASK.md 6.1z, ADR-0153): it is
//! offered in Advanced mode only. In Simple mode the dock has no tabs and
//! shows the strips; a patchbay on show when the mode turns Simple gives
//! way to the strips as its tab would, its viewport kept, and comes back
//! as it was when the mode turns Advanced again and its tab is chosen.

use std::cell::Cell;
use std::sync::Arc;

use gpui::{div, prelude::*, px, AnyElement, Context, Entity, Role, StyleRefinement, Window};
use openrecord_application::ports::preferences::AudioRoutingMode;

use super::panel::MixerPanel;
use super::patchbay::PatchbayView;
use crate::components::{ghost_button, tab_stop};
use crate::locale::Key;
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::radius;
use crate::views::production::ProductionView;
use crate::views::routing_modes::{routing_mode, SessionRoutingMode};
use crate::views::screen_reader;

/// A tab of the mixer dock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(in crate::views::production) enum MixerTab {
    /// The strips, faders and meters.
    #[default]
    Strips,
    /// The routing as a node graph.
    Patchbay,
}

/// The mixer dock's tab and, once made, its patchbay.
#[derive(Default)]
pub(in crate::views::production) struct DockTabs {
    tab: MixerTab,
    patchbay: Option<Entity<PatchbayView>>,
    /// Whether Production follows the session's routing mode yet: it
    /// starts to when the dock is first drawn.
    following: Cell<bool>,
}

impl std::fmt::Debug for DockTabs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DockTabs")
            .field("tab", &self.tab)
            .field("patchbay", &self.patchbay.is_some())
            .field("following", &self.following.get())
            .finish()
    }
}

impl DockTabs {
    /// The tab shown.
    pub(in crate::views::production) fn tab(&self) -> MixerTab {
        self.tab
    }

    /// The patchbay, once its tab was chosen.
    pub(in crate::views::production) fn patchbay(&self) -> Option<&Entity<PatchbayView>> {
        self.patchbay.as_ref()
    }

    /// Whether the patchbay can be shown: there is a routing to draw.
    pub(in crate::views::production) fn patchbay_available(cx: &gpui::App) -> bool {
        cx.global::<UiServices>().audio.routing.is_some()
    }

    /// Whether the patchbay is offered: the routing is edited in Advanced
    /// mode.
    pub(in crate::views::production) fn patchbay_offered(cx: &gpui::App) -> bool {
        routing_mode(cx) == AudioRoutingMode::Advanced
    }

    /// Follow the session's routing mode from now on, once.
    fn follow_mode(&self, cx: &mut Context<'_, ProductionView>) {
        if self.following.replace(true) {
            return;
        }
        cx.observe_global::<SessionRoutingMode>(ProductionView::follow_routing_mode)
            .detach();
    }

    /// Show `tab`. The patchbay is made the first time and reads the
    /// routing again each time it comes forward; the strips read it again
    /// when they come back. Without a routing, or in Simple mode, the
    /// strips stay.
    pub(in crate::views::production) fn show(
        &mut self,
        tab: MixerTab,
        strips: &Entity<MixerPanel>,
        cx: &mut Context<'_, ProductionView>,
    ) {
        if tab == self.tab {
            return;
        }
        match tab {
            MixerTab::Patchbay => {
                if !Self::patchbay_offered(cx) {
                    return;
                }
                self.follow_mode(cx);
                let audio = cx.global::<UiServices>().audio.clone();
                let Some(routing) = audio.routing else {
                    return;
                };
                if let Some(patchbay) = &self.patchbay {
                    patchbay.update(cx, PatchbayView::reload);
                } else {
                    let levels = audio.levels;
                    let services = cx.global::<UiServices>();
                    let destinations = Arc::clone(&services.destinations);
                    let recorder = Arc::clone(&services.recorder);
                    let live = Arc::clone(&services.live);
                    self.patchbay = Some(cx.new(|cx| {
                        PatchbayView::new(routing, levels, cx).with_sinks(
                            destinations,
                            recorder,
                            live,
                            cx,
                        )
                    }));
                }
            }
            MixerTab::Strips => {
                if let Some(patchbay) = &self.patchbay {
                    patchbay.update(cx, PatchbayView::flush);
                }
                strips.update(cx, MixerPanel::reload);
            }
        }
        self.tab = tab;
    }

    /// Run the meters of the tab shown while the mixer is `open`, and
    /// stop the other's.
    pub(in crate::views::production) fn sync_metering(
        &self,
        strips: &Entity<MixerPanel>,
        open: bool,
        cx: &mut Context<'_, ProductionView>,
    ) {
        let patchbay = self.tab == MixerTab::Patchbay && self.patchbay.is_some();
        strips.update(cx, |panel, cx| panel.set_metering(open && !patchbay, cx));
        if let Some(view) = &self.patchbay {
            view.update(cx, |view, cx| view.set_metering(open && patchbay, cx));
        }
    }
}

/// The dock's tabs, for its header: none in Simple mode, where the dock
/// only has its strips.
pub(super) fn tabs(
    view: &ProductionView,
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, ProductionView>,
) -> AnyElement {
    view.mixer_dock.follow_mode(cx);
    if !DockTabs::patchbay_offered(cx) {
        return div().into_any_element();
    }
    let shown = view.mixer_dock.tab();
    let available = DockTabs::patchbay_available(cx);
    let language = crate::locale::language(cx);
    let said = |key| crate::locale::text(key, language);
    let mut tab = |id: &'static str, tab: MixerTab, label: Key, name: Key| {
        let selected = shown == tab;
        let enabled = tab == MixerTab::Strips || available;
        let button = ghost_button(id, selected, !enabled, palette)
            .debug_selector(move || id.to_owned())
            .role(Role::Tab)
            .aria_selected(selected)
            .aria_label(said(name))
            .child(said(label));
        if enabled {
            let button =
                button.on_click(cx.listener(move |view, _, _, cx| view.show_mixer_tab(tab, cx)));
            tab_stop(button, id, radius::SM, palette, window, cx)
        } else {
            button
        }
    };
    let strips = tab(
        "mixer-tab-strips",
        MixerTab::Strips,
        Key::MixerTabStrips,
        Key::MixerTabStripsName,
    );
    let patchbay = tab(
        "mixer-tab-patchbay",
        MixerTab::Patchbay,
        Key::MixerTabPatchbay,
        Key::MixerTabPatchbayName,
    );
    div()
        .id("mixer-tabs")
        .flex()
        .gap(px(2.0))
        .role(Role::TabList)
        .aria_label(said(Key::MixerViewName))
        .child(strips)
        .child(patchbay)
        .into_any_element()
}

/// What the open dock shows under its header: the strips, drawn from
/// their cache unless they changed or `read`, a screen reader is
/// attached (`views/screen_reader.rs`), or the patchbay.
pub(super) fn content(view: &ProductionView, read: bool, cx: &gpui::App) -> AnyElement {
    match (view.mixer_dock.tab(), view.mixer_dock.patchbay()) {
        // The patchbay gives way in Simple mode as soon as the mode
        // changes; the strips are drawn until then.
        (MixerTab::Patchbay, Some(patchbay)) if DockTabs::patchbay_offered(cx) => div()
            .w_full()
            .flex_1()
            .min_h(px(0.0))
            .child(patchbay.clone())
            .into_any_element(),
        _ => screen_reader::cached(
            view.mixer.clone(),
            StyleRefinement::default().w_full().flex_1().min_h(px(0.0)),
            read,
        ),
    }
}

impl ProductionView {
    /// Show the mixer dock's `tab`, and run the meters of what it shows.
    pub(super) fn show_mixer_tab(&mut self, tab: MixerTab, cx: &mut Context<'_, Self>) {
        let strips = self.mixer.clone();
        self.mixer_dock.show(tab, &strips, cx);
        self.sync_metering(cx);
        cx.notify();
    }

    /// The session's routing mode changed: in Simple mode a patchbay on
    /// show gives way to the strips; in either the tabs are drawn again.
    fn follow_routing_mode(&mut self, cx: &mut Context<'_, Self>) {
        if self.mixer_dock.tab() == MixerTab::Patchbay && !DockTabs::patchbay_offered(cx) {
            self.show_mixer_tab(MixerTab::Strips, cx);
        } else {
            cx.notify();
        }
    }
}
