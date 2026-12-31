//! How the selected boxes of the patchbay line up (TASK.md 6.1y): the
//! node menu of two boxes or more aligns their edges or centres
//! ([`align`]); of three or more it spreads them evenly ([`distribute`]).
//! Every box of the patchbay has the same size, so aligning their
//! positions aligns their edges.
//!
//! Each is one undo step, sent through the routing service like every
//! other edit of the patchbay.

use gpui::Context;
use openrecord_domain::audio_routing::node_editor::{
    align, distribute, edit, Alignment, Axis, Item, Scene, Selection,
};
use openrecord_domain::audio_routing::{NodeRef, Point};

use super::PatchbayView;
use crate::locale::Key;

/// What the boxes of the selection are lined up by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Arrange {
    /// Edges or centres on one line.
    Align(Alignment),
    /// Equal gaps along an axis.
    Distribute(Axis),
}

/// The arrangements the node menu offers, with their labels, in order.
pub(super) const ARRANGEMENTS: [(Arrange, Key); 8] = [
    (Arrange::Align(Alignment::Left), Key::PatchAlignLeft),
    (Arrange::Align(Alignment::Right), Key::PatchAlignRight),
    (Arrange::Align(Alignment::Top), Key::PatchAlignTop),
    (Arrange::Align(Alignment::Bottom), Key::PatchAlignBottom),
    (Arrange::Align(Alignment::CenterX), Key::PatchAlignCentresX),
    (Arrange::Align(Alignment::CenterY), Key::PatchAlignCentresY),
    (Arrange::Distribute(Axis::Horizontal), Key::PatchDistributeX),
    (Arrange::Distribute(Axis::Vertical), Key::PatchDistributeY),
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
            Item::Group(_) | Item::Sink(_) => None,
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

impl PatchbayView {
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
