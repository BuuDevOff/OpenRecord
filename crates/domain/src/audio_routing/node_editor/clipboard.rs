//! Copy, cut, paste and duplicate.
//!
//! A [`Fragment`] is a copy of some nodes with the links between them,
//! their effect chains and their positions: plain data the editor keeps
//! while it is on its clipboard. Pasting gives every node and link a new
//! identifier, so a fragment can be pasted any number of times, into the
//! document it came from or another one. Links to nodes outside the copy
//! are left out: a pasted fragment hears nothing and feeds nothing until
//! it is connected.

use thiserror::Error;

use super::geometry::{add, is_finite, point};
use crate::audio_routing::commands::RoutingCommand;
use crate::audio_routing::effects::EffectChain;
use crate::audio_routing::ids::{BusId, ConnectionId, InputId, ProcessorId};
use crate::audio_routing::limits::{
    MAX_CONNECTIONS, MAX_EFFECT_CHAINS, MAX_INPUTS, MAX_NODES, MAX_TRACKS,
};
use crate::audio_routing::model::{
    Bus, BusKind, Connection, Input, NodeRef, Point, Processor, ProcessorKind, RoutingDocument,
    Track,
};
use crate::ids::AudioTrackId;

/// Why a fragment could not be pasted. The document is unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PasteError {
    /// The clipboard holds nothing.
    #[error("there is nothing to paste")]
    Empty,
    /// Pasting would pass a limit of the document.
    #[error("pasting would make more than {limit} {what}")]
    TooMany {
        /// What there would be too many of.
        what: &'static str,
        /// The limit.
        limit: usize,
    },
}

/// What a paste adds.
#[derive(Debug, Clone, PartialEq)]
pub struct Pasted {
    /// The command adding it, one undo step.
    pub command: RoutingCommand,
    /// The new nodes, to select them.
    pub nodes: Vec<NodeRef>,
    /// The new links.
    pub links: Vec<ConnectionId>,
}

/// Copied nodes with the links between them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Fragment {
    inputs: Vec<Input>,
    buses: Vec<Bus>,
    tracks: Vec<Track>,
    processors: Vec<Processor>,
    connections: Vec<Connection>,
    effects: Vec<(NodeRef, EffectChain)>,
    positions: Vec<(NodeRef, Point)>,
}

/// A copy of `processor` under `id`. A sidechain input keys the copy of
/// its node, if `mapping` has one: the node itself is keyed by the
/// original already.
fn pasted_processor(
    processor: &Processor,
    id: ProcessorId,
    mapping: &[(NodeRef, NodeRef)],
) -> Processor {
    let kind = match processor.kind {
        ProcessorKind::Sidechain { target } => ProcessorKind::Sidechain {
            target: target.and_then(|keyed| {
                mapping
                    .iter()
                    .find(|(old, _)| *old == keyed)
                    .map(|(_, new)| *new)
            }),
        },
        _ => processor.kind.clone(),
    };
    Processor {
        id,
        kind,
        ..processor.clone()
    }
}

impl Fragment {
    /// A copy of `nodes` of `document`, the links between them, their
    /// effect chains, and their positions as `position` gives them (the
    /// scene's, so nodes placed automatically keep where they are drawn).
    /// Unknown nodes are left out.
    #[must_use]
    pub fn copy(
        document: &RoutingDocument,
        nodes: &[NodeRef],
        position: impl Fn(NodeRef) -> Option<Point>,
    ) -> Self {
        let mut fragment = Self::default();
        let mut copied: Vec<NodeRef> = Vec::new();
        for node in nodes {
            if copied.contains(node) {
                continue;
            }
            let found = match *node {
                NodeRef::Input(id) => document.input(id).cloned().map(|i| fragment.inputs.push(i)),
                NodeRef::Bus(id) => document.bus(id).cloned().map(|b| fragment.buses.push(b)),
                NodeRef::Track(id) => document.track(id).cloned().map(|t| fragment.tracks.push(t)),
                NodeRef::Processor(id) => document
                    .processor(id)
                    .cloned()
                    .map(|p| fragment.processors.push(p)),
            };
            if found.is_none() {
                continue;
            }
            copied.push(*node);
            if let Some(chain) = document.effect_chain(*node) {
                fragment.effects.push((*node, chain.clone()));
            }
            if let Some(at) = position(*node).filter(|p| is_finite(*p)) {
                fragment.positions.push((*node, at));
            }
        }
        fragment.connections = document
            .connections
            .iter()
            .filter(|c| copied.contains(&c.from) && copied.contains(&c.to))
            .cloned()
            .collect();
        fragment
    }

