//! Links made without holding a button: a click on the right side of a
//! box, or Enter on the selected one, then the box its sound goes to
//! (ADR-0427). Choosing a box already joined takes the link away.
//!
//! What each box would answer is worked out once, as the link starts, so
//! that following the pointer costs nothing and the boxes that cannot
//! take the sound step back at once. The arrows walk the boxes: from the
//! selected one to the next, or among the targets while a link is made.
//!
//! The Recording box and the channels' boxes are targets too
//! ([`sinks`](super::sinks), ADR-0471): a link into one is a wire, a
//! change of what the recording or the channel carries.

use std::collections::BTreeMap;

use gpui::Context;
use openrecord_domain::audio_routing::node_editor::{
    check_wire, edit, sink_links, Hit, Item, PortSide, Rect, SceneNode, Sink, Wiring,
};
use openrecord_domain::audio_routing::{ConnectionId, NodeRef, Point, RoutingDocument};

use super::sinks::End;
use super::{PatchbayView, HIT_SLOP};

/// What choosing a box as the target does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Verdict {
    Connect,
    /// They are joined: these links go.
    Disconnect(Vec<ConnectionId>),
    /// A channel carries one sound: the wire takes the place of the one
    /// from this node.
    Replace(NodeRef),
    /// They are wired: the wire goes.
    Unwire,
    Refused(String),
}

/// What `from` wired into `sink` would do: a wire that is there goes, if
/// it may.
pub(super) fn sink_verdict(document: &RoutingDocument, from: NodeRef, sink: Sink) -> Verdict {
    let channels: Vec<_> = match sink {
        Sink::Channel(channel) => vec![channel],
        Sink::Recording => Vec::new(),
    };
    let mut wires = sink_links(document, &channels).into_iter();
    // The stream mix of a channel nothing was chosen for is not a wire
    // the user made: choosing it again says why it stays.
    if wires.any(|wire| wire.from == from && wire.to == sink) {
        return match openrecord_domain::audio_routing::node_editor::unwire_command(
            document, from, sink,
        ) {
            Ok(_) => Verdict::Unwire,
            Err(error) => Verdict::Refused(error.to_string()),
        };
    }
    match check_wire(document, from, sink) {
        Ok(Wiring::Adds) => Verdict::Connect,
        Ok(Wiring::Replaces(old)) => Verdict::Replace(old),
        Err(error) => Verdict::Refused(error.to_string()),
    }
}

/// A link that waits for its target.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Linking {
    pub from: NodeRef,
    /// What every other node and every sink answers.
    pub verdicts: BTreeMap<End, Verdict>,
    /// The pointer, unless the keyboard chooses.
    pub at: Option<Point>,
    /// The box pointed at, or walked to.
    pub target: Option<End>,
}

impl Linking {
    fn new(document: &RoutingDocument, from: NodeRef, sinks: &[Sink]) -> Self {
        let verdict = |to: NodeRef| {
            let links = document.connections.iter();
            let joined: Vec<ConnectionId> = links
                .filter(|link| link.from == from && link.to == to)
                .map(|link| link.id)
                .collect();
            if !joined.is_empty() {
                return Verdict::Disconnect(joined);
            }
            match edit::check_connect(document, from, to) {
                Ok(()) => Verdict::Connect,
                Err(error) => Verdict::Refused(error.to_string()),
            }
        };
        let nodes = document
            .nodes()
            .filter(|node| *node != from)
            .map(|node| (End::Node(node), verdict(node)));
        let sinks = sinks
            .iter()
            .map(|sink| (End::Sink(*sink), sink_verdict(document, from, *sink)));
        Self {
            from,
            verdicts: nodes.chain(sinks).collect(),
            at: None,
            target: None,
        }
    }

    /// Whether `end` can be chosen.
    pub(super) fn takes(&self, end: End) -> bool {
        !matches!(self.verdicts.get(&end), None | Some(Verdict::Refused(_)))
    }

    /// What the box pointed at answers.
    pub(super) fn verdict(&self) -> Option<(End, &Verdict)> {
        let target = self.target?;
        Some((target, self.verdicts.get(&target)?))
    }
}

