//! Automatic layout: nodes in columns by their distance from the inputs,
//! ordered in each column to cross fewer links.
//!
//! The layout is deterministic (the same document always gives the same
//! positions) and finishes on any draft, including one whose links form
//! a loop: a node caught in a loop is placed one column after the nodes
//! it hears that are already placed.

use std::collections::BTreeMap;

use super::geometry::point;
use super::scene::{NODE_HEIGHT, NODE_WIDTH};
use super::snap::GRID;
use crate::audio_routing::model::{NodeRef, Point, RoutingDocument};

/// Horizontal space between two columns.
pub const COLUMN_GAP: f32 = 6.0 * GRID;
/// Vertical space between two nodes of a column.
pub const ROW_GAP: f32 = 2.0 * GRID;
/// Ordering passes over the columns, alternately forward and backward.
const SWEEPS: usize = 4;

/// A position for every node of `document`, in its order: the column of
/// a node is the length of the longest chain of links from an input to
/// it; inside a column, nodes are ordered by the mean place of their
/// neighbours. Every coordinate is on the grid.
#[must_use]
pub fn auto_layout(document: &RoutingDocument) -> Vec<(NodeRef, Point)> {
    let nodes: Vec<NodeRef> = document.nodes().collect();
    let index: BTreeMap<NodeRef, usize> = nodes.iter().enumerate().map(|(i, n)| (*n, i)).collect();
    let count = nodes.len();
    let mut successors = vec![Vec::new(); count];
    let mut predecessors = vec![Vec::new(); count];
    for connection in &document.connections {
        let (Some(&from), Some(&to)) = (index.get(&connection.from), index.get(&connection.to))
        else {
            continue;
        };
        if from != to && !successors[from].contains(&to) {
            successors[from].push(to);
            predecessors[to].push(from);
        }
    }
    let columns = columns(&successors, &predecessors);
    let width = columns.iter().copied().max().map_or(0, |c| c + 1);
    let mut order: Vec<Vec<usize>> = vec![Vec::new(); width];
    for (node, &column) in columns.iter().enumerate() {
        order[column].push(node);
    }
    for sweep in 0..SWEEPS {
        let (neighbours, range): (&[Vec<usize>], Vec<usize>) = if sweep % 2 == 0 {
            (&predecessors, (1..width).collect())
        } else {
            (&successors, (0..width.saturating_sub(1)).rev().collect())
        };
        for column in range {
            let rank = ranks(&order);
            let mut keyed: Vec<(f32, usize)> = order[column]
                .iter()
                .map(|&node| {
                    let placed: Vec<f32> = neighbours[node]
                        .iter()
                        .filter(|&&n| columns[n] != column)
                        .map(|&n| rank[n])
                        .collect();
                    #[allow(clippy::cast_precision_loss)] // At most MAX_NODES.
                    let key = if placed.is_empty() {
                        rank[node]
                    } else {
                        placed.iter().sum::<f32>() / placed.len() as f32
                    };
                    (key, node)
                })
                .collect();
            // Stable: ties keep the current order.
            keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
            order[column] = keyed.into_iter().map(|(_, node)| node).collect();
        }
    }
    let mut positions = vec![point(0.0, 0.0); count];
    for (column, members) in order.iter().enumerate() {
        for (row, &node) in members.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // At most MAX_NODES.
            let at = point(
                column as f32 * (NODE_WIDTH + COLUMN_GAP),
                row as f32 * (NODE_HEIGHT + ROW_GAP),
            );
            positions[node] = at;
        }
    }
    nodes.into_iter().zip(positions).collect()
}

/// The column of every node: Kahn's order, where a node whose
/// predecessors are all placed goes one column after the last of them;
/// when only nodes in loops remain, the first of them in document order
/// is placed from the predecessors placed so far.
fn columns(successors: &[Vec<usize>], predecessors: &[Vec<usize>]) -> Vec<usize> {
    let count = successors.len();
    let mut waiting: Vec<usize> = predecessors.iter().map(Vec::len).collect();
    let mut placed = vec![false; count];
    let mut column = vec![0_usize; count];
    let mut ready: std::collections::VecDeque<usize> =
        (0..count).filter(|&n| waiting[n] == 0).collect();
    for _ in 0..count {
        let node = match ready.pop_front() {
            Some(node) => node,
            // Only loops remain: break one.
            None => match (0..count).find(|&n| !placed[n]) {
                Some(node) => node,
                None => break,
            },
        };
        if placed[node] {
            continue;
        }
        placed[node] = true;
        column[node] = predecessors[node]
            .iter()
            .filter(|&&p| placed[p])
            .map(|&p| column[p] + 1)
            .max()
            .unwrap_or(0);
        for &next in &successors[node] {
            waiting[next] = waiting[next].saturating_sub(1);
            if waiting[next] == 0 && !placed[next] {
                ready.push_back(next);
            }
        }
    }
    column
}