    /// Whether it holds no node.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.node_count() == 0
    }

    /// The nodes it holds.
    #[must_use]
    pub fn node_count(&self) -> usize {
        self.inputs.len() + self.buses.len() + self.tracks.len() + self.processors.len()
    }

    /// The links it holds.
    #[must_use]
    pub fn link_count(&self) -> usize {
        self.connections.len()
    }

    /// The command adding a copy of the fragment to `document`, moved by
    /// `offset`, with identifiers allocated from `document`. A Master bus
    /// becomes a submix when the document already has its Master; tracks
    /// are added unrecorded, so a paste never changes what is recorded. A
    /// monitoring bus becomes the one the user hears when there is none,
    /// as after a cut. A device output plays nowhere until its device is
    /// chosen: two copies on one device would double the sound.
    // One loop per kind of thing pasted reads better than helpers split
    // by size.
    #[allow(clippy::too_many_lines)]
    pub fn paste(
        &self,
        document: &mut RoutingDocument,
        offset: Point,
    ) -> Result<Pasted, PasteError> {
        if self.is_empty() {
            return Err(PasteError::Empty);
        }
        self.check_room(document)?;
        let mut commands = Vec::new();
        let mut mapping: Vec<(NodeRef, NodeRef)> = Vec::new();
        for input in &self.inputs {
            let id = InputId::from_raw(document.allocate_id());
            mapping.push((NodeRef::Input(input.id), NodeRef::Input(id)));
            commands.push(RoutingCommand::AddInput {
                input: Input {
                    id,
                    ..input.clone()
                },
                index: None,
            });
        }
        let mut has_master = document.master().is_some();
        let mut route = None;
        for bus in &self.buses {
            let id = BusId::from_raw(document.allocate_id());
            mapping.push((NodeRef::Bus(bus.id), NodeRef::Bus(id)));
            let kind = if bus.kind == BusKind::Master && has_master {
                BusKind::Submix
            } else {
                bus.kind
            };
            has_master |= kind == BusKind::Master;
            if kind == BusKind::Monitor && route.is_none() {
                route = document.monitoring_route_command(id);
            }
            commands.push(RoutingCommand::AddBus {
                bus: Bus {
                    id,
                    kind,
                    ..bus.clone()
                },
                index: None,
            });
        }
        commands.extend(route);
        for track in &self.tracks {
            let id = AudioTrackId::from_raw(document.allocate_id());
            mapping.push((NodeRef::Track(track.id), NodeRef::Track(id)));
            commands.push(RoutingCommand::AddTrack {
                track: Track {
                    id,
                    ..track.clone()
                },
                index: None,
            });
        }
        let copies: Vec<(ProcessorId, &Processor)> = self
            .processors
            .iter()
            .map(|p| (ProcessorId::from_raw(document.allocate_id()), p))
            .collect();
        mapping.extend(
            copies
                .iter()
                .map(|(id, p)| (NodeRef::Processor(p.id), NodeRef::Processor(*id))),
        );
        for (id, processor) in copies {
            commands.push(RoutingCommand::AddProcessor {
                processor: pasted_processor(processor, id, &mapping),
                index: None,
            });
        }
        let map = |node: NodeRef| {
            mapping
                .iter()
                .find(|(old, _)| *old == node)
                .map_or(node, |(_, new)| *new)
        };
        let mut links = Vec::new();
        for connection in &self.connections {
            let id = ConnectionId::from_raw(document.allocate_id());
            links.push(id);
            commands.push(RoutingCommand::Connect {
                connection: Connection {
                    id,
                    from: map(connection.from),
                    to: map(connection.to),
                    ..connection.clone()
                },
                index: None,
            });
        }
        for (node, chain) in &self.effects {
            commands.push(RoutingCommand::SetEffectChain {
                node: map(*node),
                chain: chain.clone(),
            });
        }
        for (node, at) in &self.positions {
            commands.push(RoutingCommand::MoveNode {
                node: map(*node),
                position: add(*at, offset),
            });
        }
        Ok(Pasted {
            command: RoutingCommand::Batch(commands),
            nodes: mapping.into_iter().map(|(_, new)| new).collect(),
            links,
        })
    }

    fn check_room(&self, document: &RoutingDocument) -> Result<(), PasteError> {
        let checks = [
            (
                "inputs",
                document.inputs.len() + self.inputs.len(),
                MAX_INPUTS,
            ),
            (
                "tracks",
                document.tracks.len() + self.tracks.len(),
                MAX_TRACKS,
            ),
            (
                "nodes",
                document.nodes().count() + self.node_count(),
                MAX_NODES,
            ),
            (
                "connections",
                document.connections.len() + self.connections.len(),
                MAX_CONNECTIONS,
            ),
            (
                "effect chains",
                document.effects.len() + self.effects.len(),
                MAX_EFFECT_CHAINS,
            ),
        ];
        match checks.into_iter().find(|(_, count, limit)| count > limit) {
            Some((what, _, limit)) => Err(PasteError::TooMany { what, limit }),
            None => Ok(()),
        }
    }
}

