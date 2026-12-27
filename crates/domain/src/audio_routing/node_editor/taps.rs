//! Where a link reads its source, and a copy of a link alone (ADR-0352).
//!
//! A link reads its source node at one of three points
//! ([`TapPoint`]): before its effects, between its effects and its fader,
//! or after its fader. Two nodes may be joined by one link per point, each
//! with its own gain, mute and channel map; two links reading the same
//! point would only be one link 6 dB louder, so an edit never makes them.
//!
//! A processor has no fader of its own to read before or after: a link out
//! of one reads what it is sent or what it sends.

use super::edit::{link_tap_command, EditError};
use crate::audio_routing::commands::RoutingCommand;
use crate::audio_routing::ids::ConnectionId;
use crate::audio_routing::limits::MAX_CONNECTIONS;
use crate::audio_routing::model::{Connection, NodeRef, RoutingDocument, TapPoint};

/// The points a link out of `node` is given, in the order one leads to
/// the next: after the fader, before it, before the effects.
#[must_use]
pub const fn taps_of(node: NodeRef) -> &'static [TapPoint] {
    match node {
        NodeRef::Processor(_) => &[TapPoint::PostFader, TapPoint::PreEffects],
        NodeRef::Input(_) | NodeRef::Bus(_) | NodeRef::Track(_) => &[
            TapPoint::PostFader,
            TapPoint::PreFader,
            TapPoint::PreEffects,
        ],
    }
}

/// The other link that joins the same nodes as `link` and reads the source
/// at `tap`, if there is one.
#[must_use]
pub fn twin_at(
    document: &RoutingDocument,
    link: ConnectionId,
    tap: TapPoint,
) -> Option<ConnectionId> {
    let own = document.connection(link)?;
    document
        .connections
        .iter()
        .find(|c| c.id != link && c.from == own.from && c.to == own.to && c.tap == tap)
        .map(|c| c.id)
}

/// The point `link` goes to next, after its own in the order of
/// [`taps_of`]; one that another link between the same nodes reads is
/// passed over. `None` when no other point is free.
#[must_use]
pub fn next_tap(document: &RoutingDocument, link: ConnectionId) -> Option<TapPoint> {
    let own = document.connection(link)?;
    let taps = taps_of(own.from);
    let at = taps.iter().position(|tap| *tap == own.tap);
    taps.iter()
        .cycle()
        .skip(at.map_or(0, |at| at + 1))
        .take(taps.len())
        .copied()
        .find(|tap| *tap != own.tap && twin_at(document, link, *tap).is_none())
}

/// The point a copy of `link` reads, one that no link between the same
/// nodes reads yet: before the effects of a source that has some, since
/// the untouched sound beside the processed one is what a second link is
/// for; else after the fader, then before it. `None` when every point is
/// read.
#[must_use]
pub fn copy_tap(document: &RoutingDocument, link: ConnectionId) -> Option<TapPoint> {
    let own = document.connection(link)?;
    let processed = document
        .effect_chain(own.from)
        .is_some_and(|chain| !chain.is_empty());
    processed
        .then_some(TapPoint::PreEffects)
        .into_iter()
        .chain(taps_of(own.from).iter().copied())
        .find(|tap| *tap != own.tap && twin_at(document, link, *tap).is_none())
}

/// Make `links` read their sources at `tap`, as one step; `Ok(None)` when
/// they all do. A link out of a processor is left as it is when `tap` is
/// a point it is not given ([`taps_of`]).
///
/// # Errors
///
/// [`EditError::SameTap`] when two links between the same nodes would
/// read the same point, and what [`link_tap_command`] says.
pub fn links_tap_command(
    document: &RoutingDocument,
    links: &[ConnectionId],
    tap: TapPoint,
) -> Result<Option<RoutingCommand>, EditError> {
    let mut trial = document.clone();
    let mut commands = Vec::new();
    for id in links {
        let Some(link) = trial.connection(*id) else {
            continue;
        };
        if link.tap == tap || !taps_of(link.from).contains(&tap) {
            continue;
        }
        let command = link_tap_command(&trial, *id, tap)?;
        if command.apply(&mut trial).is_ok() {
            commands.push(command);
        }
    }
    Ok((!commands.is_empty()).then_some(RoutingCommand::Batch(commands)))
}