fn ranks(order: &[Vec<usize>]) -> Vec<f32> {
    let count = order.iter().map(Vec::len).sum();
    let mut rank = vec![0.0; count];
    for members in order {
        for (row, &node) in members.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // At most MAX_NODES.
            let row = row as f32;
            rank[node] = row;
        }
    }
    rank
}

#[cfg(test)]
// Positions on the grid and simple fractions are exact.
#[allow(clippy::float_cmp)]
mod tests {
    use super::*;
    use crate::audio_routing::defaults::default_document;
    use crate::audio_routing::model::{BusKind, TapPoint};
    use crate::audio_routing::ChannelLayout;

    fn position(layout: &[(NodeRef, Point)], node: NodeRef) -> Point {
        layout.iter().find(|(n, _)| *n == node).expect("placed").1
    }

    #[test]
    fn columns_follow_the_signal() {
        let document = default_document();
        let layout = auto_layout(&document);
        assert_eq!(layout.len(), document.nodes().count());
        for connection in &document.connections {
            assert!(
                position(&layout, connection.from).x < position(&layout, connection.to).x,
                "{connection:?}"
            );
        }
        for input in &document.inputs {
            assert_eq!(position(&layout, NodeRef::Input(input.id)).x, 0.0);
        }
        // On the grid, and no two nodes in the same place.
        for (i, (_, p)) in layout.iter().enumerate() {
            assert_eq!(p.x % GRID, 0.0);
            assert_eq!(p.y % GRID, 0.0);
            assert!(layout[i + 1..].iter().all(|(_, q)| q != p));
        }
        assert_eq!(auto_layout(&document), layout, "deterministic");
    }

    #[test]
    fn a_loop_still_lays_out() {
        let mut document = default_document();
        let a = document.add_bus_command("A", BusKind::Submix, ChannelLayout::Stereo);
        a.apply(&mut document).unwrap();
        let b = document.add_bus_command("B", BusKind::Submix, ChannelLayout::Stereo);
        b.apply(&mut document).unwrap();
        let a = NodeRef::Bus(document.buses[document.buses.len() - 2].id);
        let b = NodeRef::Bus(document.buses[document.buses.len() - 1].id);
        for (from, to) in [(a, b), (b, a)] {
            document
                .connect_command(from, to, TapPoint::PostFader)
                .apply(&mut document)
                .unwrap();
        }
        let layout = auto_layout(&document);
        assert_eq!(layout.len(), document.nodes().count());
        assert_ne!(position(&layout, a), position(&layout, b));
    }

    #[test]
    fn ordering_uncrosses_two_chains() {
        // in1 -> t2 and in2 -> t1, with t1 before t2 in the document: the
        // tracks swap rows so the two links do not cross.
        let mut document = RoutingDocument::empty();
        for name in ["In 1", "In 2"] {
            document
                .add_input_command(name, crate::audio_routing::InputKind::DefaultLoopback)
                .apply(&mut document)
                .unwrap();
        }
        for name in ["T1", "T2"] {
            document
                .add_track_command(name)
                .apply(&mut document)
                .unwrap();
        }
        let (in1, in2) = (
            NodeRef::Input(document.inputs[0].id),
            NodeRef::Input(document.inputs[1].id),
        );
        let (t1, t2) = (
            NodeRef::Track(document.tracks[0].id),
            NodeRef::Track(document.tracks[1].id),
        );
        for (from, to) in [(in1, t2), (in2, t1)] {
            document
                .connect_command(from, to, TapPoint::PostFader)
                .apply(&mut document)
                .unwrap();
        }
        let layout = auto_layout(&document);
        assert_eq!(position(&layout, t2).y, position(&layout, in1).y);
        assert_eq!(position(&layout, t1).y, position(&layout, in2).y);
        assert_eq!(auto_layout(&RoutingDocument::empty()).len(), 0);
    }
}
