//! Whether the user hears a bus or a track (TASK.md 6.5, ADR-0186,
//! ADR-0427): headphones on its strip, where the strip of an input has
//! its listening switch. No Tab stop: a bus is heard because of what is
//! drawn in the patch bay or soloed.
//!
//! What is heard comes from the routing service
//! ([`AudioRoutingService::heard_on_monitor`]), read from the engine's
//! plan in the same background read as the draft, so it follows whatever
//! reaches the monitoring bus and, while something is soloed, the soloed
//! nodes only.
//!
//! The text is built when the routing is read, never while drawing.
//!
//! [`AudioRoutingService::heard_on_monitor`]: openrecord_application::services::audio_routing::AudioRoutingService::heard_on_monitor

use gpui::{div, prelude::*, Div, Role, SharedString, Stateful};
use openrecord_application::services::audio_routing::is_listened;
use openrecord_domain::audio_routing::{NodeRef, RoutingDocument};

use super::rows::StripRow;
use crate::components::{icon, IconName};
use crate::locale::{fill, Key, Language};
use crate::theme::Palette;
use crate::tokens::{control, icon_size, px};

/// Whether the user hears a strip.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct RouteBadge {
    /// The monitoring bus hears the node.
    pub(super) heard: bool,
    /// What a screen reader says of it.
    pub(super) spoken: SharedString,
}

/// Give every strip its badge from what the monitoring bus hears
/// (`heard`), said in `language`, and an input's strip the state of its
/// switch in `document`.
pub(super) fn show(
    strips: &mut [StripRow],
    document: &RoutingDocument,
    heard: &[NodeRef],
    language: Language,
) {
    for row in strips {
        let heard = heard.contains(&row.node);
        if let NodeRef::Input(id) = row.node {
            if let Some(input) = document.input(id).filter(|_| !row.monitor_edits.busy()) {
                row.listened = is_listened(document, input, heard);
            }
        }
        let spoken = fill(Key::ListenHeardName, language, &[("name", &row.name)]);
        if row.routes.heard != heard || row.routes.spoken.as_ref() != spoken {
            row.routes = RouteBadge {
                heard,
                spoken: spoken.into(),
            };
        }
    }
}

/// The headphones of strip `index`, or their empty place.
pub(super) fn badge(index: usize, badge: &RouteBadge, palette: &Palette) -> Stateful<Div> {
    let place = div()
        .id(("mixer-routes", index))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(control::SM));
    if !badge.heard {
        return place;
    }
    place
        .debug_selector(move || format!("mixer-routes-{index}"))
        .role(Role::Group)
        .aria_label(badge.spoken.clone())
        .child(icon(
            IconName::Headphones,
            icon_size::MD,
            palette.accent_text,
        ))
}
