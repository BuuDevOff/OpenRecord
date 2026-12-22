//! Edits of a routing document, each returning its inverse (undo and
//! redo for the editor and the mixer).
//!
//! A command only fails for structural reasons: an unknown identifier,
//! an identifier already in use, an index out of range. Whether the
//! result can run is a separate question, answered by
//! [`validate`](super::validate::validate): an edit may leave a draft
//! that does not validate yet (a half-drawn loop, a track not recorded),
//! and the engine keeps the last valid routing meanwhile.
//!
//! Applying a command and then its inverse gives back the same document.
//! Property edits carry the previous values in their inverse; removals
//! carry a snapshot of the whole document, because removing a node also
//! removes its connections and every reference to it.

use openrecord_media_core::ChannelLayout;
use thiserror::Error;

use super::effects::EffectChain;
use super::ids::{BusId, ConnectionId, InputId, ProcessorId};
use super::model::{
    Bus, BusKind, Connection, EditorLayout, Input, InputKind, NodeRef, Point, Processor,
    ProcessorKind, RoutingDocument, Strip, TapPoint, Track,
};
use super::monitoring::MonitorMode;
use super::routes::{DestinationMix, MixRef, Routes};
use crate::ids::{AudioTrackId, DestinationId};

/// Why a command could not be applied. The document is unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CommandError {
    /// The node does not exist, or has no fader (processors).
    #[error("{0} does not exist")]
    UnknownNode(NodeRef),
    /// The connection does not exist.
    #[error("{0} does not exist")]
    UnknownConnection(ConnectionId),
    /// The identifier is already in use.
    #[error("identifier {0} is already in use")]
    DuplicateId(u64),
    /// An insertion index past the end.
    #[error("index {index} is past the end ({len})")]
    IndexOutOfRange {
        /// The index.
        index: usize,
        /// The length.
        len: usize,
    },
}

/// An edit of a [`RoutingDocument`].
#[derive(Debug, Clone, PartialEq)]
pub enum RoutingCommand {
    /// Insert an input at `index` (the end when `None`).
    AddInput {
        /// The input, with an unused identifier.
        input: Input,
        /// Position.
        index: Option<usize>,
    },
    /// Insert a track at `index` (the end when `None`). It is not
    /// recorded until the recording route lists it.
    AddTrack {
        /// The track, with an unused identifier.
        track: Track,
        /// Position.
        index: Option<usize>,
    },
    /// Insert a bus.
    AddBus {
        /// The bus, with an unused identifier.
        bus: Bus,
        /// Position.
        index: Option<usize>,
    },
    /// Insert a processor.
    AddProcessor {
        /// The processor, with an unused identifier.
        processor: Processor,
        /// Position.
        index: Option<usize>,
    },
    /// Insert a connection.
    Connect {
        /// The connection, with an unused identifier.
        connection: Connection,
        /// Position.
        index: Option<usize>,
    },
    /// Remove a node, its connections and every reference to it: a
    /// removed track leaves the recording route (the first remaining
    /// recorded track becomes the default if it was the default), routes
    /// to a removed bus or track are cleared, destination mixes that
    /// followed it fall back to the streaming mix, and custom mixes drop
    /// a removed input.
    Remove {
        /// The node.
        node: NodeRef,
    },
    /// Remove a connection.
    Disconnect {
        /// The connection.
        connection: ConnectionId,
    },
    /// Set the fader, mute and solo of an input, bus or track.
    SetStrip {
        /// The node.
        node: NodeRef,
        /// New values.
        strip: Strip,
    },
    /// Replace an input with the same identifier.
    UpdateInput(Box<Input>),
    /// Replace a track with the same identifier.
    UpdateTrack(Box<Track>),
    /// Replace a bus with the same identifier.
    UpdateBus(Box<Bus>),
    /// Replace a processor with the same identifier.
    UpdateProcessor(Box<Processor>),
    /// Replace a connection with the same identifier.
    UpdateConnection(Box<Connection>),
    /// Replace the routes.
    SetRoutes(Box<Routes>),
    /// Give a destination its own mix, or remove it (`None`).
    SetDestinationMix {
        /// The destination.
        destination: DestinationId,
        /// Its mix.
        mix: Option<DestinationMix>,
    },
    /// Replace the effect chain of a node; an empty chain removes it
    /// (ADR-0071). The inverse carries the previous chain.
    SetEffectChain {
        /// The node.
        node: NodeRef,
        /// Its chain.
        chain: EffectChain,
    },
    /// Place a node in the editor.
    MoveNode {
        /// The node.
        node: NodeRef,
        /// Its position.
        position: Point,
    },
    /// Replace the editor layout.
    SetEditor(Box<EditorLayout>),
    /// Replace the whole document. The identifier counter keeps the
    /// larger of the two values, so it never goes back.
    Restore(Box<RoutingDocument>),
    /// Several commands applied in order, all or none.
    Batch(Vec<RoutingCommand>),
}

