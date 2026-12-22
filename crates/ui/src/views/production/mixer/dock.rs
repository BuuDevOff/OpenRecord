//! What the mixer dock shows: the strips, or the routing as a patchbay
//! (TASK.md 6.1y, ADR-0135, ADR-0151).
//!
//! Both edit the same routing through the same service, so only one is
//! shown at a time and the one brought forward reads the routing again.
//! The patchbay is made the first time its tab is chosen; hiding it keeps
//! its viewport in the routing at once. The meters run for the one shown
//! only ([`DockTabs::sync_metering`]).

use gpui::{div, prelude::*, px, AnyElement, Context, Entity, Role, StyleRefinement};

use super::panel::MixerPanel;
use super::patchbay::PatchbayView;
use crate::components::ghost_button;
use crate::services::UiServices;
use crate::theme::Palette;
use crate::views::production::ProductionView;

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
}

impl std::fmt::Debug for DockTabs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DockTabs")
            .field("tab", &self.tab)
            .field("patchbay", &self.patchbay.is_some())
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

    /// Show `tab`. The patchbay is made the first time and reads the
    /// routing again each time it comes forward; the strips read it again
    /// when they come back. Without a routing the strips stay.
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
                let audio = cx.global::<UiServices>().audio.clone();
                let Some(routing) = audio.routing else {
                    return;
                };
                if let Some(patchbay) = &self.patchbay {
                    patchbay.update(cx, PatchbayView::reload);
                } else {
                    let levels = audio.levels;
                    self.patchbay = Some(cx.new(|cx| PatchbayView::new(routing, levels, cx)));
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

/// The dock's tabs, for its header.
pub(super) fn tabs(
    view: &ProductionView,
    palette: &Palette,
    cx: &mut Context<'_, ProductionView>,
) -> impl IntoElement {
    let shown = view.mixer_dock.tab();
    let available = DockTabs::patchbay_available(cx);
    let tab = |id: &'static str, tab: MixerTab, label: &'static str, name: &'static str| {
        let selected = shown == tab;
        let enabled = tab == MixerTab::Strips || available;
        let button = ghost_button(id, selected, !enabled, palette)
            .debug_selector(move || id.to_owned())
            .role(Role::Tab)
            .aria_selected(selected)
            .aria_label(name)
            .child(label);
        if enabled {
            button.on_click(cx.listener(move |view, _, _, cx| view.show_mixer_tab(tab, cx)))
        } else {
            button
        }
    };
    div()
        .id("mixer-tabs")
        .flex()
        .gap(px(2.0))
        .role(Role::TabList)
        .aria_label("Mixer view")
        .child(tab(
            "mixer-tab-strips",
            MixerTab::Strips,
            "Strips",
            "Mixer strips",
        ))
        .child(tab(
            "mixer-tab-patchbay",
            MixerTab::Patchbay,
            "Patchbay",
            "Routing patchbay",
        ))
}

/// What the open dock shows under its header: the strips, drawn from
/// their cache unless they changed, or the patchbay.
pub(super) fn content(view: &ProductionView) -> AnyElement {
    match (view.mixer_dock.tab(), view.mixer_dock.patchbay()) {
        (MixerTab::Patchbay, Some(patchbay)) => div()
            .w_full()
            .flex_1()
            .min_h(px(0.0))
            .child(patchbay.clone())
            .into_any_element(),
        _ => view
            .mixer
            .clone()
            .cached(StyleRefinement::default().w_full().flex_1().min_h(px(0.0)))
            .into_any_element(),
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
}
