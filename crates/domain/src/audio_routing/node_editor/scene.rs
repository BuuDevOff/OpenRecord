//! The geometry of a document in the editor: node boxes, their ports,
//! link curves and group frames, with hit-testing and viewport culling.
//!
//! A [`Scene`] is built once per change of the document (or of a drag in
//! progress) and kept: drawing and hit-testing read it, so the curves are
//! not recomputed per frame and both always agree.

use std::collections::BTreeMap;

use super::geometry::{point, LinkCurve, Rect};
use super::layout::{auto_layout, ROW_GAP};
use crate::audio_routing::ids::{ConnectionId, GroupId};
use crate::audio_routing::model::{
    Bus, BusKind, Connection, NodeRef, Point, Processor, ProcessorKind, Rgb, RoutingDocument,
    TapPoint,
};

/// Width of a node box.
pub const NODE_WIDTH: f32 = 176.0;
/// Height of a node box.
pub const NODE_HEIGHT: f32 = 48.0;
/// Height of the title band of a group frame.
pub const HEADER_HEIGHT: f32 = 24.0;
/// Distance from a node's top to its ports: its middle.
pub const PORT_OFFSET: f32 = 24.0;
/// Radius of a port's circle.
pub const PORT_RADIUS: f32 = 6.0;
/// Space between a group frame and its members.
pub const FRAME_PADDING: f32 = 16.0;

/// What a box of the editor stands for: one node, or a collapsed group
/// standing for its members.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Item {
    /// A node.
    Node(NodeRef),
    /// A collapsed group.
    Group(GroupId),
}

/// The kind of a box, for its look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NodeCategory {
    /// An input.
    Input,
    /// A bus of this role.
    Bus(BusKind),
    /// An output track.
    Track,
    /// A processing node.
    Processor,
    /// A collapsed group.
    Group,
}

/// A side of a box where links attach.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PortSide {
    /// The left port, where links arrive.
    Input,
    /// The right port, where links leave.
    Output,
}

/// Between two links that join the same nodes, where their curves bend.
const TWIN_SPACING: f32 = 28.0;

/// How far the curve of `connection` bends down from the straight way: 0
/// for the only link between its nodes; links that read the source at
/// several points (ADR-0352) part around it, in the order of the signal.
fn bend(document: &RoutingDocument, connection: &Connection) -> f32 {
    document
        .connections
        .iter()
        .filter(|c| c.id != connection.id && c.from == connection.from && c.to == connection.to)
        .map(|twin| {
            if twin.tap < connection.tap {
                TWIN_SPACING / 2.0
            } else {
                -TWIN_SPACING / 2.0
            }
        })
        .sum()
}

/// A box of the editor.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneNode {
    /// What it stands for.
    pub item: Item,
    /// Where it is, in canvas units.
    pub rect: Rect,
    /// Its title.
    pub title: String,
    /// Its kind.
    pub category: NodeCategory,
    /// The node's or group's own colour, when it has one.
    pub color: Option<Rgb>,
    /// Whether its fader is muted.
    pub muted: bool,
    /// Whether it has an input port: every node but an input does.
    pub has_input: bool,
    /// The nodes it stands for: itself, or a collapsed group's members.
    pub members: Vec<NodeRef>,
}

impl SceneNode {
    /// Centre of the input port, if it has one.
    #[must_use]
    pub fn input_port(&self) -> Option<Point> {
        self.has_input
            .then(|| point(self.rect.min.x, self.rect.min.y + PORT_OFFSET))
    }

    /// Centre of the output port.
    #[must_use]
    pub fn output_port(&self) -> Point {
        point(self.rect.max.x, self.rect.min.y + PORT_OFFSET)
    }

    /// Centre of the port on `side`, if it has one.
    #[must_use]
    pub fn port(&self, side: PortSide) -> Option<Point> {
        match side {
            PortSide::Input => self.input_port(),
            PortSide::Output => Some(self.output_port()),
        }
    }
}

