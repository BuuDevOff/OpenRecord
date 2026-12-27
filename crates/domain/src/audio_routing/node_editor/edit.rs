//! The routing commands the editor sends. Each is one undo step in the
//! routing service; a refused edit changes nothing and says why, so the
//! editor can show it where the user acted.

use thiserror::Error;

use super::geometry::is_finite;
use super::layout::auto_layout;
use super::taps::twin_at;
use crate::audio_routing::commands::RoutingCommand;
use crate::audio_routing::effects::Effect;
use crate::audio_routing::ids::{ConnectionId, GroupId, ProcessorId};
use crate::audio_routing::limits::{
    is_valid_gain, is_valid_name, MAX_CONNECTIONS, MAX_GROUPS, MAX_NAME_CHARS,
};
use crate::audio_routing::model::{
    Bus, Connection, Input, NodeGroup, NodeRef, Point, Processor, ProcessorKind, Rgb,
    RoutingDocument, Strip, TapPoint, Track,
};
use crate::audio_routing::validate::{validate, RoutingIssue};

/// The colour of a new group.
pub const GROUP_COLOR: Rgb = Rgb::new(0x5b, 0x8d, 0xef);

/// Why the editor refused an edit. The document is unchanged.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum EditError {
    /// The node does not exist.
    #[error("{0} does not exist")]
    UnknownNode(NodeRef),
    /// The connection does not exist.
    #[error("{0} does not exist")]
    UnknownConnection(ConnectionId),
    /// The group does not exist.
    #[error("{0} does not exist")]
    UnknownGroup(GroupId),
    /// A link from a node to itself.
    #[error("a node cannot feed itself")]
    SameNode,
    /// A link into an input, which receives nothing.
    #[error("an input does not receive signal")]
    IntoInput,
    /// A connection already joins the two nodes.
    #[error("{0} already joins these nodes; duplicate it to read the source at another point")]
    Duplicate(ConnectionId),
    /// Another link between the same nodes reads the source at that point
    /// (ADR-0352).
    #[error("{0} already reads the source at that point")]
    SameTap(ConnectionId),
    /// The links between the two nodes read every point of the source.
    #[error("the links between these nodes already read the source at every point")]
    EveryTapRead,
    /// The link would close a feedback loop.
    #[error("this link would make a feedback loop")]
    Feedback,
    /// A limit of the document is reached.
    #[error("at most {limit} {what} are allowed")]
    TooMany {
        /// What there are too many of.
        what: &'static str,
        /// The limit.
        limit: usize,
    },
    /// A gain outside silence to +24 dB.
    #[error("the gain must be from silence to +24 dB")]
    InvalidGain,
    /// A name that is empty, too long or has control characters.
    #[error("a name has 1 to {MAX_NAME_CHARS} characters and no control character")]
    InvalidName,
    /// The node always has a colour (buses and tracks), so it cannot be
    /// left without one.
    #[error("{0} always has a colour")]
    ColorRequired(NodeRef),
    /// The node has no fader to mute (processors).
    #[error("{0} has no fader to mute")]
    NoStrip(NodeRef),
    /// Nothing to act on.
    #[error("nothing is selected")]
    Empty,
    /// The link would make the routing invalid for this reason, which
    /// the routing did not have before.
    #[error(transparent)]
    Invalid(Box<RoutingIssue>),
}

/// Move nodes, as one step. Unknown nodes, non-finite positions and
/// nodes already there are left out; `None` when nothing moves.
#[must_use]
pub fn move_command(
    document: &RoutingDocument,
    moves: &[(NodeRef, Point)],
) -> Option<RoutingCommand> {
    let commands: Vec<RoutingCommand> = moves
        .iter()
        .filter(|(node, at)| document.contains(*node) && is_finite(*at))
        .filter(|(node, at)| {
            document
                .editor
                .positions
                .iter()
                .find(|(n, _)| n == node)
                .is_none_or(|(_, p)| p != at)
        })
        .map(|(node, at)| RoutingCommand::MoveNode {
            node: *node,
            position: *at,
        })
        .collect();
    (!commands.is_empty()).then_some(RoutingCommand::Batch(commands))
}

/// Lay out every node automatically ([`auto_layout`]), as one step;
/// `None` when every node is already there.
#[must_use]
pub fn layout_command(document: &RoutingDocument) -> Option<RoutingCommand> {
    let mut editor = document.editor.clone();
    editor.positions = auto_layout(document);
    (editor != document.editor).then(|| RoutingCommand::SetEditor(Box::new(editor)))
}

