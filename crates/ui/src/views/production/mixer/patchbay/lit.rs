//! The lit signal path (ADR-0427): the box or the link under the
//! pointer, or else the selection, shows all its sound comes from and
//! goes to; the rest steps back, and a line says the same in words. The
//! path is worked out when what it is about changes, not per frame.

use std::collections::BTreeSet;
use std::rc::Rc;

use gpui::{div, prelude::*, Context, Div, Hsla, Stateful};
use gpui::{MouseMoveEvent, Role};
use openrecord_domain::audio_routing::node_editor::{
    signal_path, Hit, Item, Selection, SignalPath,
};
use openrecord_domain::audio_routing::{ConnectionId, NodeRef, RoutingDocument};

use super::linking::Verdict;
use super::{Gesture, PatchbayView, HIT_SLOP};
use crate::components::menu_fill;
use crate::locale::{fill, service_words, text, Key, Language};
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
    /// The way in names: what feeds, what was asked about, what it feeds.
    way: [Vec<String>; 3],
}

impl LitPath {
    fn of(document: &RoutingDocument, nodes: &[NodeRef], links: &[ConnectionId]) -> Self {
        let SignalPath {
            nodes: lit,
            links: lit_links,
            starts,
            ends,
        } = signal_path(document, nodes, links);
        let name = |node: &NodeRef| document.name_of(*node).unwrap_or_default().to_owned();
        let named = |nodes: &[NodeRef]| nodes.iter().map(name).collect::<Vec<_>>();
        Self {
            nodes: lit,
            links: lit_links,
            way: [named(&starts), named(nodes), named(&ends)],
        }
    }

    /// "Microphone → Master → Track 1".
    pub(super) fn words(&self, language: Language) -> String {
        let [starts, asked, ends] = &self.way;
        // A link always joins two boxes, even with nothing past them.
        let unjoined = self.links.is_empty();
        if let ([], [alone], [], true) = (&starts[..], &asked[..], &ends[..], unjoined) {
            return fill(Key::PatchUnconnected, language, &[("name", alone)]);
        }
        let stages = [starts, asked, ends].into_iter();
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
            for (node, verdict) in &linking.verdicts {
                match verdict {
                    Verdict::Connect => {}
                    Verdict::Disconnect(links) => lit.links.extend(links),
                    Verdict::Refused(_) => continue,
                }
                lit.nodes.insert(*node);
            }
            return Some(lit);
        }
        let members = |item: &Item| {
            let node = self.scene.node(*item);
            node.map_or_else(Vec::new, |node| node.members.clone())
        };
        let about = |nodes: &[NodeRef], links: &[ConnectionId]| {
            let mut path = LitPath::of(document, nodes, links);
            // A link is said by the boxes it joins.
            if let ([], [link]) = (nodes, links) {
                let link = document.connection(*link)?;
                let name = |node| document.name_of(node).unwrap_or_default();
                path.way[1] = vec![[name(link.from), name(link.to)].join(ARROW)];
            }
            Some(path)
        };
        match self.hover {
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
        let nodes: Vec<NodeRef> = self.selection.items().iter().flat_map(members).collect();
        let links: Vec<_> = self.selection.links().iter().copied().collect();
        about(&nodes, &links)
    }

    /// The line at the bottom of the graph: why something was refused,
    /// what the link being made would do, or the way of the sound lit.
    fn said(&self, language: Language, palette: &Palette) -> (String, Hsla) {
        let name = |node| self.document.name_of(node).unwrap_or_default();
        let joined = |key, from, to| {
            let slots = [("from", name(from)), ("to", name(to))];
            (fill(key, language, &slots), palette.text)
        };
        let refused = |reason: &str| (service_words(reason), palette.error_text);
        if let Some(notice) = &self.notice {
            return refused(notice);
        }
        if let Some(Gesture::Link { from, target, .. }) = &self.gesture {
            match target {
                Some(Ok(to)) => return joined(Key::PatchWillConnect, *from, *to),
                Some(Err(reason)) => return refused(reason),
                None => {}
            }
        }
        if let Some(linking) = &self.linking {
            return match linking.verdict() {
                Some((to, Verdict::Connect)) => joined(Key::PatchWillConnect, linking.from, to),
                Some((to, Verdict::Disconnect(_))) => {
                    joined(Key::PatchWillDisconnect, linking.from, to)
                }
                Some((_, Verdict::Refused(reason))) => refused(reason),
                None => {
                    let slots = [("name", name(linking.from))];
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