/// A link of the editor.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneLink {
    /// The connection it draws.
    pub connection: ConnectionId,
    /// Source node.
    pub from: NodeRef,
    /// Destination node.
    pub to: NodeRef,
    /// The box it leaves.
    pub from_item: Item,
    /// The box it enters.
    pub to_item: Item,
    /// Its curve.
    pub curve: LinkCurve,
    /// Bounds of the curve, kept for culling and hit-testing.
    pub bounds: Rect,
    /// Linear gain of the connection.
    pub gain: f32,
    /// Whether the connection is muted.
    pub muted: bool,
    /// Signal read from the source.
    pub tap: TapPoint,
    /// The source's colour, when it has one: links take their source's
    /// colour, so a path can be followed.
    pub color: Option<Rgb>,
}

/// The frame drawn around an expanded group's members.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupFrame {
    /// The group.
    pub group: GroupId,
    /// The frame, around its members with a title band above them.
    pub rect: Rect,
    /// Its name.
    pub name: String,
    /// Its colour.
    pub color: Rgb,
    /// Its members.
    pub members: Vec<NodeRef>,
}

impl GroupFrame {
    /// The title band at the top of the frame, which selects the group.
    #[must_use]
    pub fn header(&self) -> Rect {
        Rect::new(self.rect.min, self.rect.width(), HEADER_HEIGHT)
    }
}

/// What is under a point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    /// A port: a drag from it draws a link.
    Port {
        /// The box.
        item: Item,
        /// Which port.
        side: PortSide,
    },
    /// A box.
    Node(Item),
    /// The title band of an expanded group's frame.
    Frame(GroupId),
    /// A link.
    Link(ConnectionId),
}

/// The editor's geometry of one document.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scene {
    nodes: Vec<SceneNode>,
    links: Vec<SceneLink>,
    frames: Vec<GroupFrame>,
    index: BTreeMap<Item, usize>,
    owner: BTreeMap<NodeRef, Item>,
    positions: BTreeMap<NodeRef, Point>,
}

impl Scene {
    /// The scene of `document`, with the nodes in `overrides` drawn at
    /// the given positions instead of their saved ones (a drag in
    /// progress). Nodes without a usable saved position are placed by
    /// [`auto_layout`], below the placed ones when there are any.
    #[must_use]
    pub fn build(document: &RoutingDocument, overrides: &[(NodeRef, Point)]) -> Self {
        let positions = positions(document, overrides);
        let mut owner: BTreeMap<NodeRef, Item> = BTreeMap::new();
        let mut frames = Vec::new();
        let mut group_nodes = Vec::new();
        for group in &document.editor.groups {
            let members: Vec<NodeRef> = group
                .nodes
                .iter()
                .copied()
                .filter(|n| positions.contains_key(n) && !owner.contains_key(n))
                .collect();
            let Some(first) = members.first() else {
                continue;
            };
            let boxes = members.iter().map(|n| node_rect(positions[n]));
            let bounds = Rect::bounds(boxes).unwrap_or_else(|| node_rect(positions[first]));
            if group.collapsed {
                let item = Item::Group(group.id);
                for member in &members {
                    owner.insert(*member, item);
                }
                group_nodes.push(SceneNode {
                    item,
                    rect: node_rect(bounds.min),
                    title: group.name.clone(),
                    category: NodeCategory::Group,
                    color: Some(group.color),
                    muted: false,
                    has_input: members.iter().any(|n| !matches!(n, NodeRef::Input(_))),
                    members,
                });
            } else {
                for member in &members {
                    owner.insert(*member, Item::Node(*member));
                }
                frames.push(GroupFrame {
                    group: group.id,
                    rect: Rect::from_corners(
                        point(
                            bounds.min.x - FRAME_PADDING,
                            bounds.min.y - FRAME_PADDING - HEADER_HEIGHT,
                        ),
                        point(bounds.max.x + FRAME_PADDING, bounds.max.y + FRAME_PADDING),
                    ),
                    name: group.name.clone(),
                    color: group.color,
                    members,
                });
            }
        }
        let mut nodes = Vec::new();
        for node in document.nodes() {
            let item = *owner.entry(node).or_insert(Item::Node(node));
            if item == Item::Node(node) {
                nodes.push(scene_node(document, node, positions[&node]));
            }
        }
        nodes.extend(group_nodes);
        let index: BTreeMap<Item, usize> =
            nodes.iter().enumerate().map(|(i, n)| (n.item, i)).collect();
        let mut links = Vec::new();
        for connection in &document.connections {
            let (Some(&from_item), Some(&to_item)) =
                (owner.get(&connection.from), owner.get(&connection.to))
            else {
                continue;
            };
            if from_item == to_item && matches!(from_item, Item::Group(_)) {
                // Inside a collapsed group: hidden with it.
                continue;
            }
            let start = nodes[index[&from_item]].output_port();
            let target = &nodes[index[&to_item]];
            let end = target
                .input_port()
                .unwrap_or(point(target.rect.min.x, start.y));
            let curve = LinkCurve::between(start, end).bent(bend(document, connection));
            links.push(SceneLink {
                connection: connection.id,
                from: connection.from,
                to: connection.to,
                from_item,
                to_item,
                curve,
                bounds: curve.bounds(),
                gain: connection.gain,
                muted: connection.muted,
                tap: connection.tap,
                color: node_color(document, connection.from),
            });
        }
        Self {
            nodes,
            links,
            frames,
            index,
            owner,
            positions,
        }
    }