/// Whether a link from `from` to `to` may be drawn: both exist, it does
/// not enter an input or its own source, no connection joins the two
/// nodes yet, it closes no loop, the document has room for it, and it
/// brings no new [`validate`] issue (a monitoring bus feeding a recorded
/// track, a layout the link cannot carry): an invalid link is refused
/// while it is drawn, before it reaches the routing.
pub fn check_connect(
    document: &RoutingDocument,
    from: NodeRef,
    to: NodeRef,
) -> Result<(), EditError> {
    check_structure(document, from, to)?;
    let mut trial = document.clone();
    let command = trial.connect_command(from, to, TapPoint::PostFader);
    if command.apply(&mut trial).is_ok() {
        if let Err(issues) = validate(&trial) {
            let before = validate(document).err().unwrap_or_default();
            if let Some(issue) = issues.into_iter().find(|i| !before.contains(i)) {
                return Err(EditError::Invalid(Box::new(issue)));
            }
        }
    }
    Ok(())
}

fn check_structure(
    document: &RoutingDocument,
    from: NodeRef,
    to: NodeRef,
) -> Result<(), EditError> {
    for node in [from, to] {
        if !document.contains(node) {
            return Err(EditError::UnknownNode(node));
        }
    }
    if from == to {
        return Err(EditError::SameNode);
    }
    if matches!(to, NodeRef::Input(_)) {
        return Err(EditError::IntoInput);
    }
    if let Some(existing) = document
        .connections
        .iter()
        .find(|c| c.from == from && c.to == to)
    {
        return Err(EditError::Duplicate(existing.id));
    }
    if reaches(document, to, from) {
        return Err(EditError::Feedback);
    }
    if document.connections.len() >= MAX_CONNECTIONS {
        return Err(EditError::TooMany {
            what: "connections",
            limit: MAX_CONNECTIONS,
        });
    }
    Ok(())
}

/// Whether the connections lead from `start` to `target`.
fn reaches(document: &RoutingDocument, start: NodeRef, target: NodeRef) -> bool {
    let mut seen = vec![start];
    let mut stack = vec![start];
    while let Some(node) = stack.pop() {
        if node == target {
            return true;
        }
        for next in document
            .connections
            .iter()
            .filter(|c| c.from == node)
            .map(|c| c.to)
        {
            if !seen.contains(&next) {
                seen.push(next);
                stack.push(next);
            }
        }
    }
    false
}

/// A new post-fader link at unity from `from` to `to`, after
/// [`check_connect`]. Allocates the connection's identifier from
/// `document`.
pub fn connect_command(
    document: &mut RoutingDocument,
    from: NodeRef,
    to: NodeRef,
) -> Result<RoutingCommand, EditError> {
    check_connect(document, from, to)?;
    Ok(document.connect_command(from, to, TapPoint::PostFader))
}

/// Delete `nodes` (with their links) and `links`, as one step; `None`
/// when none of them exists.
#[must_use]
pub fn delete_command(
    document: &RoutingDocument,
    nodes: &[NodeRef],
    links: &[ConnectionId],
) -> Option<RoutingCommand> {
    let mut commands: Vec<RoutingCommand> = links
        .iter()
        .filter_map(|id| document.connection(*id))
        // A node's removal takes its links with it.
        .filter(|c| !nodes.contains(&c.from) && !nodes.contains(&c.to))
        .map(|c| RoutingCommand::Disconnect { connection: c.id })
        .collect();
    let mut removed: Vec<NodeRef> = Vec::new();
    for node in nodes {
        if document.contains(*node) && !removed.contains(node) {
            removed.push(*node);
            commands.push(RoutingCommand::Remove { node: *node });
        }
    }
    (!commands.is_empty()).then_some(RoutingCommand::Batch(commands))
}

fn update_connection(
    document: &RoutingDocument,
    id: ConnectionId,
    change: impl FnOnce(&mut Connection),
) -> Result<RoutingCommand, EditError> {
    let mut connection = document
        .connection(id)
        .ok_or(EditError::UnknownConnection(id))?
        .clone();
    change(&mut connection);
    Ok(RoutingCommand::UpdateConnection(Box::new(connection)))
}