/// How far a duplicate lands from its original: two grid steps right and
/// down.
pub const DUPLICATE_OFFSET: Point = point(32.0, 32.0);

#[cfg(test)]
// Positions on the grid and simple fractions are exact.
#[allow(clippy::float_cmp)]
mod tests {
    use super::*;
    use crate::audio_routing::defaults::default_document;
    use crate::audio_routing::effects::{Effect, EffectKind};
    use crate::audio_routing::validate::validate;
    use crate::audio_routing::ChannelLayout;

    fn saved(document: &RoutingDocument) -> impl Fn(NodeRef) -> Option<Point> + '_ {
        move |node| {
            document
                .editor
                .positions
                .iter()
                .find(|(n, _)| *n == node)
                .map(|(_, p)| *p)
        }
    }

    #[test]
    fn a_copy_keeps_the_links_inside_it() {
        let mut document = default_document();
        let input = NodeRef::Input(document.inputs[0].id);
        let master = NodeRef::Bus(document.master().unwrap().id);
        let chain = EffectChain::of(&[Effect::default_of(EffectKind::Limiter)]);
        document.effects.insert(master, chain);
        let fragment = Fragment::copy(&document, &[input, master, input], saved(&document));
        assert_eq!(fragment.node_count(), 2);
        // Input -> Master is inside; Master -> Track 1 is not.
        assert_eq!(fragment.link_count(), 1);
        assert!(Fragment::copy(&document, &[], saved(&document)).is_empty());
    }

    #[test]
    fn a_pasted_sidechain_input_keys_the_copy_of_its_node_or_nothing() {
        let mut document = default_document();
        let master = NodeRef::Bus(document.master().unwrap().id);
        let kind = ProcessorKind::Sidechain {
            target: Some(master),
        };
        let add = document.add_processor_command("Key", ChannelLayout::Stereo, kind);
        add.apply(&mut document).unwrap();
        let key = NodeRef::Processor(document.processors[0].id);
        let pasted = |nodes: &[NodeRef]| {
            let mut document = document.clone();
            let fragment = Fragment::copy(&document, nodes, saved(&document));
            let pasted = fragment.paste(&mut document, DUPLICATE_OFFSET).unwrap();
            pasted.command.apply(&mut document).unwrap();
            validate(&document).unwrap();
            let kind = document.processors[1].kind.clone();
            (kind, pasted.nodes[0])
        };
        // Alone: the original keys Master already.
        let alone = ProcessorKind::Sidechain { target: None };
        assert_eq!(pasted(&[key]).0, alone);
        let (kind, copy) = pasted(&[master, key]);
        assert_eq!(kind, ProcessorKind::Sidechain { target: Some(copy) });
    }

    #[test]
    fn pasting_gives_new_identifiers_and_undoes_in_one_step() {
        let mut document = default_document();
        let input = NodeRef::Input(document.inputs[0].id);
        let master = NodeRef::Bus(document.master().unwrap().id);
        let chain = EffectChain::of(&[Effect::default_of(EffectKind::Limiter)]);
        document.effects.insert(master, chain.clone());
        let fragment = Fragment::copy(&document, &[input, master], saved(&document));
        let before = document.clone();
        let pasted = fragment.paste(&mut document, DUPLICATE_OFFSET).unwrap();
        let inverse = pasted.command.apply(&mut document).unwrap();
        assert_eq!(pasted.nodes.len(), 2);
        assert_eq!(pasted.links.len(), 1);
        assert_eq!(document.inputs.len(), 2);
        assert_eq!(document.buses.len(), 2);
        // Only one Master: the copy is a submix with the same chain.
        let copy = document.buses.last().unwrap();
        assert_eq!(copy.kind, BusKind::Submix);
        assert_eq!(document.effect_chain(NodeRef::Bus(copy.id)), Some(&chain));
        // The new link joins the new nodes.
        let link = document.connection(pasted.links[0]).unwrap();
        assert_eq!((link.from, link.to), (pasted.nodes[0], pasted.nodes[1]));
        // Moved by the offset.
        let at = saved(&document)(pasted.nodes[0]).unwrap();
        assert_eq!(at, add(saved(&before)(input).unwrap(), DUPLICATE_OFFSET));
        validate(&document).expect("a paste keeps the routing valid");
        // Pasted twice, still new identifiers.
        let again = fragment.paste(&mut document, DUPLICATE_OFFSET).unwrap();
        assert!(again.nodes.iter().all(|n| !pasted.nodes.contains(n)));
        // One undo step.
        inverse.apply(&mut document).unwrap();
        let counter = document.next_id();
        assert_eq!(document, before.with_next_id(counter));
    }

    #[test]
    fn a_cut_master_pastes_back_as_master() {
        let mut document = default_document();
        let master = NodeRef::Bus(document.master().unwrap().id);
        let fragment = Fragment::copy(&document, &[master], saved(&document));
        RoutingCommand::Remove { node: master }
            .apply(&mut document)
            .unwrap();
        let pasted = fragment.paste(&mut document, point(0.0, 0.0)).unwrap();
        pasted.command.apply(&mut document).unwrap();
        assert_eq!(
            document.master().map(|b| NodeRef::Bus(b.id)),
            Some(pasted.nodes[0])
        );
    }

    #[test]
    fn limits_are_checked_before_anything_changes() {
        let mut document = default_document();
        let track = NodeRef::Track(document.tracks[0].id);
        let fragment = Fragment::copy(&document, &[track], saved(&document));
        while document.tracks.len() < MAX_TRACKS {
            document
                .add_track_command("T")
                .apply(&mut document)
                .unwrap();
        }
        let before = document.clone();
        assert_eq!(
            fragment.paste(&mut document, point(0.0, 0.0)),
            Err(PasteError::TooMany {
                what: "tracks",
                limit: MAX_TRACKS
            })
        );
        assert_eq!(document, before);
        assert_eq!(
            Fragment::default().paste(&mut document, point(0.0, 0.0)),
            Err(PasteError::Empty)
        );
    }

    #[test]
    fn a_monitoring_bus_cut_and_pasted_is_still_the_one_heard() {
        let mut document = default_document();
        let add = document.add_bus_command("Monitor", BusKind::Monitor, ChannelLayout::Stereo);
        add.apply(&mut document).unwrap();
        let bus = document.buses.last().unwrap().id;
        document.routes.monitoring.bus = Some(bus);
        let node = NodeRef::Bus(bus);
        let fragment = Fragment::copy(&document, &[node], saved(&document));
        // Pasted beside it, the route stays.
        let copy = fragment.paste(&mut document, DUPLICATE_OFFSET).unwrap();
        let inverse = copy.command.apply(&mut document).unwrap();
        assert_eq!(document.monitoring_bus().map(|b| b.id), Some(bus));
        inverse.apply(&mut document).unwrap();
        // Cut, then pasted: the copy takes the route.
        let cut = RoutingCommand::Remove { node };
        cut.apply(&mut document).unwrap();
        assert!(document.monitoring_bus().is_none());
        let paste = fragment.paste(&mut document, DUPLICATE_OFFSET).unwrap();
        paste.command.apply(&mut document).unwrap();
        assert_eq!(
            document.monitoring_bus().map(|b| NodeRef::Bus(b.id)),
            Some(paste.nodes[0])
        );
        validate(&document).unwrap();
    }
}