fn insert<T>(items: &mut Vec<T>, item: T, index: Option<usize>) -> Result<(), CommandError> {
    let index = index.unwrap_or(items.len());
    if index > items.len() {
        return Err(CommandError::IndexOutOfRange {
            index,
            len: items.len(),
        });
    }
    items.insert(index, item);
    Ok(())
}

fn replace<T: Clone>(
    items: &mut [T],
    matches: impl Fn(&T) -> bool,
    item: T,
    missing: CommandError,
) -> Result<T, CommandError> {
    let slot = items.iter_mut().find(|i| matches(i)).ok_or(missing)?;
    Ok(std::mem::replace(slot, item))
}

impl RoutingCommand {
    /// Apply the command to `document` and return its inverse. On error
    /// `document` is unchanged.
    // One flat arm per command reads better than helpers split by size.
    #[allow(clippy::too_many_lines)]
    pub fn apply(&self, document: &mut RoutingDocument) -> Result<Self, CommandError> {
        match self {
            Self::AddInput { input, index } => {
                add(document, input.id.get(), |d| {
                    insert(&mut d.inputs, input.clone(), *index)
                })?;
                Ok(Self::Remove {
                    node: NodeRef::Input(input.id),
                })
            }
            Self::AddTrack { track, index } => {
                add(document, track.id.get(), |d| {
                    insert(&mut d.tracks, track.clone(), *index)
                })?;
                Ok(Self::Remove {
                    node: NodeRef::Track(track.id),
                })
            }
            Self::AddBus { bus, index } => {
                add(document, bus.id.get(), |d| {
                    insert(&mut d.buses, bus.clone(), *index)
                })?;
                Ok(Self::Remove {
                    node: NodeRef::Bus(bus.id),
                })
            }
            Self::AddProcessor { processor, index } => {
                add(document, processor.id.get(), |d| {
                    insert(&mut d.processors, processor.clone(), *index)
                })?;
                Ok(Self::Remove {
                    node: NodeRef::Processor(processor.id),
                })
            }
            Self::Connect { connection, index } => {
                add(document, connection.id.get(), |d| {
                    insert(&mut d.connections, connection.clone(), *index)
                })?;
                Ok(Self::Disconnect {
                    connection: connection.id,
                })
            }
            Self::Remove { node } => {
                if !document.contains(*node) {
                    return Err(CommandError::UnknownNode(*node));
                }
                let before = document.clone();
                remove_node(document, *node);
                Ok(Self::Restore(Box::new(before)))
            }
            Self::Disconnect { connection } => {
                let index = document
                    .connections
                    .iter()
                    .position(|c| c.id == *connection)
                    .ok_or(CommandError::UnknownConnection(*connection))?;
                let removed = document.connections.remove(index);
                Ok(Self::Connect {
                    connection: removed,
                    index: Some(index),
                })
            }
            Self::SetStrip { node, strip } => {
                let missing = CommandError::UnknownNode(*node);
                let slot = match node {
                    NodeRef::Input(id) => document
                        .inputs
                        .iter_mut()
                        .find(|i| i.id == *id)
                        .map(|i| &mut i.strip),
                    NodeRef::Bus(id) => document
                        .buses
                        .iter_mut()
                        .find(|b| b.id == *id)
                        .map(|b| &mut b.strip),
                    NodeRef::Track(id) => document
                        .tracks
                        .iter_mut()
                        .find(|t| t.id == *id)
                        .map(|t| &mut t.strip),
                    NodeRef::Processor(_) => None,
                }
                .ok_or(missing)?;
                let old = std::mem::replace(slot, *strip);
                Ok(Self::SetStrip {
                    node: *node,
                    strip: old,
                })
            }
            Self::UpdateInput(input) => {
                let missing = CommandError::UnknownNode(NodeRef::Input(input.id));
                let old = replace(
                    &mut document.inputs,
                    |i| i.id == input.id,
                    (**input).clone(),
                    missing,
                )?;
                Ok(Self::UpdateInput(Box::new(old)))
            }
            Self::UpdateTrack(track) => {
                let missing = CommandError::UnknownNode(NodeRef::Track(track.id));
                let old = replace(
                    &mut document.tracks,
                    |t| t.id == track.id,
                    (**track).clone(),
                    missing,
                )?;
                Ok(Self::UpdateTrack(Box::new(old)))
            }
            Self::UpdateBus(bus) => {
                let missing = CommandError::UnknownNode(NodeRef::Bus(bus.id));
                let old = replace(
                    &mut document.buses,
                    |b| b.id == bus.id,
                    (**bus).clone(),
                    missing,
                )?;
                Ok(Self::UpdateBus(Box::new(old)))
            }
            Self::UpdateProcessor(processor) => {
                let missing = CommandError::UnknownNode(NodeRef::Processor(processor.id));
                let old = replace(
                    &mut document.processors,
                    |p| p.id == processor.id,
                    (**processor).clone(),
                    missing,
                )?;
                Ok(Self::UpdateProcessor(Box::new(old)))
            }
            Self::UpdateConnection(connection) => {
                let missing = CommandError::UnknownConnection(connection.id);
                let old = replace(
                    &mut document.connections,
                    |c| c.id == connection.id,
                    (**connection).clone(),
                    missing,
                )?;
                Ok(Self::UpdateConnection(Box::new(old)))
            }
            Self::SetRoutes(routes) => {
                let old = std::mem::replace(&mut document.routes, (**routes).clone());
                Ok(Self::SetRoutes(Box::new(old)))
            }
            Self::SetDestinationMix { destination, mix } => {
                let old = document.routes.clone();
                let mixes = &mut document.routes.destination_mixes;
                match (mixes.iter_mut().find(|(d, _)| d == destination), mix) {
                    (Some(entry), Some(mix)) => entry.1 = mix.clone(),
                    (None, Some(mix)) => mixes.push((*destination, mix.clone())),
                    (_, None) => mixes.retain(|(d, _)| d != destination),
                }
                Ok(Self::SetRoutes(Box::new(old)))
            }
            Self::SetEffectChain { node, chain } => {
                if !document.contains(*node) {
                    return Err(CommandError::UnknownNode(*node));
                }
                let old = if chain.is_empty() {
                    document.effects.remove(node)
                } else {
                    document.effects.insert(*node, chain.clone())
                };
                Ok(Self::SetEffectChain {
                    node: *node,
                    chain: old.unwrap_or_default(),
                })
            }
            Self::MoveNode { node, position } => {
                let positions = &mut document.editor.positions;
                if let Some(entry) = positions.iter_mut().find(|(n, _)| n == node) {
                    let old = std::mem::replace(&mut entry.1, *position);
                    Ok(Self::MoveNode {
                        node: *node,
                        position: old,
                    })
                } else {
                    let old = document.editor.clone();
                    document.editor.positions.push((*node, *position));
                    Ok(Self::SetEditor(Box::new(old)))
                }
            }
            Self::SetEditor(editor) => {
                let old = std::mem::replace(&mut document.editor, (**editor).clone());
                Ok(Self::SetEditor(Box::new(old)))
            }
            Self::Restore(replacement) => {
                let next = document.next_id();
                let old = std::mem::replace(document, (**replacement).clone());
                document.raise_next_id(next);
                Ok(Self::Restore(Box::new(old)))
            }
            Self::Batch(commands) => {
                let mut inverses = Vec::with_capacity(commands.len());
                for command in commands {
                    match command.apply(document) {
                        Ok(inverse) => inverses.push(inverse),
                        Err(error) => {
                            // Roll back what was applied.
                            for inverse in inverses.iter().rev() {
                                let _ = inverse.apply(document);
                            }
                            return Err(error);
                        }
                    }
                }
                inverses.reverse();
                Ok(Self::Batch(inverses))
            }
        }
    }
}