/// The nodes the sidechain input `sidechain` can key: those whose effects
/// have a compressor, which is what listens to a key, and that no other
/// sidechain input keys; in the document's order.
#[must_use]
pub fn sidechain_targets(document: &RoutingDocument, sidechain: ProcessorId) -> Vec<NodeRef> {
    let taken: Vec<NodeRef> = document
        .processors
        .iter()
        .filter(|p| p.id != sidechain)
        .filter_map(|p| match p.kind {
            ProcessorKind::Sidechain { target } => target,
            _ => None,
        })
        .collect();
    document
        .nodes()
        .filter(|node| *node != NodeRef::Processor(sidechain) && !taken.contains(node))
        .filter(|node| {
            document.effects.get(node).is_some_and(|chain| {
                chain
                    .slots
                    .iter()
                    .any(|slot| matches!(slot.effect, Effect::Compressor(_)))
            })
        })
        .collect()
}

/// Make the sidechain input `sidechain` key `target`, or nothing.
/// Refused when the routing would not run: a loop, or a node another
/// sidechain input keys.
pub fn sidechain_command(
    document: &RoutingDocument,
    sidechain: ProcessorId,
    target: Option<NodeRef>,
) -> Result<RoutingCommand, EditError> {
    let node = NodeRef::Processor(sidechain);
    let processor = document
        .processor(sidechain)
        .filter(|p| matches!(p.kind, ProcessorKind::Sidechain { .. }))
        .ok_or(EditError::UnknownNode(node))?;
    let command = RoutingCommand::UpdateProcessor(Box::new(Processor {
        kind: ProcessorKind::Sidechain { target },
        ..processor.clone()
    }));
    brings_no_issue(document, &command)?;
    Ok(command)
}

/// Set the linear gain of a link.
pub fn link_gain_command(
    document: &RoutingDocument,
    id: ConnectionId,
    gain: f32,
) -> Result<RoutingCommand, EditError> {
    if !is_valid_gain(gain) {
        return Err(EditError::InvalidGain);
    }
    update_connection(document, id, |c| c.gain = gain)
}

/// Mute or unmute a link.
pub fn link_mute_command(
    document: &RoutingDocument,
    id: ConnectionId,
    muted: bool,
) -> Result<RoutingCommand, EditError> {
    update_connection(document, id, |c| c.muted = muted)
}

/// Make a link read its source before its effects, before its fader or
/// after it. Refused when another link between the same nodes reads that
/// point, or when the link's channel map does not fit the channels there.
pub fn link_tap_command(
    document: &RoutingDocument,
    id: ConnectionId,
    tap: TapPoint,
) -> Result<RoutingCommand, EditError> {
    if let Some(twin) = twin_at(document, id, tap) {
        return Err(EditError::SameTap(twin));
    }
    let command = update_connection(document, id, |c| c.tap = tap)?;
    brings_no_issue(document, &command)?;
    Ok(command)
}

/// Refuse `command` when it brings a [`validate`] issue `document` does
/// not have.
fn brings_no_issue(document: &RoutingDocument, command: &RoutingCommand) -> Result<(), EditError> {
    let mut trial = document.clone();
    if command.apply(&mut trial).is_ok() {
        if let Err(issues) = validate(&trial) {
            let before = validate(document).err().unwrap_or_default();
            if let Some(issue) = issues.into_iter().find(|i| !before.contains(i)) {
                return Err(EditError::Invalid(Box::new(issue)));
            }
        }
    }
    Ok(())
}

/// Give a node another colour: any input, bus, track or processor
/// (ADR-0182).
pub fn node_color_command(
    document: &RoutingDocument,
    node: NodeRef,
    color: Rgb,
) -> Result<RoutingCommand, EditError> {
    recolor(document, node, Some(color))
}

/// Leave an input or a processor without a colour of its own, drawn in
/// the neutral colour of its kind again (ADR-0182). A bus or a track
/// always keeps one.
pub fn clear_node_color_command(
    document: &RoutingDocument,
    node: NodeRef,
) -> Result<RoutingCommand, EditError> {
    recolor(document, node, None)
}

