//! The routing matrix of Simple mode: inputs as rows, tracks as columns
//! (TASK.md 6.1a, 6.1c).
//!
//! A cell is "on" when a direct connection joins the input to the track;
//! [`RoutingDocument::matrix_cell_command`] adds that connection, or
//! removes every one there is (two nodes may be joined by one per tap
//! point, ADR-0352, which the patchbay shows). The cell also lists the buses through which the input
//! already reaches the track (Desktop Audio reaches Track 1 through the
//! Master bus in the default document), so a view can show the indirect
//! path without the matrix editing it. Both modes edit the same document.

use std::collections::{BTreeMap, BTreeSet};

use super::commands::RoutingCommand;
use super::ids::{BusId, ConnectionId, InputId};
use super::model::{NodeRef, RoutingDocument, TapPoint};
use crate::ids::AudioTrackId;

/// One cell of the matrix.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MatrixCell {
    /// The direct connection from the input to the track, if any; the
    /// first when several read the input at different points.
    pub direct: Option<ConnectionId>,
    /// Buses on a path from the input to the track, in document order.
    pub via: Vec<BusId>,
}

impl MatrixCell {
    /// Whether the input reaches the track at all.
    #[must_use]
    pub fn reaches(&self) -> bool {
        self.direct.is_some() || !self.via.is_empty()
    }
}

/// The inputs × tracks view of a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutingMatrix {
    /// Rows, in document order.
    pub inputs: Vec<InputId>,
    /// Columns, in document order.
    pub tracks: Vec<AudioTrackId>,
    cells: Vec<MatrixCell>,
}

impl RoutingMatrix {
    /// The cell of `input` and `track`.
    #[must_use]
    pub fn cell(&self, input: InputId, track: AudioTrackId) -> Option<&MatrixCell> {
        let row = self.inputs.iter().position(|i| *i == input)?;
        let column = self.tracks.iter().position(|t| *t == track)?;
        self.cells.get(row * self.tracks.len() + column)
    }
}

fn reachable(from: NodeRef, outgoing: &BTreeMap<NodeRef, Vec<NodeRef>>) -> BTreeSet<NodeRef> {
    let mut seen = BTreeSet::new();
    let mut stack = vec![from];
    while let Some(node) = stack.pop() {
        for next in outgoing.get(&node).into_iter().flatten() {
            if seen.insert(*next) {
                stack.push(*next);
            }
        }
    }
    seen
}

impl RoutingDocument {
    /// The matrix view of this document.
    #[must_use]
    pub fn matrix(&self) -> RoutingMatrix {
        let mut outgoing: BTreeMap<NodeRef, Vec<NodeRef>> = BTreeMap::new();
        for connection in &self.connections {
            outgoing
                .entry(connection.from)
                .or_default()
                .push(connection.to);
        }
        let from_bus: BTreeMap<BusId, BTreeSet<NodeRef>> = self
            .buses
            .iter()
            .map(|b| (b.id, reachable(NodeRef::Bus(b.id), &outgoing)))
            .collect();
        let mut cells = Vec::with_capacity(self.inputs.len() * self.tracks.len());
        for input in &self.inputs {
            let from_input = reachable(NodeRef::Input(input.id), &outgoing);
            for track in &self.tracks {
                let target = NodeRef::Track(track.id);
                let direct = self
                    .connections
                    .iter()
                    .find(|c| c.from == NodeRef::Input(input.id) && c.to == target)
                    .map(|c| c.id);
                let via = self
                    .buses
                    .iter()
                    .filter(|b| {
                        from_input.contains(&NodeRef::Bus(b.id))
                            && from_bus.get(&b.id).is_some_and(|r| r.contains(&target))
                    })
                    .map(|b| b.id)
                    .collect();
                cells.push(MatrixCell { direct, via });
            }
        }
        RoutingMatrix {
            inputs: self.inputs.iter().map(|i| i.id).collect(),
            tracks: self.tracks.iter().map(|t| t.id).collect(),
            cells,
        }
    }