/// Add something with identifier `id`: refuse an identifier in use, and
/// keep the counter above it.
fn add(
    document: &mut RoutingDocument,
    id: u64,
    insert: impl FnOnce(&mut RoutingDocument) -> Result<(), CommandError>,
) -> Result<(), CommandError> {
    if document.used_ids().any(|used| used == id) {
        return Err(CommandError::DuplicateId(id));
    }
    insert(document)?;
    document.raise_next_id(id.saturating_add(1));
    Ok(())
}

fn refers_to(mix: MixRef, node: NodeRef) -> bool {
    match (mix, node) {
        (MixRef::Bus(bus), NodeRef::Bus(removed)) => bus == removed,
        (MixRef::Track(track), NodeRef::Track(removed)) => track == removed,
        _ => false,
    }
}

fn remove_node(document: &mut RoutingDocument, node: NodeRef) {
    match node {
        NodeRef::Input(id) => document.inputs.retain(|i| i.id != id),
        NodeRef::Bus(id) => document.buses.retain(|b| b.id != id),
        NodeRef::Track(id) => document.tracks.retain(|t| t.id != id),
        NodeRef::Processor(id) => document.processors.retain(|p| p.id != id),
    }
    document
        .connections
        .retain(|c| c.from != node && c.to != node);
    for processor in &mut document.processors {
        if let ProcessorKind::Sidechain { target } = &mut processor.kind {
            // It keys nothing until another node is chosen.
            *target = target.filter(|keyed| *keyed != node);
        }
    }
    let routes = &mut document.routes;
    if let NodeRef::Track(track) = node {
        routes.recording.retain(|r| r.track != track);
        if routes.default_playback == Some(track) {
            routes.default_playback = routes.recording.first().map(|r| r.track);
        }
        if routes.vod == Some(track) {
            routes.vod = None;
        }
    }
    if routes.streaming.is_some_and(|mix| refers_to(mix, node)) {
        routes.streaming = None;
    }
    if let NodeRef::Bus(bus) = node {
        if routes.monitoring.bus == Some(bus) {
            routes.monitoring.bus = None;
        }
        routes.device_outputs.retain(|output| output.bus != bus);
    }
    routes.destination_mixes.retain_mut(|(_, mix)| match mix {
        DestinationMix::Follow(followed) => !refers_to(*followed, node),
        DestinationMix::Custom(entries) => {
            if let NodeRef::Input(input) = node {
                entries.retain(|e| e.input != input);
            }
            true
        }
    });
    document.effects.remove(&node);
    let editor = &mut document.editor;
    editor.positions.retain(|(n, _)| *n != node);
    for group in &mut editor.groups {
        group.nodes.retain(|n| *n != node);
    }
}