/// How far `to` is from `from` when walking with `key`; `None` when it is
/// not that way. A box straight ahead is nearer than one to the side.
fn steps(from: &Rect, to: &Rect, key: &str) -> Option<f32> {
    let (a, b) = (from.center(), to.center());
    let (ahead, aside) = match key {
        "left" => (a.x - b.x, a.y - b.y),
        "right" => (b.x - a.x, a.y - b.y),
        "up" => (a.y - b.y, a.x - b.x),
        _ => (b.y - a.y, a.x - b.x),
    };
    (ahead > 1.0).then(|| ahead + 2.0 * aside.abs())
}

impl PatchbayView {
    /// The box next to `from` that way, among those `wanted`.
    fn neighbour(
        &self,
        from: Item,
        key: &str,
        wanted: impl Fn(&SceneNode) -> bool,
    ) -> Option<Item> {
        let start = self.scene.node(from)?.rect;
        let boxes = self.scene.nodes().iter();
        boxes
            .filter(|node| node.item != from && wanted(node))
            .filter_map(|node| Some((steps(&start, &node.rect, key)?, node.item)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, item)| item)
    }

    /// Bring `item` into view, if it is not all in it.
    fn reveal(&mut self, item: Item, cx: &mut Context<'_, Self>) {
        let Some(rect) = self.scene.node(item).map(|node| node.rect) else {
            return;
        };
        let mut camera = self.camera();
        if !camera.visible().contains_rect(&rect) {
            camera.focus(rect);
            self.set_viewport(camera, cx);
        }
    }

    /// Whether `at` is on the output port of `node`.
    pub(super) fn on_output(&self, node: NodeRef, at: Point) -> bool {
        let item = Item::Node(node);
        let side = PortSide::Output;
        self.scene.hit(at, self.camera().canvas_length(HIT_SLOP)) == Some(Hit::Port { item, side })
    }

    /// The sinks drawn.
    fn sinks_drawn(&self) -> Vec<Sink> {
        let boxes = self.scene.nodes().iter();
        boxes
            .filter_map(|node| match node.item {
                Item::Sink(sink) => Some(sink),
                _ => None,
            })
            .collect()
    }

    /// Start a link from `from`, to a box still to be chosen.
    pub(super) fn start_linking(
        &mut self,
        from: NodeRef,
        at: Option<Point>,
        cx: &mut Context<'_, Self>,
    ) {
        self.selection.set([Item::Node(from)], []);
        let mut linking = Linking::new(&self.document, from, &self.sinks_drawn());
        linking.at = at;
        self.linking = Some(linking);
        cx.notify();
    }

    /// The routing changed: what each box answers is worked out again.
    pub(super) fn retain_linking(&mut self) {
        let Some(old) = self.linking.take() else {
            return;
        };
        if self.document.contains(old.from) {
            let mut linking = Linking::new(&self.document, old.from, &self.sinks_drawn());
            linking.at = old.at;
            linking.target = old.target.filter(|end| linking.verdicts.contains_key(end));
            self.linking = Some(linking);
        }
    }

    /// Follow the pointer to `at` with the link being made.
    pub(super) fn aim(&mut self, at: Point, cx: &mut Context<'_, Self>) {
        let target = self.end_at(at);
        if let Some(linking) = &mut self.linking {
            linking.at = Some(at);
            linking.target = target.filter(|end| *end != End::Node(linking.from));
            cx.notify();
        }
    }

    /// The node or the sink whose box is at `at`.
    pub(super) fn end_at(&self, at: Point) -> Option<End> {
        match self.scene.hit(at, self.camera().canvas_length(HIT_SLOP)) {
            Some(Hit::Port { item, .. } | Hit::Node(item)) => End::of(item),
            _ => None,
        }
    }

    /// What a link drawn from `from` to `to` would do.
    pub(super) fn link_verdict(&self, from: NodeRef, to: End) -> Verdict {
        match to {
            End::Node(to) => match edit::check_connect(&self.document, from, to) {
                Ok(()) => Verdict::Connect,
                Err(error) => Verdict::Refused(error.to_string()),
            },
            End::Sink(sink) => sink_verdict(&self.document, from, sink),
        }
    }

