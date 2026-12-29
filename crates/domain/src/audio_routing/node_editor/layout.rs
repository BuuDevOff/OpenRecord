//! Automatic layout: nodes in columns by their distance from the inputs,
//! ordered in each column to cross fewer links.
//!
//! The layout is deterministic (the same document always gives the same
//! positions) and finishes on any draft, including one whose links form
//! a loop: a node caught in a loop is placed one column after the nodes
//! it hears that are already placed.

use std::collections::BTreeMap;

use super::geometry::{add, point, LinkCurve};
use super::scene::{NODE_HEIGHT, NODE_WIDTH, PORT_OFFSET};
use super::snap::GRID;
use crate::audio_routing::model::{NodeRef, Point, RoutingDocument};

/// Horizontal space between two columns.
pub const COLUMN_GAP: f32 = 6.0 * GRID;
/// Vertical space between two nodes of a column.
pub const ROW_GAP: f32 = GRID;
/// Pieces a link is cut into to see which heights it crosses a column at.
const CROSSING_STEPS: u8 = 32;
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
    let floors = floors(&nodes);
    let mut columns = columns(&successors, &predecessors, &floors);
    // What nothing leaves is a destination: the tracks line up on the
    // right, whatever the way to them.
    let last = columns.iter().copied().max().unwrap_or(0);
    for (index, (node, column)) in nodes.iter().zip(&mut columns).enumerate() {
        if matches!(node, NodeRef::Track(_)) && successors[index].is_empty() {
            *column = last;
        }
    }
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
    let positions = place(&order, &columns, &successors);
    nodes.into_iter().zip(positions).collect()
}

/// Where every node goes: each column from the top down in its `order`,
/// past the links that cross it, so that no link runs behind a box it
/// does not join and seems to.
fn place(order: &[Vec<usize>], columns: &[usize], successors: &[Vec<usize>]) -> Vec<Point> {
    let step = NODE_HEIGHT + ROW_GAP;
    let mut positions = vec![point(0.0, 0.0); columns.len()];
    for (column, members) in order.iter().enumerate() {
        for (row, &node) in members.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // At most MAX_NODES.
            let at = point(column as f32 * (NODE_WIDTH + COLUMN_GAP), row as f32 * step);
            positions[node] = at;
        }
    }
    for (column, members) in order.iter().enumerate() {
        let Some(&first) = members.first() else {
            continue;
        };
        let left = positions[first].x;
        let mut crossed = Vec::new();
        for (from, targets) in successors.iter().enumerate() {
            for &to in targets {
                if columns[from] < column && column < columns[to] {
                    let link = LinkCurve::between(
                        add(positions[from], point(NODE_WIDTH, PORT_OFFSET)),
                        add(positions[to], point(0.0, PORT_OFFSET)),
                    );
                    crossed.extend(heights(&link, left));
                }
            }
        }
        let mut y = 0.0;
        for &node in members {
            while crossed.iter().any(|&(top, bottom)| {
                let clear = GRID / 2.0;
                top < y + NODE_HEIGHT + clear && bottom > y - clear
            }) {
                y += GRID;
            }
            positions[node].y = y;
            y += step;
        }
    }
    positions
}

/// Between which heights `link` runs, piece by piece, over the boxes of
/// the column at `left`.
fn heights(link: &LinkCurve, left: f32) -> Vec<(f32, f32)> {
    let points: Vec<Point> = (0..=CROSSING_STEPS)
        .map(|step| link.at(f32::from(step) / f32::from(CROSSING_STEPS)))
        .collect();
    points
        .windows(2)
        .filter(|pair| pair[1].x >= left && pair[0].x <= left + NODE_WIDTH)
        .map(|pair| (pair[0].y.min(pair[1].y), pair[0].y.max(pair[1].y)))
        .collect()
}

/// The first column each node may take: only sources start on the left,
/// and the tracks come after the mixes.
fn floors(nodes: &[NodeRef]) -> Vec<usize> {
    let between = |node: &NodeRef| matches!(node, NodeRef::Bus(_) | NodeRef::Processor(_));
    let mixes = nodes.iter().any(between);
    let floor = |node: &NodeRef| match node {
        NodeRef::Input(_) => 0,
        NodeRef::Bus(_) | NodeRef::Processor(_) => 1,
        NodeRef::Track(_) => 1 + usize::from(mixes),
    };
    nodes.iter().map(floor).collect()
}

/// The column of every node: Kahn's order, where a node whose
/// predecessors are all placed goes one column after the last of them;
/// when only nodes in loops remain, the first of them in document order
/// is placed from the predecessors placed so far.
fn columns(successors: &[Vec<usize>], predecessors: &[Vec<usize>], floors: &[usize]) -> Vec<usize> {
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
            .unwrap_or(0)
            .max(floors[node]);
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
    use crate::audio_routing::node_editor::Scene;
    use crate::audio_routing::ChannelLayout;

    fn position(layout: &[(NodeRef, Point)], node: NodeRef) -> Point {
        layout.iter().find(|(n, _)| *n == node).expect("placed").1
    }

    #[test]
    fn sources_are_on_the_left_and_every_track_on_the_right() {
        let mut document = default_document();
        document
            .add_bus_command("Alone", BusKind::Aux, ChannelLayout::Stereo)
            .apply(&mut document)
            .unwrap();
        // Straight into a track, past the mixes.
        let input = NodeRef::Input(document.inputs[0].id);
        let direct = NodeRef::Track(document.tracks[1].id);
        document
            .connect_command(input, direct, TapPoint::PostFader)
            .apply(&mut document)
            .unwrap();
        let layout = auto_layout(&document);
        let x = |node| position(&layout, node).x;
        let right = layout.iter().map(|(_, p)| p.x).fold(0.0, f32::max);
        for track in &document.tracks {
            assert_eq!(x(NodeRef::Track(track.id)), right);
        }
        let alone = NodeRef::Bus(document.buses.last().unwrap().id);
        assert!(x(input) < x(alone) && x(alone) < right);
        // The link past the mixes runs behind none of them.
        document.editor.positions = layout;
        let scene = Scene::build(&document, &[]);
        for link in scene.links() {
            for t in 0..=100_u8 {
                let at = link.curve.at(f32::from(t) / 100.0);
                let boxes = scene.nodes().iter();
                let mut others =
                    boxes.filter(|b| b.item != link.from_item && b.item != link.to_item);
                assert!(others.all(|b| !b.rect.contains(at)), "{link:?}");
            }
        }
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