/// Builders that allocate identifiers from the document's counter.
impl RoutingDocument {
    /// A command adding an input named `name`.
    pub fn add_input_command(
        &mut self,
        name: impl Into<String>,
        kind: InputKind,
    ) -> RoutingCommand {
        RoutingCommand::AddInput {
            input: Input {
                id: InputId::from_raw(self.allocate_id()),
                name: name.into(),
                kind,
                trim: Input::UNITY_TRIM,
                strip: Strip::default(),
                monitor: MonitorMode::Off,
                sync_offset_ms: 0,
                color: None,
            },
            index: None,
        }
    }

    /// A command adding a stereo track named `name`, with the default
    /// colour for its position.
    pub fn add_track_command(&mut self, name: impl Into<String>) -> RoutingCommand {
        let index = self.tracks.len();
        let id = AudioTrackId::from_raw(self.allocate_id());
        RoutingCommand::AddTrack {
            track: super::defaults::new_track(id, name, index),
            index: None,
        }
    }

    /// A command adding a bus.
    pub fn add_bus_command(
        &mut self,
        name: impl Into<String>,
        kind: BusKind,
        layout: ChannelLayout,
    ) -> RoutingCommand {
        RoutingCommand::AddBus {
            bus: Bus {
                id: BusId::from_raw(self.allocate_id()),
                name: name.into(),
                kind,
                layout,
                color: super::defaults::MASTER_COLOR,
                strip: Strip::default(),
            },
            index: None,
        }
    }

    /// A command adding a processor.
    pub fn add_processor_command(
        &mut self,
        name: impl Into<String>,
        layout: ChannelLayout,
        kind: ProcessorKind,
    ) -> RoutingCommand {
        RoutingCommand::AddProcessor {
            processor: Processor {
                id: ProcessorId::from_raw(self.allocate_id()),
                name: name.into(),
                layout,
                kind,
                color: None,
            },
            index: None,
        }
    }

    /// A command connecting `from` to `to` at unity gain with the default
    /// channel conversion.
    pub fn connect_command(&mut self, from: NodeRef, to: NodeRef, tap: TapPoint) -> RoutingCommand {
        RoutingCommand::Connect {
            connection: Connection {
                id: ConnectionId::from_raw(self.allocate_id()),
                from,
                to,
                gain: 1.0,
                muted: false,
                tap,
                map: None,
            },
            index: None,
        }
    }