    /// Every box, in drawing order (the last on top).
    #[must_use]
    pub fn nodes(&self) -> &[SceneNode] {
        &self.nodes
    }

    /// Every link.
    #[must_use]
    pub fn links(&self) -> &[SceneLink] {
        &self.links
    }

    /// The frames of expanded groups.
    #[must_use]
    pub fn frames(&self) -> &[GroupFrame] {
        &self.frames
    }

    /// The box of `item`.
    #[must_use]
    pub fn node(&self, item: Item) -> Option<&SceneNode> {
        self.index.get(&item).map(|&i| &self.nodes[i])
    }

    /// The link of `connection`.
    #[must_use]
    pub fn link(&self, connection: ConnectionId) -> Option<&SceneLink> {
        self.links.iter().find(|l| l.connection == connection)
    }

    /// The box that shows `node`: itself, or its collapsed group.
    #[must_use]
    pub fn owner(&self, node: NodeRef) -> Option<Item> {
        self.owner.get(&node).copied()
    }

    /// Where `node` is drawn (its own position, also inside a collapsed
    /// group).
    #[must_use]
    pub fn position(&self, node: NodeRef) -> Option<Point> {
        self.positions.get(&node).copied()
    }

    /// The bounds of every box, or `None` for an empty graph.
    #[must_use]
    pub fn bounds(&self) -> Option<Rect> {
        Rect::bounds(self.nodes.iter().map(|n| n.rect))
    }

    /// The boxes that touch `visible`, in drawing order.
    pub fn visible_nodes(&self, visible: Rect) -> impl Iterator<Item = &SceneNode> + '_ {
        self.nodes
            .iter()
            .filter(move |n| n.rect.intersects(&visible))
    }

    /// The links whose curve may cross `visible`.
    pub fn visible_links(&self, visible: Rect) -> impl Iterator<Item = &SceneLink> + '_ {
        self.links
            .iter()
            .filter(move |l| l.bounds.intersects(&visible))
    }

    /// The frames that touch `visible`.
    pub fn visible_frames(&self, visible: Rect) -> impl Iterator<Item = &GroupFrame> + '_ {
        self.frames
            .iter()
            .filter(move |f| f.rect.intersects(&visible))
    }

    /// What is at canvas point `p`, `tolerance` canvas units around it:
    /// a port first, then a box (the top one), a group's title band, and
    /// the nearest link.
    #[must_use]
    pub fn hit(&self, p: Point, tolerance: f32) -> Option<Hit> {
        let reach = PORT_RADIUS + tolerance;
        for node in self.nodes.iter().rev() {
            for side in [PortSide::Output, PortSide::Input] {
                if let Some(port) = node.port(side) {
                    if (p.x - port.x).hypot(p.y - port.y) <= reach {
                        return Some(Hit::Port {
                            item: node.item,
                            side,
                        });
                    }
                }
            }
        }
        if let Some(node) = self.nodes.iter().rev().find(|n| n.rect.contains(p)) {
            return Some(Hit::Node(node.item));
        }
        if let Some(frame) = self.frames.iter().rev().find(|f| f.header().contains(p)) {
            return Some(Hit::Frame(frame.group));
        }
        self.links
            .iter()
            .filter(|l| l.bounds.inflate(tolerance).contains(p))
            .map(|l| (l.curve.distance(p), l.connection))
            .filter(|(distance, _)| *distance <= tolerance)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, connection)| Hit::Link(connection))
    }

    /// The boxes that touch `rect`, for a selection rectangle.
    #[must_use]
    pub fn items_in(&self, rect: Rect) -> Vec<Item> {
        self.nodes
            .iter()
            .filter(|n| n.rect.intersects(&rect))
            .map(|n| n.item)
            .collect()
    }

    /// The links wholly inside `rect` (checked at 17 points along the
    /// curve, its ends included).
    #[must_use]
    pub fn links_in(&self, rect: Rect) -> Vec<ConnectionId> {
        self.links
            .iter()
            .filter(|l| rect.intersects(&l.bounds))
            .filter(|l| (0..=16_u8).all(|s| rect.contains(l.curve.at(f32::from(s) / 16.0))))
            .map(|l| l.connection)
            .collect()
    }
}

