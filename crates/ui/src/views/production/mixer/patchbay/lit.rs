//! The lit signal path (ADR-0427): the box or the link under the
//! pointer, or else the selection, shows all its sound comes from and
//! goes to; the rest steps back, and a line says the same in words. The
//! path is worked out when what it is about changes, not per frame.

use std::collections::BTreeSet;
use std::rc::Rc;

use gpui::{div, prelude::*, Context, Div, Hsla, Stateful};
use gpui::{MouseMoveEvent, Role};
use openrecord_domain::audio_routing::node_editor::{
    signal_path, Hit, Item, Selection, SignalPath, Sink,
};
use openrecord_domain::audio_routing::{ConnectionId, NodeRef, RoutingDocument};

use super::linking::Verdict;
use super::sinks::End;
use super::{Gesture, PatchbayView, HIT_SLOP};
use crate::components::menu_fill;
use crate::locale::{fill, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{font_size, line_height, px, radius, spacing};

/// Names said before "+2" stands for the others.
const NAMES: usize = 3;
/// Between what the sound leaves and what it enters.
const ARROW: &str = " \u{2192} ";

/// What the pointer is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Subject {
    Box(Item),
    Link(ConnectionId),
    /// A wire into the recording or a channel.
    Wire(NodeRef, Sink),
}

/// What is lit, and what that was worked out from.
#[derive(Debug, Clone, Default)]
pub(super) struct Lit {
    builds: u64,
    hover: Option<Subject>,
    selection: Selection,
    linking: Option<NodeRef>,
    /// `None` when nothing is pointed at nor selected.
    path: Option<Rc<LitPath>>,
}

/// What stays bright while the rest steps back.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct LitPath {
    pub nodes: BTreeSet<NodeRef>,
    pub links: BTreeSet<ConnectionId>,
    /// The recording and the channels the sound ends in.
    pub sinks: BTreeSet<Sink>,
    /// The wires it takes to them.
    pub wires: BTreeSet<(NodeRef, Sink)>,
    /// The way in names: what feeds, what was asked about, what it feeds,
    /// and where it ends.
    way: [Vec<String>; 4],
}

impl LitPath {
    fn of(document: &RoutingDocument, nodes: &[NodeRef], links: &[ConnectionId]) -> Self {
        let SignalPath {
            nodes: lit,
            links: lit_links,
            starts,
            ends,
            reached: _,
        } = signal_path(document, nodes, links);
        let name = |node: &NodeRef| document.name_of(*node).unwrap_or_default().to_owned();
        let named = |nodes: &[NodeRef]| nodes.iter().map(name).collect::<Vec<_>>();
        Self {
            nodes: lit,
            links: lit_links,
            way: [named(&starts), named(nodes), named(&ends), Vec::new()],
            ..Self::default()
        }
    }

    /// "Microphone → Master → Track 1".
    pub(super) fn words(&self, language: Language) -> String {
        let [starts, asked, ends, sinks] = &self.way;
        // A link always joins two boxes, even with nothing past them.
        let unjoined = self.links.is_empty() && sinks.is_empty();
        if let ([], [alone], [], true) = (&starts[..], &asked[..], &ends[..], unjoined) {
            return fill(Key::PatchUnconnected, language, &[("name", alone)]);
        }
        let stages = [starts, asked, ends, sinks].into_iter();
        let said: Vec<String> = stages.filter(|n| !n.is_empty()).map(|n| few(n)).collect();
        said.join(ARROW)
    }
}

/// The first [`NAMES`] of `names`, and how many more there are.
fn few(names: &[String]) -> String {
    let said = names[..names.len().min(NAMES)].join(", ");
    match names.len().saturating_sub(NAMES) {
        0 => said,
        more => format!("{said} +{more}"),
    }
}

