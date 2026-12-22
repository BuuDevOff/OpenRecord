//! What the patchbay changes on its selection beside gain and mute
//! (TASK.md 6.1y): where the selected links read their source, before or
//! after its fader, and how the selected boxes line up.
//!
//! - **Tap:** P, or the link menu, makes the selected links read their
//!   source before the fader (pre-fader) or after it (post-fader). A
//!   processor has no fader, so its links keep reading its output. An
//!   input, a bus or a track has the same layout before and after its
//!   fader, so a link's channel map fits either tap.
//! - **Arrange:** the node menu of two boxes or more aligns their edges
//!   or centres ([`align`]); of three or more it spreads them evenly
//!   ([`distribute`]). Every box of the patchbay has the same size, so
//!   aligning their positions aligns their edges.
//!
//! Each is one undo step, sent through the routing service like every
//! other edit of the patchbay.

use gpui::Context;
use openrecord_domain::audio_routing::node_editor::{
    align, distribute, edit, Alignment, Axis, Item, Scene, Selection,
};
use openrecord_domain::audio_routing::{
    ConnectionId, NodeRef, Point, RoutingCommand, RoutingDocument, TapPoint,
};

use super::PatchbayView;

/// What the boxes of the selection are lined up by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Arrange {
    /// Edges or centres on one line.
    Align(Alignment),
    /// Equal gaps along an axis.
    Distribute(Axis),
}

/// The arrangements the node menu offers, with their labels, in order.
pub(super) const ARRANGEMENTS: [(Arrange, &str); 8] = [
    (Arrange::Align(Alignment::Left), "Align left edges"),
    (Arrange::Align(Alignment::Right), "Align right edges"),
    (Arrange::Align(Alignment::Top), "Align top edges"),
    (Arrange::Align(Alignment::Bottom), "Align bottom edges"),
    (
        Arrange::Align(Alignment::CenterX),
        "Align centres vertically",
    ),
    (
        Arrange::Align(Alignment::CenterY),
        "Align centres horizontally",
    ),
    (
        Arrange::Distribute(Axis::Horizontal),
        "Distribute horizontally",
    ),
    (Arrange::Distribute(Axis::Vertical), "Distribute vertically"),
];

/// The boxes needed for `arrange`: two to align, three to distribute.
pub(super) const fn boxes_needed(arrange: Arrange) -> usize {
    match arrange {
        Arrange::Align(_) => 2,
        Arrange::Distribute(_) => 3,
    }
}

/// The selected boxes that line up: nodes shown on their own, with
/// where they are drawn. A collapsed group keeps its members where they
/// are.
pub(super) fn arranged_boxes(scene: &Scene, selection: &Selection) -> Vec<(NodeRef, Point)> {
    selection
        .items()
        .iter()
        .filter_map(|item| match item {
            Item::Node(node) => scene.position(*node).map(|at| (*node, at)),
            Item::Group(_) => None,
        })
        .collect()
}

/// Where `boxes` go once arranged by `arrange`.
pub(super) fn arranged(boxes: &[(NodeRef, Point)], arrange: Arrange) -> Vec<(NodeRef, Point)> {
    if boxes.len() < boxes_needed(arrange) {
        return boxes.to_vec();
    }
    match arrange {
        Arrange::Align(alignment) => align(boxes, alignment),
        Arrange::Distribute(axis) => distribute(boxes, axis),
    }
}

/// The links among `links` whose source has a fader: every link but the
/// ones leaving a processor.
pub(super) fn tappable(document: &RoutingDocument, links: &[ConnectionId]) -> Vec<ConnectionId> {
    links
        .iter()
        .copied()
        .filter(|id| {
            document
                .connection(*id)
                .is_some_and(|c| !matches!(c.from, NodeRef::Processor(_)))
        })
        .collect()
}

/// The command that makes `links` read their source at `tap`, as one
/// step; `Ok(None)` when they all already do. A link out of a processor
/// is left as it is.
pub(super) fn tap_command(
    document: &RoutingDocument,
    links: &[ConnectionId],
    tap: TapPoint,
) -> Result<Option<RoutingCommand>, String> {
    let mut commands = Vec::new();
    for id in tappable(document, links) {
        if document.connection(id).is_some_and(|c| c.tap != tap) {
            commands.push(edit::link_tap_command(document, id, tap).map_err(|e| e.to_string())?);
        }
    }
    Ok((!commands.is_empty()).then_some(RoutingCommand::Batch(commands)))
}

/// The tap the selected links go to from `link`'s: pre-fader unless it
/// already is.
pub(super) fn next_tap(document: &RoutingDocument, link: ConnectionId) -> TapPoint {
    match document.connection(link).map(|c| c.tap) {
        Some(TapPoint::PreFader) => TapPoint::PostFader,
        _ => TapPoint::PreFader,
    }
}

impl PatchbayView {
    /// Make the selected links read their source at `tap`, as one undo
    /// step.
    pub(super) fn set_links_tap(&mut self, tap: TapPoint, cx: &mut Context<'_, Self>) {
        let links: Vec<ConnectionId> = self.selection.links().iter().copied().collect();
        if links.is_empty() {
            return;
        }
        self.request_edit(move |draft| tap_command(draft, &links, tap), false, cx);
    }

    /// P: the selected links to the other tap than the first one's.
    pub(super) fn toggle_links_tap(&mut self, cx: &mut Context<'_, Self>) {
        let Some(first) = tappable(
            &self.document,
            &self.selection.links().iter().copied().collect::<Vec<_>>(),
        )
        .first()
        .copied() else {
            return;
        };
        let tap = next_tap(&self.document, first);
        self.set_links_tap(tap, cx);
    }

    /// Line up the selected boxes, as one undo step.
    pub(super) fn arrange(&mut self, arrange: Arrange, cx: &mut Context<'_, Self>) {
        let boxes = arranged_boxes(&self.scene, &self.selection);
        if boxes.len() < boxes_needed(arrange) {
            return;
        }
        let moves = arranged(&boxes, arrange);
        // Drawn where they go until the routing has the move.
        self.settling.clone_from(&moves);
        self.rebuild();
        self.request_edit(
            move |draft| Ok(edit::move_command(draft, &moves)),
            false,
            cx,
        );
    }
}