/// The box of a node at `origin`.
#[must_use]
pub fn node_rect(origin: Point) -> Rect {
    Rect::new(origin, NODE_WIDTH, NODE_HEIGHT)
}

fn positions(
    document: &RoutingDocument,
    overrides: &[(NodeRef, Point)],
) -> BTreeMap<NodeRef, Point> {
    let mut positions: BTreeMap<NodeRef, Point> = document
        .editor
        .positions
        .iter()
        .filter(|(node, p)| document.contains(*node) && super::geometry::is_finite(*p))
        .map(|(node, p)| (*node, *p))
        .collect();
    let missing: Vec<NodeRef> = document
        .nodes()
        .filter(|n| !positions.contains_key(n))
        .collect();
    if !missing.is_empty() {
        let placed = Rect::bounds(positions.values().map(|p| node_rect(*p)));
        let layout = auto_layout(document);
        let below = placed.map_or(0.0, |b| b.max.y + ROW_GAP);
        let top = layout
            .iter()
            .filter(|(n, _)| missing.contains(n))
            .map(|(_, p)| p.y)
            .fold(f32::INFINITY, f32::min);
        let shift = if placed.is_some() { below - top } else { 0.0 };
        for (node, p) in layout {
            if missing.contains(&node) {
                positions.insert(node, point(p.x, p.y + shift));
            }
        }
    }
    for (node, p) in overrides {
        if positions.contains_key(node) && super::geometry::is_finite(*p) {
            positions.insert(*node, *p);
        }
    }
    positions
}

fn node_color(document: &RoutingDocument, node: NodeRef) -> Option<Rgb> {
    document.color(node)
}

/// The title of a processor: its name, and for a sidechain input the node
/// it keys, which no link shows.
fn processor_title(document: &RoutingDocument, processor: &Processor) -> String {
    let keyed = match processor.kind {
        ProcessorKind::Sidechain { target } => target.and_then(|node| document.name_of(node)),
        _ => None,
    };
    match keyed {
        Some(keyed) => format!("{} \u{2192} {keyed}", processor.name),
        None => processor.name.clone(),
    }
}

/// The title of a bus: its name, and for a device output the device it
/// plays on, which no link shows.
fn bus_title(document: &RoutingDocument, bus: &Bus) -> String {
    let device = document
        .device_output(bus.id)
        .and_then(|device| device.name_hint.as_deref());
    match device {
        Some(device) => format!("{} \u{2192} {device}", bus.name),
        None => bus.name.clone(),
    }
}

fn scene_node(document: &RoutingDocument, node: NodeRef, at: Point) -> SceneNode {
    let (title, category) = match node {
        NodeRef::Input(id) => (
            document.input(id).map(|i| i.name.clone()),
            NodeCategory::Input,
        ),
        NodeRef::Bus(id) => {
            let bus = document.bus(id);
            (
                bus.map(|b| bus_title(document, b)),
                NodeCategory::Bus(bus.map_or(BusKind::Submix, |b| b.kind)),
            )
        }
        NodeRef::Track(id) => (
            document.track(id).map(|t| t.name.clone()),
            NodeCategory::Track,
        ),
        NodeRef::Processor(id) => (
            document.processor(id).map(|p| processor_title(document, p)),
            NodeCategory::Processor,
        ),
    };
    SceneNode {
        item: Item::Node(node),
        rect: node_rect(at),
        title: title.unwrap_or_default(),
        category,
        color: node_color(document, node),
        muted: document.strip(node).is_some_and(|s| s.muted),
        has_input: !matches!(node, NodeRef::Input(_)),
        members: vec![node],
    }
}