    /// A command giving `track` the channel layout `layout` (TASK.md
    /// 6.1f), as one undoable step:
    ///
    /// - the track takes the layout; what reaches it is then converted
    ///   with the default matrices of ADR-0021 (up- or down-mixed);
    /// - a connection into or out of the track whose explicit channel map
    ///   names a channel the new layout does not have loses its map, so
    ///   it falls back to the default conversion instead of leaving the
    ///   document invalid;
    /// - when the track is recorded and its bitrate does not suit the new
    ///   layout, the codec's default bitrate for that layout replaces it
    ///   ([`TrackEncoding::for_layout`](super::routes::TrackEncoding::for_layout)).
    ///
    /// A layout the codec cannot encode at all (7.1 in AAC-LC) is still
    /// set: the track mixes and monitors, and
    /// [`encoding_issues`](super::encoding::encoding_issues) reports it.
    ///
    /// # Errors
    ///
    /// [`CommandError::UnknownNode`] when the track does not exist.
    pub fn set_track_layout_command(
        &self,
        track: AudioTrackId,
        layout: ChannelLayout,
    ) -> Result<RoutingCommand, CommandError> {
        let node = NodeRef::Track(track);
        let current = self.track(track).ok_or(CommandError::UnknownNode(node))?;
        let mut commands = vec![RoutingCommand::UpdateTrack(Box::new(Track {
            layout,
            ..current.clone()
        }))];
        let channels = |other: NodeRef, layout_of: fn(&Self, NodeRef) -> Option<ChannelLayout>| {
            if other == node {
                layout.channel_count()
            } else {
                layout_of(self, other).map_or(0, ChannelLayout::channel_count)
            }
        };
        for connection in &self.connections {
            let Some(map) = &connection.map else {
                continue;
            };
            if connection.from != node && connection.to != node {
                continue;
            }
            let from = channels(connection.from, Self::output_layout);
            let to = channels(connection.to, Self::input_layout);
            if map.iter().any(|route| route.from >= from || route.to >= to) {
                commands.push(RoutingCommand::UpdateConnection(Box::new(Connection {
                    map: None,
                    ..connection.clone()
                })));
            }
        }
        let mut routes = self.routes.clone();
        let mut adapted = false;
        for entry in routes.recording.iter_mut().filter(|e| e.track == track) {
            let encoding = entry.encoding.for_layout(layout);
            adapted |= encoding != entry.encoding;
            entry.encoding = encoding;
        }
        if adapted {
            commands.push(RoutingCommand::SetRoutes(Box::new(routes)));
        }
        Ok(RoutingCommand::Batch(commands))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_routing::defaults::default_document;
    use crate::audio_routing::effects::{Effect, EffectKind};
    use crate::audio_routing::model::{ChannelMap, ChannelRoute, Language, NodeGroup, Rgb};
    use crate::audio_routing::routes::CustomMixEntry;
    use crate::audio_routing::validate::validate;

    /// Apply `command`, check the inverse restores the document exactly,
    /// that the inverse's inverse gives the edited document again (redo),
    /// and leave the document as it was.
    fn round_trip(document: &mut RoutingDocument, command: &RoutingCommand) {
        let before = document.clone();
        let inverse = command.apply(document).unwrap();
        let after = document.clone();
        assert_ne!(after, before, "{command:?} changed nothing");
        let redo = inverse.apply(document).unwrap();
        assert_eq!(*document, before, "undo of {command:?}");
        let undo = redo.apply(document).unwrap();
        assert_eq!(*document, after, "redo of {command:?}");
        undo.apply(document).unwrap();
        assert_eq!(*document, before);
    }

    #[test]
    fn every_command_is_undone_by_its_inverse() {
        let mut document = default_document();
        let desktop = NodeRef::Input(document.inputs[0].id);
        let master = NodeRef::Bus(document.master().unwrap().id);
        let track2 = document.tracks[1].clone();

        let add_input = document.add_input_command("Microphone", InputKind::DefaultCapture);
        round_trip(&mut document, &add_input);
        let add_track = document.add_track_command("Commentary");
        round_trip(&mut document, &add_track);
        let add_bus = document.add_bus_command("Music", BusKind::Submix, ChannelLayout::Stereo);
        round_trip(&mut document, &add_bus);
        let add_processor = document.add_processor_command(
            "Balance",
            ChannelLayout::Stereo,
            ProcessorKind::Balance { balance: -0.5 },
        );
        round_trip(&mut document, &add_processor);
        let connect =
            document.connect_command(desktop, NodeRef::Track(track2.id), TapPoint::PreFader);
        round_trip(&mut document, &connect);

        let mut renamed = track2.clone();
        renamed.name = "Game".into();
        renamed.color = Rgb::new(1, 2, 3);
        renamed.layout = ChannelLayout::Mono;
        renamed.language = Language::parse("eng").unwrap();
        renamed.metadata = vec![("comment".into(), "isolated game audio".into())];
        let mut connection = document.connections[0].clone();
        connection.gain = 0.5;
        connection.muted = true;
        connection.tap = TapPoint::PreFader;
        connection.map = Some(vec![ChannelRoute {
            from: 0,
            to: 1,
            gain: 1.0,
        }]);
        let mut routes = document.routes.clone();
        routes.vod = Some(track2.id);
        let commands = [
            RoutingCommand::SetStrip {
                node: master,
                strip: Strip {
                    gain: 0.25,
                    muted: true,
                    solo: true,
                    pan: 0.0,
                },
            },
            RoutingCommand::UpdateTrack(Box::new(renamed)),
            RoutingCommand::UpdateConnection(Box::new(connection)),
            RoutingCommand::SetRoutes(Box::new(routes)),
            RoutingCommand::SetDestinationMix {
                destination: DestinationId::from_raw(4),
                mix: Some(DestinationMix::Custom(vec![CustomMixEntry {
                    input: document.inputs[0].id,
                    gain: 0.5,
                    muted: false,
                    tap: TapPoint::PostFader,
                }])),
            },
            RoutingCommand::SetEffectChain {
                node: master,
                chain: EffectChain::of(&[Effect::default_of(EffectKind::Limiter)]),
            },
            RoutingCommand::MoveNode {
                node: desktop,
                position: Point { x: 5.0, y: 6.0 },
            },
            RoutingCommand::MoveNode {
                node: NodeRef::Track(AudioTrackId::from_raw(999)),
                position: Point { x: 1.0, y: 1.0 },
            },
            RoutingCommand::Remove { node: master },
            RoutingCommand::Remove {
                node: NodeRef::Track(track2.id),
            },
            RoutingCommand::Disconnect {
                connection: document.connections[0].id,
            },
            RoutingCommand::Batch(vec![
                RoutingCommand::Remove { node: desktop },
                RoutingCommand::SetStrip {
                    node: master,
                    strip: Strip::default(),
                },
            ]),
        ];
        for command in &commands {
            round_trip(&mut document, command);
        }
    }

    #[test]
    fn effect_chains_follow_their_node() {
        let mut document = default_document();
        let master = NodeRef::Bus(document.master().unwrap().id);
        let desktop = NodeRef::Input(document.inputs[0].id);
        let compressor = EffectChain::of(&[Effect::default_of(EffectKind::Compressor)]);
        let gate = EffectChain::of(&[Effect::default_of(EffectKind::Gate)]);
        for (node, chain) in [(master, &compressor), (desktop, &gate)] {
            RoutingCommand::SetEffectChain {
                node,
                chain: chain.clone(),
            }
            .apply(&mut document)
            .unwrap();
        }
        validate(&document).unwrap();

        // Replacing a chain and emptying one are undone exactly.
        round_trip(
            &mut document,
            &RoutingCommand::SetEffectChain {
                node: master,
                chain: gate.clone(),
            },
        );
        let emptied = RoutingCommand::SetEffectChain {
            node: master,
            chain: EffectChain::default(),
        };
        round_trip(&mut document, &emptied);
        let mut empty = document.clone();
        emptied.apply(&mut empty).unwrap();
        assert_eq!(empty.effect_chain(master), None, "no empty chain is kept");

        // Removing the node removes its chain; undo brings it back.
        let undo = RoutingCommand::Remove { node: master }
            .apply(&mut document)
            .unwrap();
        assert_eq!(document.effect_chain(master), None);
        assert_eq!(document.effect_chain(desktop), Some(&gate));
        undo.apply(&mut document).unwrap();
        assert_eq!(document.effect_chain(master), Some(&compressor));

        let missing = NodeRef::Track(AudioTrackId::from_raw(999));
        let before = document.clone();
        assert_eq!(
            RoutingCommand::SetEffectChain {
                node: missing,
                chain: gate,
            }
            .apply(&mut document),
            Err(CommandError::UnknownNode(missing))
        );
        assert_eq!(document, before);
    }

    #[test]
    fn identifiers_are_never_reused_after_a_removal() {
        let mut document = default_document();
        let add = document.add_input_command("Second", InputKind::DefaultLoopback);
        let RoutingCommand::AddInput { input, .. } = &add else {
            unreachable!()
        };
        let first = input.id;
        add.apply(&mut document).unwrap();
        RoutingCommand::Remove {
            node: NodeRef::Input(first),
        }
        .apply(&mut document)
        .unwrap();
        let again = document.add_input_command("Third", InputKind::DefaultLoopback);
        let RoutingCommand::AddInput { input, .. } = &again else {
            unreachable!()
        };
        assert!(input.id.get() > first.get());
        // Undo of a removal does not move the counter back either.
        let next = document.next_id();
        let removal = RoutingCommand::Remove {
            node: NodeRef::Track(document.tracks[0].id),
        };
        let undo = removal.apply(&mut document).unwrap();
        undo.apply(&mut document).unwrap();
        assert_eq!(document.next_id(), next);
    }

    #[test]
    fn adding_an_identifier_in_use_or_past_the_end_fails_without_change() {
        let mut document = default_document();
        let before = document.clone();
        let mut input = document.inputs[0].clone();
        input.name = "Twin".into();
        assert_eq!(
            RoutingCommand::AddInput {
                input: input.clone(),
                index: None
            }
            .apply(&mut document),
            Err(CommandError::DuplicateId(input.id.get()))
        );
        input.id = InputId::from_raw(document.next_id());
        assert!(matches!(
            RoutingCommand::AddInput {
                input,
                index: Some(9)
            }
            .apply(&mut document),
            Err(CommandError::IndexOutOfRange { index: 9, len: 1 })
        ));
        // A batch that fails half-way is rolled back.
        let batch = RoutingCommand::Batch(vec![
            RoutingCommand::SetStrip {
                node: NodeRef::Input(document.inputs[0].id),
                strip: Strip {
                    gain: 0.0,
                    muted: true,
                    solo: false,
                    pan: 0.0,
                },
            },
            RoutingCommand::Disconnect {
                connection: ConnectionId::from_raw(12_345),
            },
        ]);
        assert!(batch.apply(&mut document).is_err());
        assert_eq!(document, before);
    }

    #[test]
    fn removing_a_node_clears_every_reference_and_still_validates() {
        let mut document = default_document();
        let first = document.tracks[0].id;
        let desktop = document.inputs[0].id;
        let master = document.master().unwrap().id;
        let group = crate::audio_routing::ids::GroupId::from_raw(document.allocate_id());
        document.editor.groups.push(NodeGroup {
            id: group,
            name: "Main".into(),
            nodes: vec![NodeRef::Track(first), NodeRef::Bus(master)],
            collapsed: false,
            color: Rgb::new(9, 9, 9),
        });
        document.routes.vod = Some(first);
        document.routes.destination_mixes = vec![
            (
                DestinationId::from_raw(1),
                DestinationMix::Follow(MixRef::Track(first)),
            ),
            (
                DestinationId::from_raw(2),
                DestinationMix::Custom(vec![CustomMixEntry {
                    input: desktop,
                    gain: 1.0,
                    muted: false,
                    tap: TapPoint::PostFader,
                }]),
            ),
        ];
        RoutingCommand::Remove {
            node: NodeRef::Track(first),
        }
        .apply(&mut document)
        .unwrap();
        assert_eq!(
            document.routes.default_playback,
            Some(document.tracks[0].id)
        );
        assert_eq!(document.routes.vod, None);
        assert_eq!(document.routes.destination_mixes.len(), 1);
        assert_eq!(document.editor.groups[0].nodes, vec![NodeRef::Bus(master)]);
        validate(&document).unwrap();

        RoutingCommand::Remove {
            node: NodeRef::Input(desktop),
        }
        .apply(&mut document)
        .unwrap();
        assert_eq!(
            document.routes.destination_mixes,
            vec![(DestinationId::from_raw(2), DestinationMix::Custom(vec![]))]
        );
        RoutingCommand::Remove {
            node: NodeRef::Bus(master),
        }
        .apply(&mut document)
        .unwrap();
        assert_eq!(document.routes.streaming, None);
        assert_eq!(document.connections, Vec::<Connection>::new());
        validate(&document).unwrap();
    }

    #[test]
    fn processors_have_no_strip() {
        let mut document = default_document();
        let add = document.add_processor_command(
            "Mono",
            ChannelLayout::Stereo,
            ProcessorKind::ChannelMap(ChannelMap {
                output: ChannelLayout::Mono,
                routes: vec![],
            }),
        );
        add.apply(&mut document).unwrap();
        let id = document.processors[0].id;
        assert_eq!(
            RoutingCommand::SetStrip {
                node: NodeRef::Processor(id),
                strip: Strip::default()
            }
            .apply(&mut document),
            Err(CommandError::UnknownNode(NodeRef::Processor(id)))
        );
    }

    #[test]
    fn a_track_layout_change_adapts_maps_and_bitrate_in_one_step() {
        use crate::audio_routing::encoding::encoding_issues;
        use crate::audio_routing::validate::RoutingIssue;

        let mut document = default_document();
        let desktop = NodeRef::Input(document.inputs[0].id);
        let track = document.tracks[1].id;
        let connect = document.connect_command(desktop, NodeRef::Track(track), TapPoint::PostFader);
        connect.apply(&mut document).unwrap();
        // Left into the right channel only: fits stereo, not mono.
        let crossed = document.connections.last().unwrap().id;
        let mut connection = document.connection(crossed).unwrap().clone();
        connection.map = Some(vec![ChannelRoute {
            from: 0,
            to: 1,
            gain: 1.0,
        }]);
        RoutingCommand::UpdateConnection(Box::new(connection))
            .apply(&mut document)
            .unwrap();
        // Left into the left channel: fits every layout.
        let master = NodeRef::Bus(document.master().unwrap().id);
        let straight = document.connect_command(master, NodeRef::Track(track), TapPoint::PreFader);
        straight.apply(&mut document).unwrap();
        let straight = document.connections.last().unwrap().id;
        let mut connection = document.connection(straight).unwrap().clone();
        let left = vec![ChannelRoute {
            from: 0,
            to: 0,
            gain: 0.5,
        }];
        connection.map = Some(left.clone());
        RoutingCommand::UpdateConnection(Box::new(connection))
            .apply(&mut document)
            .unwrap();
        validate(&document).unwrap();

        let encoding = |document: &RoutingDocument| {
            document
                .routes
                .recording
                .iter()
                .find(|r| r.track == track)
                .unwrap()
                .encoding
        };

        // Stereo to 5.1: maps fit; 160 kbit/s does not, 768 replaces it.
        let surround = document
            .set_track_layout_command(track, ChannelLayout::FivePointOne)
            .unwrap();
        round_trip(&mut document, &surround);
        surround.apply(&mut document).unwrap();
        assert_eq!(
            document.track(track).unwrap().layout,
            ChannelLayout::FivePointOne
        );
        assert_eq!(encoding(&document).bitrate_kbps, 768);
        assert!(document.connection(crossed).unwrap().map.is_some());
        validate(&document).unwrap();
        assert_eq!(encoding_issues(&document), Vec::<RoutingIssue>::new());

        // 5.1 to mono: the crossed map no longer fits and falls back to
        // the default down-mix; the straight one stays; 96 kbit/s.
        let mono = document
            .set_track_layout_command(track, ChannelLayout::Mono)
            .unwrap();
        round_trip(&mut document, &mono);
        mono.apply(&mut document).unwrap();
        assert_eq!(document.connection(crossed).unwrap().map, None);
        assert_eq!(document.connection(straight).unwrap().map, Some(left));
        assert_eq!(encoding(&document).bitrate_kbps, 96);
        validate(&document).unwrap();
        assert_eq!(encoding_issues(&document), Vec::<RoutingIssue>::new());

        // Mono to stereo: 96 kbit/s suits stereo and is kept.
        let stereo = document
            .set_track_layout_command(track, ChannelLayout::Stereo)
            .unwrap();
        stereo.apply(&mut document).unwrap();
        assert_eq!(encoding(&document).bitrate_kbps, 96);

        // 7.1 is set and runs, but cannot be recorded in AAC-LC.
        let wide = document
            .set_track_layout_command(track, ChannelLayout::SevenPointOne)
            .unwrap();
        wide.apply(&mut document).unwrap();
        validate(&document).unwrap();
        assert_eq!(encoding(&document).bitrate_kbps, 96);
        assert!(matches!(
            encoding_issues(&document)[..],
            [RoutingIssue::LayoutNotEncodable { .. }]
        ));

        // A track that is not recorded keeps its routes untouched.
        let add = document.add_track_command("Monitor only");
        add.apply(&mut document).unwrap();
        let unrecorded = document.tracks.last().unwrap().id;
        let routes = document.routes.clone();
        document
            .set_track_layout_command(unrecorded, ChannelLayout::FivePointOne)
            .unwrap()
            .apply(&mut document)
            .unwrap();
        assert_eq!(document.routes, routes);

        let missing = AudioTrackId::from_raw(999);
        assert_eq!(
            document.set_track_layout_command(missing, ChannelLayout::Mono),
            Err(CommandError::UnknownNode(NodeRef::Track(missing)))
        );
    }
}