fn recolor(
    document: &RoutingDocument,
    node: NodeRef,
    color: Option<Rgb>,
) -> Result<RoutingCommand, EditError> {
    let missing = EditError::UnknownNode(node);
    match node {
        NodeRef::Input(id) => {
            let input = document.input(id).ok_or(missing)?;
            Ok(RoutingCommand::UpdateInput(Box::new(Input {
                color,
                ..input.clone()
            })))
        }
        NodeRef::Processor(id) => {
            let processor = document.processor(id).ok_or(missing)?;
            Ok(RoutingCommand::UpdateProcessor(Box::new(Processor {
                color,
                ..processor.clone()
            })))
        }
        NodeRef::Bus(id) => {
            let bus = document.bus(id).ok_or(missing)?;
            let color = color.ok_or(EditError::ColorRequired(node))?;
            Ok(RoutingCommand::UpdateBus(Box::new(Bus {
                color,
                ..bus.clone()
            })))
        }
        NodeRef::Track(id) => {
            let track = document.track(id).ok_or(missing)?;
            let color = color.ok_or(EditError::ColorRequired(node))?;
            Ok(RoutingCommand::UpdateTrack(Box::new(Track {
                color,
                ..track.clone()
            })))
        }
    }
}

/// Rename a node. The name is trimmed; the node keeps everything else.
pub fn rename_node_command(
    document: &RoutingDocument,
    node: NodeRef,
    name: &str,
) -> Result<RoutingCommand, EditError> {
    if !is_valid_name(name) {
        return Err(EditError::InvalidName);
    }
    let name = name.trim().to_owned();
    let missing = EditError::UnknownNode(node);
    Ok(match node {
        NodeRef::Input(id) => {
            let input = document.input(id).ok_or(missing)?;
            RoutingCommand::UpdateInput(Box::new(Input {
                name,
                ..input.clone()
            }))
        }
        NodeRef::Bus(id) => {
            let bus = document.bus(id).ok_or(missing)?;
            RoutingCommand::UpdateBus(Box::new(Bus {
                name,
                ..bus.clone()
            }))
        }
        NodeRef::Track(id) => {
            let track = document.track(id).ok_or(missing)?;
            RoutingCommand::UpdateTrack(Box::new(Track {
                name,
                ..track.clone()
            }))
        }
        NodeRef::Processor(id) => {
            let processor = document.processor(id).ok_or(missing)?;
            RoutingCommand::UpdateProcessor(Box::new(Processor {
                name,
                ..processor.clone()
            }))
        }
    })
}

/// Mute or unmute a node's strip, its fader, solo and pan kept.
pub fn node_mute_command(
    document: &RoutingDocument,
    node: NodeRef,
    muted: bool,
) -> Result<RoutingCommand, EditError> {
    match document.strip(node) {
        Some(strip) => Ok(RoutingCommand::SetStrip {
            node,
            strip: Strip { muted, ..strip },
        }),
        None if document.contains(node) => Err(EditError::NoStrip(node)),
        None => Err(EditError::UnknownNode(node)),
    }
}

/// Put `nodes` in a new expanded group named `name`. They leave any
/// group they were in; a group left empty is removed. Allocates the
/// group's identifier from `document`.
pub fn group_command(
    document: &mut RoutingDocument,
    nodes: &[NodeRef],
    name: &str,
) -> Result<RoutingCommand, EditError> {
    if !is_valid_name(name) {
        return Err(EditError::InvalidName);
    }
    let mut members: Vec<NodeRef> = Vec::new();
    for node in nodes {
        if !document.contains(*node) {
            return Err(EditError::UnknownNode(*node));
        }
        if !members.contains(node) {
            members.push(*node);
        }
    }
    if members.is_empty() {
        return Err(EditError::Empty);
    }
    let mut editor = document.editor.clone();
    for group in &mut editor.groups {
        group.nodes.retain(|n| !members.contains(n));
    }
    editor.groups.retain(|g| !g.nodes.is_empty());
    if editor.groups.len() >= MAX_GROUPS {
        return Err(EditError::TooMany {
            what: "groups",
            limit: MAX_GROUPS,
        });
    }
    editor.groups.push(NodeGroup {
        id: GroupId::from_raw(document.allocate_id()),
        name: name.trim().to_owned(),
        nodes: members,
        collapsed: false,
        color: GROUP_COLOR,
    });
    Ok(RoutingCommand::SetEditor(Box::new(editor)))
}