#[cfg(test)]
// Positions on the grid and simple fractions are exact.
#[allow(clippy::float_cmp)]
mod tests {
    use super::*;
    use crate::audio_routing::defaults::default_document;
    use crate::audio_routing::model::NodeGroup;

    fn placed() -> RoutingDocument {
        let mut document = default_document();
        document.editor.positions = auto_layout(&document);
        document
    }

    #[test]
    fn every_node_and_link_is_drawn() {
        let document = default_document();
        let scene = Scene::build(&document, &[]);
        assert_eq!(scene.nodes().len(), document.nodes().count());
        assert_eq!(scene.links().len(), document.connections.len());
        for link in scene.links() {
            let from = scene.node(link.from_item).unwrap();
            let to = scene.node(link.to_item).unwrap();
            assert_eq!(link.curve.from, from.output_port());
            assert_eq!(Some(link.curve.to), to.input_port());
        }
        // Inputs have no input port.
        let input = Item::Node(NodeRef::Input(document.inputs[0].id));
        assert_eq!(scene.node(input).unwrap().input_port(), None);
    }

    #[test]
    fn unplaced_nodes_go_below_the_placed_ones() {
        let mut document = placed();
        let bottom = Scene::build(&document, &[]).bounds().unwrap().max.y;
        document
            .add_bus_command(
                "New",
                BusKind::Aux,
                crate::audio_routing::ChannelLayout::Stereo,
            )
            .apply(&mut document)
            .unwrap();
        let bus = NodeRef::Bus(document.buses.last().unwrap().id);
        let scene = Scene::build(&document, &[]);
        assert!(scene.position(bus).unwrap().y >= bottom);
        // A non-finite saved position is ignored.
        document.editor.positions.push((bus, point(f32::NAN, 0.0)));
        assert!(Scene::build(&document, &[])
            .position(bus)
            .unwrap()
            .x
            .is_finite());
    }

    #[test]
    fn overrides_move_boxes_and_their_links() {
        let document = placed();
        let input = NodeRef::Input(document.inputs[0].id);
        let scene = Scene::build(&document, &[(input, point(-500.0, -500.0))]);
        assert_eq!(scene.position(input), Some(point(-500.0, -500.0)));
        let node = scene.node(Item::Node(input)).unwrap();
        for link in scene.links().iter().filter(|l| l.from == input) {
            assert_eq!(link.curve.from, node.output_port());
        }
    }

    #[test]
    fn hits_find_ports_boxes_and_links() {
        let document = placed();
        let scene = Scene::build(&document, &[]);
        let link = &scene.links()[0];
        let source = scene.node(link.from_item).unwrap();
        assert_eq!(
            scene.hit(source.output_port(), 2.0),
            Some(Hit::Port {
                item: source.item,
                side: PortSide::Output
            })
        );
        assert_eq!(
            scene.hit(
                point(source.rect.min.x + 30.0, source.rect.min.y + 8.0),
                2.0
            ),
            Some(Hit::Node(source.item))
        );
        // A point on a link, away from the boxes.
        let middle = link.curve.at(0.5);
        if scene
            .nodes()
            .iter()
            .all(|n| !n.rect.inflate(PORT_RADIUS + 2.0).contains(middle))
        {
            assert!(matches!(scene.hit(middle, 3.0), Some(Hit::Link(_))));
        }
        assert_eq!(scene.hit(point(-10_000.0, -10_000.0), 3.0), None);
    }