/// Add a copy of each of `links` between the same two nodes, with its gain
/// and its mute, reading another point of the source ([`copy_tap`]); as
/// one step, `Ok(None)` when none of them exists. A copy keeps the channel
/// map unless its source has other channels at that point. Allocates the
/// copies' identifiers from `document`.
///
/// # Errors
///
/// [`EditError::EveryTapRead`] when the links between two of the nodes
/// already read every point of the source, [`EditError::TooMany`] when
/// the document has no room; nothing is added then.
pub fn duplicate_links_command(
    document: &mut RoutingDocument,
    links: &[ConnectionId],
) -> Result<Option<RoutingCommand>, EditError> {
    let mut trial = document.clone();
    let mut commands = Vec::new();
    for id in links {
        let Some(link) = trial.connection(*id).cloned() else {
            continue;
        };
        let tap = copy_tap(&trial, *id).ok_or(EditError::EveryTapRead)?;
        if trial.connections.len() >= MAX_CONNECTIONS {
            return Err(EditError::TooMany {
                what: "connections",
                limit: MAX_CONNECTIONS,
            });
        }
        let same_channels =
            trial.tap_layout(link.from, tap) == trial.tap_layout(link.from, link.tap);
        let connection = Connection {
            id: ConnectionId::from_raw(trial.allocate_id()),
            tap,
            map: link.map.clone().filter(|_| same_channels),
            ..link
        };
        let command = RoutingCommand::Connect {
            connection,
            index: None,
        };
        if command.apply(&mut trial).is_ok() {
            commands.push(command);
        }
    }
    document.raise_next_id(trial.next_id());
    Ok((!commands.is_empty()).then_some(RoutingCommand::Batch(commands)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_routing::effects::{Effect, EffectChain, EffectKind};
    use crate::audio_routing::model::{ChannelMap, ChannelRoute, ProcessorKind};
    use crate::audio_routing::validate::RoutingIssue;
    use crate::audio_routing::{default_document, validate, ChannelLayout};
    use TapPoint::{PostFader, PreEffects, PreFader};

    /// Desktop Audio into Master, and that link.
    fn document() -> (RoutingDocument, ConnectionId) {
        let document = default_document();
        let link = document.connections[0].id;
        (document, link)
    }

    fn with_effects(document: &mut RoutingDocument, link: ConnectionId) {
        let from = document.connection(link).unwrap().from;
        let chain = EffectChain::of(&[Effect::default_of(EffectKind::Reverb)]);
        document.effects.insert(from, chain);
    }

    /// Duplicate `link`; the copy.
    fn duplicate(document: &mut RoutingDocument, link: ConnectionId) -> Connection {
        let command = duplicate_links_command(document, &[link]).unwrap().unwrap();
        let before = document.clone();
        let inverse = command.apply(document).unwrap();
        validate(document).unwrap();
        let after = document.clone();
        inverse.apply(document).unwrap();
        assert_eq!(*document, before, "one undo step");
        *document = after;
        document.connections.last().unwrap().clone()
    }

    #[test]
    fn a_copy_reads_before_the_effects_and_keeps_the_rest() {
        let (mut document, link) = document();
        with_effects(&mut document, link);
        let swap = vec![ChannelRoute {
            from: 0,
            to: 1,
            gain: 0.5,
        }];
        document.connections[0].gain = 0.25;
        document.connections[0].muted = true;
        document.connections[0].map = Some(swap);
        let copy = duplicate(&mut document, link);
        assert_ne!(copy.id, link);
        assert_eq!(
            copy,
            Connection {
                id: copy.id,
                tap: PreEffects,
                ..document.connections[0].clone()
            }
        );
    }

    #[test]
    fn copies_take_the_free_points_and_then_none_is_left() {
        let (mut document, link) = document();
        assert_eq!(copy_tap(&document, link), Some(PreFader), "no effects");
        assert_eq!(duplicate(&mut document, link).tap, PreFader);
        assert_eq!(duplicate(&mut document, link).tap, PreEffects);
        assert_eq!(copy_tap(&document, link), None);
        let before = document.clone();
        assert_eq!(
            duplicate_links_command(&mut document, &[link]),
            Err(EditError::EveryTapRead)
        );
        assert_eq!(document, before);
        // A copy of the link before the effects reads after the fader.
        let (mut document, link) = self::document();
        with_effects(&mut document, link);
        document.connections[0].tap = PreEffects;
        assert_eq!(duplicate(&mut document, link).tap, PostFader);
    }

    #[test]
    fn two_links_duplicated_together_take_two_points() {
        let (mut document, link) = document();
        let copy = duplicate(&mut document, link).id;
        // Two of three points read: one more fits, two do not.
        assert_eq!(
            duplicate_links_command(&mut document, &[link, copy]),
            Err(EditError::EveryTapRead)
        );
        let into_track = document.connections[1].id;
        let both = duplicate_links_command(&mut document, &[link, into_track]).unwrap();
        both.unwrap().apply(&mut document).unwrap();
        validate(&document).unwrap();
        assert_eq!(document.connections.len(), 5);
        assert_eq!(duplicate_links_command(&mut document, &[]), Ok(None));
    }

    #[test]
    fn the_next_point_passes_over_the_one_a_twin_reads() {
        let (mut document, link) = document();
        let mut order = Vec::new();
        for _ in 0..3 {
            let tap = next_tap(&document, link).unwrap();
            order.push(tap);
            let command = links_tap_command(&document, &[link], tap).unwrap();
            command.unwrap().apply(&mut document).unwrap();
        }
        assert_eq!(order, [PreFader, PreEffects, PostFader]);
        let copy = duplicate(&mut document, link).id;
        assert_eq!(next_tap(&document, link), Some(PreEffects));
        assert_eq!(twin_at(&document, link, PreFader), Some(copy));
        assert_eq!(
            link_tap_command(&document, link, PreFader),
            Err(EditError::SameTap(copy))
        );
        assert_eq!(
            links_tap_command(&document, &[link, copy], PreEffects),
            Err(EditError::SameTap(link)),
            "the second one to move meets the first"
        );
        duplicate(&mut document, link);
        assert_eq!(next_tap(&document, link), None);
    }

    #[test]
    fn a_processor_has_no_point_before_its_fader() {
        let (mut document, _) = document();
        let mono = ProcessorKind::ChannelMap(ChannelMap {
            output: ChannelLayout::Mono,
            routes: vec![ChannelRoute {
                from: 1,
                to: 0,
                gain: 1.0,
            }],
        });
        document
            .add_processor_command("Right", ChannelLayout::Stereo, mono)
            .apply(&mut document)
            .unwrap();
        let right = NodeRef::Processor(document.processors[0].id);
        let track = NodeRef::Track(document.tracks[1].id);
        document
            .connect_command(right, track, PostFader)
            .apply(&mut document)
            .unwrap();
        let link = document.connections.last().unwrap().id;
        assert_eq!(next_tap(&document, link), Some(PreEffects));
        assert_eq!(links_tap_command(&document, &[link], PreFader), Ok(None));
        // One channel after it, two before: the map is the copy's no more.
        let from_mono = |to| ChannelRoute {
            from: 0,
            to,
            gain: 1.0,
        };
        document.connections.last_mut().unwrap().map = Some(vec![from_mono(0), from_mono(1)]);
        let copy = duplicate(&mut document, link);
        assert_eq!((copy.tap, copy.map), (PreEffects, None));
        // The other way, a map that names a channel the other point lacks
        // is refused, not lost.
        let last = document.connections.last_mut().unwrap();
        last.map = Some(vec![ChannelRoute {
            from: 1,
            to: 0,
            gain: 1.0,
        }]);
        document.connections.retain(|c| c.id != link);
        assert!(matches!(
            link_tap_command(&document, copy.id, PostFader),
            Err(EditError::Invalid(issue))
                if matches!(*issue, RoutingIssue::ChannelOutOfRange { .. })
        ));
    }
}