fn change_group(
    document: &RoutingDocument,
    group: GroupId,
    change: impl FnOnce(&mut Vec<NodeGroup>, usize),
) -> Result<RoutingCommand, EditError> {
    let mut editor = document.editor.clone();
    let index = editor
        .groups
        .iter()
        .position(|g| g.id == group)
        .ok_or(EditError::UnknownGroup(group))?;
    change(&mut editor.groups, index);
    Ok(RoutingCommand::SetEditor(Box::new(editor)))
}

/// Remove a group; its members stay where they are.
pub fn ungroup_command(
    document: &RoutingDocument,
    group: GroupId,
) -> Result<RoutingCommand, EditError> {
    change_group(document, group, |groups, i| {
        groups.remove(i);
    })
}

/// Collapse a group into one box, or expand it.
pub fn collapse_command(
    document: &RoutingDocument,
    group: GroupId,
    collapsed: bool,
) -> Result<RoutingCommand, EditError> {
    change_group(document, group, |groups, i| groups[i].collapsed = collapsed)
}

/// Rename a group.
pub fn rename_group_command(
    document: &RoutingDocument,
    group: GroupId,
    name: &str,
) -> Result<RoutingCommand, EditError> {
    if !is_valid_name(name) {
        return Err(EditError::InvalidName);
    }
    change_group(document, group, |groups, i| {
        name.trim().clone_into(&mut groups[i].name);
    })
}

/// Give a group another colour.
pub fn group_color_command(
    document: &RoutingDocument,
    group: GroupId,
    color: Rgb,
) -> Result<RoutingCommand, EditError> {
    change_group(document, group, |groups, i| groups[i].color = color)
}

#[cfg(test)]
// Positions on the grid and simple fractions are exact.
#[allow(clippy::float_cmp)]
mod tests {
    use super::*;
    use crate::audio_routing::defaults::default_document;
    use crate::audio_routing::model::{BusKind, ProcessorKind};
    use crate::audio_routing::node_editor::geometry::point;
    use crate::audio_routing::validate::validate;
    use crate::audio_routing::ChannelLayout;

    /// Apply `command`, check its inverse gives the document back, and
    /// leave it applied.
    fn round_trip(document: &mut RoutingDocument, command: &RoutingCommand) {
        let before = document.clone();
        let inverse = command.apply(document).expect("applies");
        let after = document.clone();
        let redo = inverse.apply(document).expect("undoes");
        assert_eq!(*document, before, "undo gives the document back");
        redo.apply(document).expect("redoes");
        assert_eq!(*document, after, "redo gives the edit back");
    }

    #[test]
    fn moves_are_one_step_and_skip_what_does_not_move() {
        let mut document = default_document();
        let input = NodeRef::Input(document.inputs[0].id);
        let master = NodeRef::Bus(document.master().unwrap().id);
        let command = move_command(
            &document,
            &[(input, point(16.0, 32.0)), (master, point(f32::NAN, 0.0))],
        )
        .unwrap();
        round_trip(&mut document, &command);
        let at = |document: &RoutingDocument, node| {
            document
                .editor
                .positions
                .iter()
                .find(|(n, _)| *n == node)
                .map(|(_, p)| *p)
        };
        assert_eq!(at(&document, input), Some(point(16.0, 32.0)));
        assert_eq!(
            at(&document, master),
            Some(point(320.0, 0.0)),
            "not finite: left out"
        );
        assert_eq!(move_command(&document, &[(input, point(16.0, 32.0))]), None);
        validate(&document).expect("still valid");
    }

    #[test]
    fn auto_layout_is_one_step() {
        let mut document = default_document();
        let command = layout_command(&document).unwrap();
        round_trip(&mut document, &command);
        assert_eq!(document.editor.positions.len(), document.nodes().count());
        assert_eq!(layout_command(&document), None);
        validate(&document).expect("still valid");
    }

