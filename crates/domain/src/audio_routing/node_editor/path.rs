//! The way a sound takes through the routing: what feeds a node or a
//! link and where it ends, so that the editor can show it apart from the
//! rest (ADR-0427).

use std::collections::BTreeSet;

use crate::audio_routing::ids::ConnectionId;
use crate::audio_routing::model::{Connection, NodeRef, RoutingDocument};

/// Everything the sound of some nodes and links comes from and goes to.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SignalPath {
    /// The nodes on the way, those asked about included.
    pub nodes: BTreeSet<NodeRef>,
    /// The links on the way.
    pub links: BTreeSet<ConnectionId>,
    /// Where the sound starts, in the document's order; none of the nodes
    /// asked about.
    pub starts: Vec<NodeRef>,
    /// Where it ends, likewise.
    pub ends: Vec<NodeRef>,
    /// The nodes the sound goes through from those asked about on, these
    /// included: what a recording or a channel wired from one of them
    /// carries of it (ADR-0471).
    pub reached: BTreeSet<NodeRef>,
}

/// The way through `nodes` and `links`. A muted link carries nothing, so
/// the way does not go on through one, unless it is asked about.
#[must_use]
pub fn signal_path(
    document: &RoutingDocument,
    nodes: &[NodeRef],
    links: &[ConnectionId],
) -> SignalPath {
    let asked: Vec<&Connection> = links
        .iter()
        .filter_map(|id| document.connection(*id))
        .collect();
    let mut path = SignalPath {
        links: asked.iter().map(|link| link.id).collect(),
        ..SignalPath::default()
    };
    let from = |link: &Connection| link.from;
    let to = |link: &Connection| link.to;
    let up = nodes.iter().copied().chain(asked.iter().map(|l| l.from));
    let up = walk(document, up.collect(), to, from, &mut path);
    let down = nodes.iter().copied().chain(asked.iter().map(|l| l.to));
    let down = walk(document, down.collect(), from, to, &mut path);
    let middle: BTreeSet<NodeRef> = nodes
        .iter()
        .copied()
        .chain(asked.iter().flat_map(|link| [link.from, link.to]))
        .collect();
    let last = |found: &BTreeSet<NodeRef>, near: fn(&Connection) -> NodeRef| {
        document
            .nodes()
            .filter(|node| found.contains(node) && !middle.contains(node))
            .filter(|node| {
                let mut links = document.connections.iter();
                !links.any(|link| !link.muted && near(link) == *node)
            })
            .collect()
    };
    path.starts = last(&up, |link| link.to);
    path.ends = last(&down, |link| link.from);
    path.nodes.extend(up);
    path.nodes.extend(down.iter().copied());
    path.reached = down;
    path
}

/// Follow the links whose `near` end was reached to their `far` end, from
/// `start` on; the links followed are added to `path`.
fn walk(
    document: &RoutingDocument,
    start: Vec<NodeRef>,
    near: impl Fn(&Connection) -> NodeRef,
    far: impl Fn(&Connection) -> NodeRef,
    path: &mut SignalPath,
) -> BTreeSet<NodeRef> {
    let mut reached: BTreeSet<NodeRef> = start.iter().copied().collect();
    let mut waiting = start;
    while let Some(node) = waiting.pop() {
        for link in &document.connections {
            if link.muted || near(link) != node {
                continue;
            }
            path.links.insert(link.id);
            if reached.insert(far(link)) {
                waiting.push(far(link));
            }
        }
    }
    reached
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_routing::defaults::default_document;
    use crate::audio_routing::model::{BusKind, TapPoint};
    use crate::audio_routing::ChannelLayout;

    /// The default routing (Desktop Audio into Master into Track 1) with
    /// Desktop Audio into an auxiliary bus as well.
    fn document() -> (RoutingDocument, [NodeRef; 4]) {
        let mut document = default_document();
        document
            .add_bus_command("Aux", BusKind::Aux, ChannelLayout::Stereo)
            .apply(&mut document)
            .expect("a bus");
        let input = NodeRef::Input(document.inputs[0].id);
        let master = NodeRef::Bus(document.master().expect("a master").id);
        let track = NodeRef::Track(document.tracks[0].id);
        let aux = NodeRef::Bus(document.buses.last().expect("the aux").id);
        document
            .connect_command(input, aux, TapPoint::PostFader)
            .apply(&mut document)
            .expect("a link");
        (document, [input, master, track, aux])
    }

    #[test]
    fn a_node_shows_what_feeds_it_and_where_it_goes() {
        let (document, [input, master, track, aux]) = document();
        let path = signal_path(&document, &[master], &[]);
        assert_eq!(path.nodes, BTreeSet::from([input, master, track]));
        assert_eq!((path.starts, path.ends), (vec![input], vec![track]));
        // What Master reaches: itself and the track, not what feeds it.
        assert_eq!(path.reached, BTreeSet::from([master, track]));
        assert_eq!(path.links.len(), 2, "not the link to the auxiliary bus");
        let path = signal_path(&document, &[input], &[]);
        assert_eq!(path.starts, []);
        assert_eq!(path.ends, [aux, track]);
        let alone = NodeRef::Track(document.tracks[1].id);
        let path = signal_path(&document, &[alone], &[]);
        assert_eq!(path.nodes, BTreeSet::from([alone]));
        assert!(path.starts.is_empty() && path.ends.is_empty());
    }

    #[test]
    fn a_muted_link_ends_the_way() {
        let (mut document, [input, master, track, _]) = document();
        let link = |document: &RoutingDocument, from| {
            let mut links = document.connections.iter();
            links.position(|c| c.from == from).expect("a link")
        };
        let into_track = link(&document, master);
        document.connections[into_track].muted = true;
        let path = signal_path(&document, &[input], &[]);
        assert!(!path.nodes.contains(&track));
        assert!(path.ends.contains(&master), "the sound stops there");
        // Asked about, it is shown with what it would join.
        let id = document.connections[into_track].id;
        let path = signal_path(&document, &[], &[id]);
        assert!(path.links.contains(&id));
        assert_eq!(path.nodes, BTreeSet::from([input, master, track]));
        assert_eq!(path.starts, [input]);
    }
}
