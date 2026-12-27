//! A strip's routing at a glance (TASK.md 6.5, ADR-0186): how many Aux
//! buses its node sends to, and whether the monitoring bus hears it. One
//! line under the strip's buttons, no Tab stop: the sends are edited in
//! their own blocks and the patchbay (ADR-0184), the monitoring from the
//! input's button (ADR-0154).
//!
//! What the monitor hears comes from the routing service
//! ([`AudioRoutingService::heard_on_monitor`]), read from the engine's
//! plan in the same background read as the draft: the indicator lights
//! for an input monitored through its send, for whatever reaches the
//! monitoring bus through Master, and while something is soloed for the
//! soloed nodes only; it stays out for a monitored input whose send the
//! plan leaves out. A send counts when it carries sound: not muted, and
//! not from an input monitored only, whose routes the plan drops.
//!
//! The texts are built when the routing is read, never while drawing.
//!
//! [`AudioRoutingService::heard_on_monitor`]: openrecord_application::services::audio_routing::AudioRoutingService::heard_on_monitor

use std::collections::BTreeSet;

use gpui::{div, prelude::*, Div, Role, SharedString, Stateful};
use openrecord_domain::audio_routing::{MonitorMode, NodeRef, RoutingDocument};

use super::rows::StripRow;
use crate::locale::{fill, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{font_size, line_height, px};

/// Size of the monitoring dot.
const DOT: f32 = 6.0;

/// A strip's routing at a glance.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct RouteBadge {
    /// Aux buses the node's sends carry sound to.
    pub(super) sends: usize,
    /// The monitoring bus hears the node.
    pub(super) heard: bool,
    /// What the line shows of the sends: "2 aux".
    pub(super) shown: SharedString,
    /// What a screen reader says of the line.
    pub(super) spoken: SharedString,
}

impl RouteBadge {
    /// The badge of `node`, named `name` on its strip, in `document`;
    /// `heard` says whether the monitoring bus hears it. Its texts are in
    /// `language`.
    pub(super) fn of(
        document: &RoutingDocument,
        node: NodeRef,
        name: &str,
        heard: bool,
        language: Language,
    ) -> Self {
        let dropped = match node {
            NodeRef::Input(id) => document
                .input(id)
                .is_some_and(|input| input.monitor == MonitorMode::MonitorOnly),
            _ => false,
        };
        let sends = if dropped {
            0
        } else {
            // Two links may join the node to one bus (ADR-0352).
            document
                .connections
                .iter()
                .filter(|c| c.from == node && !c.muted && document.is_aux(c.to))
                .map(|c| c.to)
                .collect::<BTreeSet<_>>()
                .len()
        };
        let count = sends.to_string();
        let sent = match sends {
            0 => text(Key::RouteNoSend, language).to_owned(),
            1 => text(Key::RouteOneSend, language).to_owned(),
            _ => fill(Key::RouteSends, language, &[("count", &count)]),
        };
        let monitor = text(
            if heard {
                Key::RouteHeard
            } else {
                Key::RouteNotHeard
            },
            language,
        );
        Self {
            sends,
            heard,
            shown: fill(Key::RouteShown, language, &[("count", &count)]).into(),
            spoken: fill(
                Key::RouteSpoken,
                language,
                &[("name", name), ("sent", &sent), ("monitor", monitor)],
            )
            .into(),
        }
    }
}

/// Give every strip its badge from `document` and what the monitoring
/// bus hears (`heard`), said in `language`.
pub(super) fn show(
    strips: &mut [StripRow],
    document: &RoutingDocument,
    heard: &[NodeRef],
    language: Language,
) {
    for row in strips {
        let heard = heard.contains(&row.node);
        let badge = RouteBadge::of(document, row.node, &row.name, heard, language);
        if row.routes != badge {
            row.routes = badge;
        }
    }
}

/// The line of strip `index`: the sends' count and the monitoring dot.
pub(super) fn line(index: usize, badge: &RouteBadge, palette: &Palette) -> Stateful<Div> {
    let lit = palette.shared.accent;
    div()
        .id(("mixer-routes", index))
        .debug_selector(move || format!("mixer-routes-{index}"))
        .role(Role::Group)
        .aria_label(badge.spoken.clone())
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(px(2.0))
        .child(
            div()
                .min_w(px(0.0))
                .truncate()
                .text_size(px(font_size::CAPTION))
                .line_height(px(line_height::CAPTION))
                .text_color(if badge.sends > 0 {
                    palette.text
                } else {
                    palette.text_muted
                })
                .child(badge.shown.clone()),
        )
        .child(
            div()
                .flex_none()
                .size(px(DOT))
                .rounded_full()
                .bg(if badge.heard { lit } else { palette.well })
                .border_1()
                .border_color(if badge.heard {
                    lit
                } else {
                    palette.control_border
                }),
        )
}

#[cfg(test)]
mod tests {
    use openrecord_domain::audio_routing::{
        default_document, BusKind, ChannelLayout, InputKind, TapPoint,
    };

    use crate::locale::Language::{English, French};

    use super::*;

    /// The default routing with a microphone and two Aux buses, the
    /// microphone sending to both.
    fn document() -> (RoutingDocument, NodeRef) {
        let mut document = default_document();
        let add = document.add_input_command("Mic", InputKind::DefaultCapture);
        add.apply(&mut document).expect("an input");
        let mic = NodeRef::Input(document.inputs[1].id);
        for name in ["Reverb", "Delay"] {
            let add = document.add_bus_command(name, BusKind::Aux, ChannelLayout::Stereo);
            add.apply(&mut document).expect("a bus");
            let aux = NodeRef::Bus(document.buses.last().expect("the bus").id);
            let send = document.connect_command(mic, aux, TapPoint::PostFader);
            send.apply(&mut document).expect("a send");
        }
        (document, mic)
    }

    #[test]
    fn the_line_counts_the_sends_that_carry_sound_and_says_the_monitor() {
        let (mut document, mic) = document();
        let badge = RouteBadge::of(&document, mic, "Mic", true, English);
        assert_eq!(badge.sends, 2);
        assert_eq!(badge.shown.as_ref(), "2 aux");
        assert_eq!(
            badge.spoken.as_ref(),
            "Mic: sends to 2 Aux buses; heard on the monitor"
        );
        let badge = RouteBadge::of(&document, mic, "Mic", true, French);
        assert_eq!(
            badge.spoken.as_ref(),
            "Mic\u{a0}: envoie à 2\u{a0}bus Aux\u{a0}; entendu sur le retour"
        );
        // A muted send carries nothing.
        document.connections.last_mut().expect("a send").muted = true;
        let badge = RouteBadge::of(&document, mic, "Mic", false, English);
        assert_eq!(badge.sends, 1);
        assert_eq!(
            badge.spoken.as_ref(),
            "Mic: sends to 1 Aux bus; not heard on the monitor"
        );
        // Monitored only, the plan drops its sends.
        document.inputs[1].monitor = MonitorMode::MonitorOnly;
        let badge = RouteBadge::of(&document, mic, "Mic", true, English);
        assert_eq!(badge.sends, 0);
        assert_eq!(badge.shown.as_ref(), "0 aux");
        assert_eq!(
            badge.spoken.as_ref(),
            "Mic: no Aux send; heard on the monitor"
        );
        // Master's route into a track is not a send.
        let master = NodeRef::Bus(document.master().expect("a master").id);
        let badge = RouteBadge::of(&document, master, "Master", false, English);
        assert_eq!(badge.sends, 0);
    }
}