    #[test]
    fn invalid_links_are_refused_with_the_reason() {
        let mut document = default_document();
        let input = NodeRef::Input(document.inputs[0].id);
        let master = NodeRef::Bus(document.master().unwrap().id);
        let track = NodeRef::Track(document.tracks[0].id);
        assert_eq!(
            check_connect(&document, master, master),
            Err(EditError::SameNode)
        );
        assert_eq!(
            check_connect(&document, master, input),
            Err(EditError::IntoInput)
        );
        let existing = document
            .connections
            .iter()
            .find(|c| c.from == input && c.to == master)
            .map(|c| c.id)
            .expect("the default routing feeds the master");
        assert_eq!(
            check_connect(&document, input, master),
            Err(EditError::Duplicate(existing))
        );
        // Master feeds the track: the track feeding the master is a loop.
        assert!(document
            .connections
            .iter()
            .any(|c| c.from == master && c.to == track));
        assert_eq!(
            check_connect(&document, track, master),
            Err(EditError::Feedback)
        );
        let ghost = NodeRef::Bus(crate::audio_routing::BusId::from_raw(9999));
        assert_eq!(
            check_connect(&document, ghost, master),
            Err(EditError::UnknownNode(ghost))
        );
        // A valid one.
        document
            .add_bus_command("Aux", BusKind::Aux, ChannelLayout::Stereo)
            .apply(&mut document)
            .unwrap();
        let aux = NodeRef::Bus(document.buses.last().unwrap().id);
        let command = connect_command(&mut document, input, aux).unwrap();
        round_trip(&mut document, &command);
        assert!(document
            .connections
            .iter()
            .any(|c| c.from == input && c.to == aux));
        validate(&document).expect("still valid");
    }

    #[test]
    fn deleting_takes_links_and_nodes_in_one_step() {
        let mut document = default_document();
        let track = NodeRef::Track(document.tracks[0].id);
        let into_track = document
            .connections
            .iter()
            .find(|c| c.to == track)
            .unwrap()
            .id;
        let other = document
            .connections
            .iter()
            .find(|c| c.to != track && c.from != track)
            .unwrap()
            .id;
        let command = delete_command(&document, &[track, track], &[into_track, other]).unwrap();
        let RoutingCommand::Batch(steps) = &command else {
            panic!("a batch");
        };
        assert_eq!(steps.len(), 2, "one disconnect, one removal");
        round_trip(&mut document, &command);
        assert!(!document.contains(track));
        assert!(document.connection(other).is_none());
        assert_eq!(delete_command(&document, &[track], &[other]), None);
    }

    #[test]
    fn links_take_gain_mute_and_tap() {
        let mut document = default_document();
        let id = document.connections[0].id;
        let gain = link_gain_command(&document, id, 0.5).unwrap();
        round_trip(&mut document, &gain);
        assert_eq!(document.connection(id).unwrap().gain, 0.5);
        assert_eq!(
            link_gain_command(&document, id, -1.0),
            Err(EditError::InvalidGain)
        );
        assert_eq!(
            link_gain_command(&document, id, f32::NAN),
            Err(EditError::InvalidGain)
        );
        let mute = link_mute_command(&document, id, true).unwrap();
        round_trip(&mut document, &mute);
        assert!(document.connection(id).unwrap().muted);
        let tap = link_tap_command(&document, id, TapPoint::PreFader).unwrap();
        round_trip(&mut document, &tap);
        assert_eq!(document.connection(id).unwrap().tap, TapPoint::PreFader);
        let ghost = ConnectionId::from_raw(9999);
        assert_eq!(
            link_mute_command(&document, ghost, true),
            Err(EditError::UnknownConnection(ghost))
        );
    }

    #[test]
    fn every_kind_of_node_takes_a_colour() {
        let mut document = default_document();
        let track = NodeRef::Track(document.tracks[0].id);
        let red = Rgb::new(255, 0, 0);
        let command = node_color_command(&document, track, red).unwrap();
        round_trip(&mut document, &command);
        assert_eq!(document.tracks[0].color, red);
        // An input starts with none and takes one.
        let input = NodeRef::Input(document.inputs[0].id);
        assert_eq!(document.color(input), None);
        let command = node_color_command(&document, input, red).unwrap();
        round_trip(&mut document, &command);
        assert_eq!(document.inputs[0].color, Some(red));
        assert_eq!(document.color(input), Some(red));
        // So does a processor, and nothing else of either changes.
        let add = document.add_processor_command(
            "Gain",
            openrecord_media_core::ChannelLayout::Stereo,
            crate::audio_routing::ProcessorKind::Gain { gain: 1.0 },
        );
        round_trip(&mut document, &add);
        let processor = NodeRef::Processor(document.processors[0].id);
        let before = document.processors[0].clone();
        let green = Rgb::new(0, 255, 0);
        let command = node_color_command(&document, processor, green).unwrap();
        round_trip(&mut document, &command);
        assert_eq!(document.processors[0].color, Some(green));
        assert_eq!(
            crate::audio_routing::Processor {
                color: None,
                ..document.processors[0].clone()
            },
            before
        );
        // Unknown nodes are refused.
        let ghost = NodeRef::Input(crate::audio_routing::InputId::from_raw(9999));
        assert_eq!(
            node_color_command(&document, ghost, red),
            Err(EditError::UnknownNode(ghost))
        );
    }