impl PatchbayView {
    /// The pointer moved without a button: note what it is on.
    pub(super) fn point_at(&mut self, event: &MouseMoveEvent, cx: &mut Context<'_, Self>) {
        let local = self.local(event.position);
        let at = self.canvas_at(event.position);
        if self.linking.is_some() {
            self.aim(at, cx);
            return;
        }
        let hit = if self.in_minimap(local) {
            None
        } else {
            self.scene.hit(at, self.camera().canvas_length(HIT_SLOP))
        };
        let hover = match hit {
            Some(Hit::Port { item, .. } | Hit::Node(item)) => Some(Subject::Box(item)),
            Some(Hit::Link(link)) => Some(Subject::Link(link)),
            Some(Hit::Wire { from, to }) => Some(Subject::Wire(from, to)),
            Some(Hit::Frame(_)) | None => None,
        };
        self.set_hover(hover, cx);
    }

    pub(super) fn set_hover(&mut self, hover: Option<Subject>, cx: &mut Context<'_, Self>) {
        if self.hover != hover {
            self.hover = hover;
            cx.notify();
        }
    }

    /// What is lit now.
    pub(super) fn lit(&mut self) -> Option<Rc<LitPath>> {
        let linking = self.linking.as_ref().map(|linking| linking.from);
        let known = &self.lit;
        if known.builds != self.builds
            || known.hover != self.hover
            || known.linking != linking
            || known.selection != self.selection
        {
            self.lit = Lit {
                builds: self.builds,
                hover: self.hover,
                selection: self.selection.clone(),
                linking,
                path: self.path().map(Rc::new),
            };
        }
        self.lit.path.clone()
    }

    fn path(&self) -> Option<LitPath> {
        let document = &self.document;
        if let Some(linking) = &self.linking {
            // The boxes that take the link, and the links it would undo.
            let mut lit = LitPath::default();
            lit.nodes.insert(linking.from);
            for (end, verdict) in &linking.verdicts {
                match verdict {
                    Verdict::Connect | Verdict::Replace(_) | Verdict::Unwire => {}
                    Verdict::Disconnect(links) => lit.links.extend(links),
                    Verdict::Refused(_) => continue,
                }
                match end {
                    End::Node(node) => drop(lit.nodes.insert(*node)),
                    End::Sink(sink) => drop(lit.sinks.insert(*sink)),
                }
                if let (End::Sink(sink), Verdict::Unwire) = (end, verdict) {
                    lit.wires.insert((linking.from, *sink));
                }
            }
            return Some(lit);
        }
        let members = |item: &Item| {
            let node = self.scene.node(*item);
            node.map_or_else(Vec::new, |node| node.members.clone())
        };
        let language = self.language;
        let about = |nodes: &[NodeRef], links: &[ConnectionId]| {
            let mut path = LitPath::of(document, nodes, links);
            // Where the sound of what was asked about ends: the wires
            // from it and from all it feeds.
            let reached = signal_path(document, nodes, links).reached;
            for wire in self.scene.wires() {
                if reached.contains(&wire.from) {
                    path.wires.insert((wire.from, wire.to));
                    if path.sinks.insert(wire.to) {
                        let name = self.end_name(End::Sink(wire.to), language);
                        path.way[3].push(name);
                    }
                }
            }
            // A link is said by the boxes it joins.
            if let ([], [link]) = (nodes, links) {
                let link = document.connection(*link)?;
                let name = |node| document.name_of(node).unwrap_or_default();
                path.way[1] = vec![[name(link.from), name(link.to)].join(ARROW)];
            }
            Some(path)
        };
        // A sink, or one wire into it: what it carries, and all that
        // feeds that.
        let carried = |sink: Sink, only: Option<NodeRef>| {
            let wired = self.wired_into(sink);
            let from: Vec<NodeRef> = wired
                .into_iter()
                .filter(|node| only.is_none_or(|only| only == *node))
                .collect();
            let mut path = LitPath::of(document, &from, &[]);
            let fed = signal_path(document, &from, &[]);
            let up = |node: &NodeRef| !fed.reached.contains(node) || from.contains(node);
            path.nodes.retain(up);
            path.links.retain(|link| {
                let link = document.connection(*link);
                link.is_some_and(|link| up(&link.to))
            });
            path.way[2].clear();
            path.sinks.insert(sink);
            path.wires.extend(from.iter().map(|node| (*node, sink)));
            path.way[3] = vec![self.end_name(End::Sink(sink), language)];
            Some(path)
        };
        match self.hover {
            Some(Subject::Box(Item::Sink(sink))) if self.scene.node(Item::Sink(sink)).is_some() => {
                return carried(sink, None);
            }
            Some(Subject::Wire(from, sink)) if self.scene.wire(from, sink).is_some() => {
                return carried(sink, Some(from));
            }
            Some(Subject::Box(item)) if self.scene.node(item).is_some() => {
                return about(&members(&item), &[]);
            }
            Some(Subject::Link(link)) if self.scene.link(link).is_some() => {
                return about(&[], &[link]);
            }
            _ => {}
        }
        if self.selection.is_empty() {
            return None;
        }
        let selected: Vec<Item> = self.selection.items().iter().copied().collect();
        if let ([Item::Sink(sink)], true) = (&selected[..], self.selection.links().is_empty()) {
            return carried(*sink, None);
        }
        let nodes: Vec<NodeRef> = self.selection.items().iter().flat_map(members).collect();
        let links: Vec<_> = self.selection.links().iter().copied().collect();
        about(&nodes, &links)
    }