    #[test]
    fn links_between_the_same_boxes_part_and_each_is_hit() {
        let mut document = placed();
        let link = document.connections[0].id;
        let alone = Scene::build(&document, &[]).link(link).unwrap().curve;
        for _ in 0..2 {
            crate::audio_routing::node_editor::duplicate_links_command(&mut document, &[link])
                .unwrap()
                .unwrap()
                .apply(&mut document)
                .unwrap();
        }
        let scene = Scene::build(&document, &[]);
        let mut twins: Vec<&SceneLink> = scene
            .links()
            .iter()
            .filter(|l| l.from == document.connections[0].from)
            .collect();
        twins.sort_by_key(|l| l.tap);
        assert_eq!(twins.len(), 3);
        let middles: Vec<Point> = twins.iter().map(|l| l.curve.at(0.5)).collect();
        for (twin, middle) in twins.iter().zip(&middles) {
            assert_eq!(scene.hit(*middle, 4.0), Some(Hit::Link(twin.connection)));
            assert!(twin.bounds.contains(*middle));
            assert_eq!((twin.curve.from, twin.curve.to), (alone.from, alone.to));
        }
        assert!(middles[1].y - middles[0].y > 16.0 && middles[2].y - middles[1].y > 16.0);
        assert_eq!(twins[1].curve, alone, "the middle one keeps the way");
    }

    #[test]
    fn culling_keeps_what_is_in_view() {
        let document = placed();
        let scene = Scene::build(&document, &[]);
        let all = scene.bounds().unwrap();
        assert_eq!(scene.visible_nodes(all).count(), scene.nodes().len());
        assert_eq!(scene.visible_links(all).count(), scene.links().len());
        let away = Rect::new(point(all.max.x + 1000.0, 0.0), 100.0, 100.0);
        assert_eq!(scene.visible_nodes(away).count(), 0);
        assert_eq!(scene.visible_links(away).count(), 0);
        // The first column only: inputs are in view, tracks are not.
        let column = Rect::new(all.min, NODE_WIDTH, all.height());
        let shown: Vec<_> = scene.visible_nodes(column).map(|n| n.item).collect();
        assert!(shown.contains(&Item::Node(NodeRef::Input(document.inputs[0].id))));
        assert!(!shown.contains(&Item::Node(NodeRef::Track(document.tracks[0].id))));
    }

    #[test]
    fn a_collapsed_group_stands_for_its_members() {
        let mut document = placed();
        let input = NodeRef::Input(document.inputs[0].id);
        let master = NodeRef::Bus(document.master().unwrap().id);
        let id = GroupId::from_raw(document.allocate_id());
        document.editor.groups.push(NodeGroup {
            id,
            name: "Sources".into(),
            nodes: vec![input, master],
            collapsed: true,
            color: Rgb::new(1, 2, 3),
        });
        let scene = Scene::build(&document, &[]);
        assert_eq!(scene.nodes().len(), document.nodes().count() - 1);
        assert_eq!(scene.owner(input), Some(Item::Group(id)));
        assert!(scene.node(Item::Node(input)).is_none());
        let group = scene.node(Item::Group(id)).unwrap();
        assert_eq!(group.members, vec![input, master]);
        // The link between the two members is hidden; links leaving them
        // leave the group.
        assert!(scene
            .links()
            .iter()
            .all(|l| !(l.from_item == Item::Group(id) && l.to_item == Item::Group(id))));
        assert!(scene.links().iter().any(|l| l.from_item == Item::Group(id)));
        // Expanded, it is a frame around them.
        document.editor.groups[0].collapsed = false;
        let scene = Scene::build(&document, &[]);
        assert_eq!(scene.nodes().len(), document.nodes().count());
        let frame = &scene.frames()[0];
        assert!(frame
            .rect
            .contains_rect(&scene.node(Item::Node(input)).unwrap().rect));
        assert_eq!(
            scene.hit(point(frame.rect.min.x + 4.0, frame.rect.min.y + 4.0), 0.0),
            Some(Hit::Frame(id))
        );
    }

    #[test]
    fn a_rectangle_selects_what_it_touches() {
        let document = placed();
        let scene = Scene::build(&document, &[]);
        let all = scene.bounds().unwrap().inflate(200.0);
        assert_eq!(scene.items_in(all).len(), scene.nodes().len());
        assert_eq!(scene.links_in(all).len(), scene.links().len());
        let far = Rect::new(point(-1e5, -1e5), 1.0, 1.0);
        assert_eq!(scene.items_in(far).len(), 0);
    }
}