    #[test]
    fn inputs_and_processors_lose_their_colour_but_buses_and_tracks_keep_theirs() {
        let mut document = default_document();
        let input = NodeRef::Input(document.inputs[0].id);
        let red = Rgb::new(255, 0, 0);
        let command = node_color_command(&document, input, red).unwrap();
        round_trip(&mut document, &command);
        let command = clear_node_color_command(&document, input).unwrap();
        round_trip(&mut document, &command);
        assert_eq!(document.inputs[0].color, None);
        let master = NodeRef::Bus(document.master().unwrap().id);
        assert_eq!(
            clear_node_color_command(&document, master),
            Err(EditError::ColorRequired(master))
        );
        let track = NodeRef::Track(document.tracks[0].id);
        assert_eq!(
            clear_node_color_command(&document, track),
            Err(EditError::ColorRequired(track))
        );
    }

    #[test]
    fn groups_are_made_renamed_collapsed_and_removed() {
        let mut document = default_document();
        let a = NodeRef::Input(document.inputs[0].id);
        let b = NodeRef::Bus(document.master().unwrap().id);
        assert_eq!(
            group_command(&mut document, &[a], " "),
            Err(EditError::InvalidName)
        );
        assert_eq!(
            group_command(&mut document, &[], "G"),
            Err(EditError::Empty)
        );
        let command = group_command(&mut document, &[a, b, a], "Sources").unwrap();
        round_trip(&mut document, &command);
        let group = document.editor.groups[0].id;
        assert_eq!(document.editor.groups[0].nodes, vec![a, b]);
        validate(&document).expect("still valid");
        // Grouping a member again moves it; the old group keeps the other.
        let again = group_command(&mut document, &[a], "Mic").unwrap();
        round_trip(&mut document, &again);
        assert_eq!(document.editor.groups.len(), 2);
        assert_eq!(document.editor.groups[0].nodes, vec![b]);
        // Each built from the document as it is when it is sent, as the
        // routing service's `edit_with` does.
        let command = collapse_command(&document, group, true).unwrap();
        round_trip(&mut document, &command);
        let command = rename_group_command(&document, group, "Bus").unwrap();
        round_trip(&mut document, &command);
        let command = group_color_command(&document, group, Rgb::new(1, 2, 3)).unwrap();
        round_trip(&mut document, &command);
        let g = &document.editor.groups[0];
        assert!(g.collapsed);
        assert_eq!((g.name.as_str(), g.color), ("Bus", Rgb::new(1, 2, 3)));
        let remove = ungroup_command(&document, group).unwrap();
        round_trip(&mut document, &remove);
        assert_eq!(document.editor.groups.len(), 1);
        assert_eq!(
            ungroup_command(&document, group),
            Err(EditError::UnknownGroup(group))
        );
        validate(&document).expect("still valid");
    }