    /// Make the link from `from` to `to` that `verdict` allows.
    pub(super) fn do_link(
        &mut self,
        from: NodeRef,
        to: End,
        verdict: &Verdict,
        cx: &mut Context<'_, Self>,
    ) {
        match (to, verdict) {
            (End::Node(to), Verdict::Connect) => self.request_edit(
                move |draft| {
                    edit::connect_command(draft, from, to)
                        .map(Some)
                        .map_err(|e| e.to_string())
                },
                false,
                cx,
            ),
            (End::Sink(sink), Verdict::Connect | Verdict::Replace(_)) => self.wire(from, sink, cx),
            (End::Sink(sink), Verdict::Unwire) => self.unwire(from, sink, cx),
            (_, Verdict::Disconnect(links)) => {
                let links = links.clone();
                self.request_edit(
                    move |draft| Ok(edit::delete_command(draft, &[], &links)),
                    false,
                    cx,
                );
            }
            (_, Verdict::Refused(reason)) => self.notice = Some(reason.clone()),
            (End::Node(_), Verdict::Replace(_) | Verdict::Unwire) => {}
        }
    }

    /// A press at `at` while a link is made: the box there is its target,
    /// anywhere else gives it up.
    pub(super) fn link_at(&mut self, at: Point, cx: &mut Context<'_, Self>) {
        self.aim(at, cx);
        if self.linking.as_ref().is_some_and(|l| l.target.is_some()) {
            self.finish_linking(cx);
        } else {
            self.linking = None;
        }
    }

    /// Do what the chosen target answers. One that refuses says why, and
    /// another can be chosen.
    fn finish_linking(&mut self, cx: &mut Context<'_, Self>) {
        let Some(linking) = self.linking.take() else {
            return;
        };
        let from = linking.from;
        match linking.verdict() {
            Some((_, Verdict::Refused(reason))) => {
                self.notice = Some(reason.clone());
                self.linking = Some(linking);
            }
            Some((to, verdict)) => self.do_link(from, to, &verdict.clone(), cx),
            None => self.linking = Some(linking),
        }
        cx.notify();
    }

    /// Enter: choose the target of the link being made; start one from
    /// the selected box, aimed at the nearest box that takes it; or, with
    /// nothing selected, select the first box.
    pub(super) fn enter(&mut self, cx: &mut Context<'_, Self>) {
        if self.linking.is_some() {
            self.finish_linking(cx);
            return;
        }
        let selected: Vec<Item> = self.selection.items().iter().copied().collect();
        match selected[..] {
            [Item::Node(from)] => {
                self.start_linking(from, None, cx);
                for key in ["right", "down", "up", "left"] {
                    self.walk(key, cx);
                    if self.linking.as_ref().is_some_and(|l| l.target.is_some()) {
                        break;
                    }
                }
            }
            [] if self.selection.is_empty() => {
                if let Some(first) = self.scene.nodes().first().map(|node| node.item) {
                    self.selection.set([first], []);
                    self.reveal(first, cx);
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    /// An arrow: walk to the next box that way, among the targets while a
    /// link is made. Returns whether there was a box to walk from.
    pub(super) fn walk(&mut self, key: &str, cx: &mut Context<'_, Self>) -> bool {
        if let Some(linking) = &self.linking {
            let from = match linking.target.unwrap_or(End::Node(linking.from)) {
                End::Node(node) => self.scene.owner(node),
                End::Sink(sink) => Some(Item::Sink(sink)),
            };
            let next = from.and_then(|item| {
                self.neighbour(item, key, |node| {
                    End::of(node.item).is_some_and(|end| linking.takes(end))
                })
            });
            if let Some((item, end)) = next.and_then(|item| Some((item, End::of(item)?))) {
                if let Some(linking) = &mut self.linking {
                    linking.target = Some(end);
                    linking.at = None;
                }
                self.reveal(item, cx);
                cx.notify();
            }
            return true;
        }
        let items: Vec<Item> = self.selection.items().iter().copied().collect();
        let [item] = items[..] else {
            return false;
        };
        if let Some(next) = self.neighbour(item, key, |_| true) {
            self.selection.set([next], []);
            self.reveal(next, cx);
            cx.notify();
        }
        true
    }
}