    /// The line at the bottom of the graph: why something was refused,
    /// what the link being made would do, or the way of the sound lit.
    fn said(&self, language: Language, palette: &Palette) -> (String, Hsla) {
        let name = |end| self.end_name(end, language);
        let joined = |key, from: NodeRef, to: End| {
            let slots = [("from", name(End::Node(from))), ("to", name(to))];
            let slots = slots
                .each_ref()
                .map(|(slot, value)| (*slot, value.as_str()));
            (fill(key, language, &slots), palette.text)
        };
        let refused = |reason: &str| {
            let words = super::sinks::notice_words(reason, language);
            (words, palette.error_text)
        };
        let fate = |from: NodeRef, to: End, verdict: &Verdict| match verdict {
            Verdict::Connect => joined(Key::PatchWillConnect, from, to),
            Verdict::Disconnect(_) | Verdict::Unwire => joined(Key::PatchWillDisconnect, from, to),
            Verdict::Replace(old) => {
                let (from, to, old) = (name(End::Node(from)), name(to), name(End::Node(*old)));
                let slots = [("from", &*from), ("to", &*to), ("old", &*old)];
                (fill(Key::PatchWillReplace, language, &slots), palette.text)
            }
            Verdict::Refused(reason) => refused(reason),
        };
        if let Some(notice) = &self.notice {
            return refused(notice);
        }
        if let Some(Gesture::Link {
            from,
            target: Some((to, verdict)),
            ..
        }) = &self.gesture
        {
            return fate(*from, *to, verdict);
        }
        if let Some(linking) = &self.linking {
            return match linking.verdict() {
                Some((to, verdict)) => fate(linking.from, to, verdict),
                None => {
                    let from = name(End::Node(linking.from));
                    let slots = [("name", &*from)];
                    (fill(Key::PatchLinking, language, &slots), palette.text)
                }
            };
        }
        if let Some(hint) = self.hint {
            return (text(hint, language).to_owned(), palette.text_muted);
        }
        match &self.lit.path {
            Some(path) => (path.words(language), palette.text),
            None => (
                text(Key::PatchHelp, language).to_owned(),
                palette.text_muted,
            ),
        }
    }

    /// [`said`](Self::said), drawn; a press goes through it to the graph.
    pub(super) fn status(&self, language: Language, palette: &Palette) -> Div {
        let (words, color) = self.said(language, palette);
        let line: Stateful<Div> = div()
            .id("patchbay-status")
            .debug_selector(|| "patchbay-status".to_owned())
            .role(Role::Status)
            .aria_label(words.clone())
            .min_w(px(0.0))
            .truncate()
            .px(px(spacing::S))
            .py(px(spacing::XS))
            .rounded(px(radius::SM))
            .bg(menu_fill(palette))
            .text_size(px(font_size::LABEL))
            .line_height(px(line_height::LABEL))
            .text_color(color)
            .child(words);
        div()
            .absolute()
            .left(px(spacing::S))
            .right(px(spacing::S))
            .bottom(px(spacing::S))
            .flex()
            .child(line)
    }

    /// What the line says.
    #[cfg(test)]
    pub(super) fn words(&self) -> String {
        let palette = crate::components::headless::palette();
        self.said(Language::English, &palette).0
    }
}