    #[test]
    fn a_sidechain_input_keys_one_compressor_and_never_loops() {
        use crate::audio_routing::effects::{EffectChain, EffectKind};

        let mut document = default_document();
        let master = NodeRef::Bus(document.master().unwrap().id);
        let desktop = NodeRef::Input(document.inputs[0].id);
        let track = NodeRef::Track(document.tracks[1].id);
        let add = |document: &mut RoutingDocument| {
            let kind = ProcessorKind::Sidechain { target: None };
            let add = document.add_processor_command("Voice", ChannelLayout::Stereo, kind);
            add.apply(document).unwrap();
            document.processors.last().unwrap().id
        };
        let (voice, other) = (add(&mut document), add(&mut document));
        assert_eq!(sidechain_targets(&document, voice), []);
        let compressor = EffectChain::of(&[Effect::default_of(EffectKind::Compressor)]);
        let limiter = EffectChain::of(&[Effect::default_of(EffectKind::Limiter)]);
        document.effects.insert(master, compressor.clone());
        document.effects.insert(desktop, compressor);
        document.effects.insert(track, limiter);
        assert_eq!(sidechain_targets(&document, voice), [desktop, master]);

        let key = sidechain_command(&document, voice, Some(master)).unwrap();
        let inverse = key.apply(&mut document).unwrap();
        validate(&document).unwrap();
        // It is heard before the node it keys, and no link shows it.
        let order = validate(&document).unwrap().order().to_vec();
        let at = |node| order.iter().position(|n| *n == node).unwrap();
        assert!(at(NodeRef::Processor(voice)) < at(master));
        let scene = crate::audio_routing::node_editor::Scene::build(&document, &[]);
        assert!(scene
            .nodes()
            .iter()
            .any(|node| node.title == "Voice \u{2192} Master"));

        // The same node is not offered to another, nor taken by it.
        assert_eq!(sidechain_targets(&document, other), [desktop]);
        assert!(sidechain_command(&document, other, Some(master)).is_err());
        // Master into its own key is a loop; out of a key, nothing goes.
        let node = NodeRef::Processor(voice);
        assert!(check_connect(&document, master, node).is_err());
        assert!(check_connect(&document, node, track).is_err());
        assert!(check_connect(&document, desktop, node).is_ok());

        // The node removed, it keys nothing; one undo brings both back.
        let keyed = document.clone();
        let remove = RoutingCommand::Remove { node: master };
        let back = remove.apply(&mut document).unwrap();
        assert_eq!(
            document.processor(voice).unwrap().kind,
            ProcessorKind::Sidechain { target: None }
        );
        validate(&document).unwrap();
        back.apply(&mut document).unwrap();
        assert_eq!(document, keyed);
        inverse.apply(&mut document).unwrap();
        assert_eq!(sidechain_targets(&document, other), [desktop, master]);
        // Only a sidechain input keys.
        let gain = document.add_processor_command(
            "Gain",
            ChannelLayout::Stereo,
            ProcessorKind::Gain { gain: 1.0 },
        );
        gain.apply(&mut document).unwrap();
        let gain = document.processors.last().unwrap().id;
        assert!(sidechain_command(&document, gain, Some(master)).is_err());
    }

    #[test]
    fn nodes_are_renamed_and_muted_in_one_step_each() {
        let mut document = default_document();
        let add = document.add_processor_command(
            "Gain",
            ChannelLayout::Stereo,
            ProcessorKind::Gain { gain: 1.0 },
        );
        add.apply(&mut document).expect("a processor");
        let input = NodeRef::Input(document.inputs[0].id);
        let master = NodeRef::Bus(document.master().unwrap().id);
        let track = NodeRef::Track(document.tracks[0].id);
        let processor = NodeRef::Processor(document.processors[0].id);
        for (node, name) in [
            (input, "Desk"),
            (master, "Main"),
            (track, "Voice"),
            (processor, "Trim"),
        ] {
            let command = rename_node_command(&document, node, &format!("  {name} ")).unwrap();
            round_trip(&mut document, &command);
            let renamed = match node {
                NodeRef::Input(id) => document.input(id).map(|n| n.name.clone()),
                NodeRef::Bus(id) => document.bus(id).map(|n| n.name.clone()),
                NodeRef::Track(id) => document.track(id).map(|n| n.name.clone()),
                NodeRef::Processor(id) => document.processor(id).map(|n| n.name.clone()),
            };
            assert_eq!(renamed.as_deref(), Some(name));
        }
        assert_eq!(
            rename_node_command(&document, input, " "),
            Err(EditError::InvalidName)
        );
        let ghost = NodeRef::Track(crate::ids::AudioTrackId::from_raw(9999));
        assert_eq!(
            rename_node_command(&document, ghost, "Ghost"),
            Err(EditError::UnknownNode(ghost))
        );
        let strip = Strip {
            gain: 0.5,
            muted: false,
            solo: true,
            pan: -0.25,
        };
        RoutingCommand::SetStrip { node: track, strip }
            .apply(&mut document)
            .unwrap();
        let mute = node_mute_command(&document, track, true).unwrap();
        round_trip(&mut document, &mute);
        assert_eq!(
            document.strip(track),
            Some(Strip {
                muted: true,
                ..strip
            })
        );
        assert_eq!(
            node_mute_command(&document, processor, true),
            Err(EditError::NoStrip(processor))
        );
        assert_eq!(
            node_mute_command(&document, ghost, true),
            Err(EditError::UnknownNode(ghost))
        );
        validate(&document).expect("still valid");
    }
}