    /// The command that turns the direct connection from `input` to
    /// `track` on or off, or `None` when the cell already is. A new
    /// connection is post-fader at unity gain.
    pub fn matrix_cell_command(
        &mut self,
        input: InputId,
        track: AudioTrackId,
        on: bool,
    ) -> Option<RoutingCommand> {
        let from = NodeRef::Input(input);
        let to = NodeRef::Track(track);
        let mut existing: Vec<RoutingCommand> = self
            .connections
            .iter()
            .filter(|c| c.from == from && c.to == to)
            .map(|c| RoutingCommand::Disconnect { connection: c.id })
            .collect();
        match (existing.len(), on) {
            (0, true) => Some(self.connect_command(from, to, TapPoint::PostFader)),
            (0, false) | (_, true) => None,
            (1, false) => existing.pop(),
            (_, false) => Some(RoutingCommand::Batch(existing)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_routing::defaults::default_document;
    use crate::audio_routing::model::InputKind;
    use crate::audio_routing::validate::validate;

    #[test]
    fn the_default_matrix_shows_desktop_audio_on_track_one_through_master() {
        let document = default_document();
        let matrix = document.matrix();
        let desktop = document.inputs[0].id;
        assert_eq!(matrix.inputs, vec![desktop]);
        assert_eq!(matrix.tracks.len(), 6);
        let first = matrix.cell(desktop, matrix.tracks[0]).unwrap();
        assert_eq!(first.direct, None);
        assert_eq!(first.via, vec![document.master().unwrap().id]);
        assert!(first.reaches());
        for track in &matrix.tracks[1..] {
            assert!(!matrix.cell(desktop, *track).unwrap().reaches());
        }
    }

    #[test]
    fn a_cell_turned_off_leaves_no_link_that_reads_another_point() {
        let mut document = default_document();
        let (desktop, track) = (document.inputs[0].id, document.tracks[1].id);
        let on = document.matrix_cell_command(desktop, track, true).unwrap();
        on.apply(&mut document).unwrap();
        let link = document.connections.last().unwrap().id;
        crate::audio_routing::node_editor::duplicate_links_command(&mut document, &[link])
            .unwrap()
            .unwrap()
            .apply(&mut document)
            .unwrap();
        assert_eq!(
            document.matrix().cell(desktop, track).unwrap().direct,
            Some(link)
        );
        let before = document.clone();
        let off = document.matrix_cell_command(desktop, track, false).unwrap();
        let undo = off.apply(&mut document).unwrap();
        assert!(!document.matrix().cell(desktop, track).unwrap().reaches());
        undo.apply(&mut document).unwrap();
        assert_eq!(document, before);
    }

    #[test]
    fn one_input_can_be_assigned_to_several_tracks() {
        let mut document = default_document();
        let add = document.add_input_command("Game", InputKind::DefaultLoopback);
        add.apply(&mut document).unwrap();
        let game = document.inputs[1].id;
        let tracks: Vec<AudioTrackId> = document.tracks.iter().map(|t| t.id).collect();
        for track in &tracks[1..4] {
            let command = document.matrix_cell_command(game, *track, true).unwrap();
            command.apply(&mut document).unwrap();
        }
        assert_eq!(document.matrix_cell_command(game, tracks[1], true), None);
        validate(&document).unwrap();
        let matrix = document.matrix();
        let on: Vec<bool> = tracks
            .iter()
            .map(|t| matrix.cell(game, *t).unwrap().direct.is_some())
            .collect();
        assert_eq!(on, [false, true, true, true, false, false]);

        let off = document
            .matrix_cell_command(game, tracks[2], false)
            .unwrap();
        off.apply(&mut document).unwrap();
        assert!(document
            .matrix()
            .cell(game, tracks[2])
            .unwrap()
            .direct
            .is_none());
        assert_eq!(document.matrix_cell_command(game, tracks[2], false), None);
    }
}
