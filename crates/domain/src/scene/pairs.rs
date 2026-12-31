//! Which item of one canvas stands for which item of the other (ADR-0458).
//!
//! A scene may place one source several times on a canvas: its instances.
//! What an item shows is then not enough to tell which item of the other
//! canvas goes with it. Items are paired one to one, among those that show
//! the same source or scene:
//!
//! 1. an item made for the other canvas pairs with the one it was made for
//!    ([`SceneItem::stands_for`]);
//! 2. those left pair with one that has the same name, in draw order;
//! 3. those left after that pair in draw order.
//!
//! Steps 2 and 3 are for items that were placed apart, or saved before the
//! link existed. With one instance on each canvas they always pair, as they
//! did then.

use crate::ids::SceneItemId;
use crate::studio::StudioCanvas;

use super::item::{find, walk, Scene, SceneItem};

/// Whether two items that show the same may be paired.
type Rule = fn(&SceneItem, &SceneItem) -> bool;

/// The pairs among `pc` and `mobile`, which all show the same.
fn pairs(pc: Vec<&SceneItem>, mobile: Vec<&SceneItem>) -> Vec<(SceneItemId, SceneItemId)> {
    let rules: [Rule; 3] = [
        |one, other| one.stands_for == Some(other.id) || other.stands_for == Some(one.id),
        |one, other| one.name == other.name,
        |_, _| true,
    ];
    let (mut waiting, mut free) = (pc, mobile);
    let mut found = Vec::with_capacity(waiting.len().min(free.len()));
    for alike in rules {
        waiting.retain(|one| {
            let Some(at) = free.iter().position(|other| alike(one, other)) else {
                return true;
            };
            found.push((one.id, free.remove(at).id));
            false
        });
    }
    found
}

/// The sources and scenes `item` shows: itself, or the members of a group.
fn leaves(item: &SceneItem) -> impl Iterator<Item = &SceneItem> {
    walk(std::slice::from_ref(item)).filter(|shown| !shown.is_group())
}

impl Scene {
    /// The item of the other canvas's list that stands for `item`, of either
    /// list, by the rule of this module. `None` for a group, and while the
    /// Mobile canvas follows: one item is then on both.
    #[must_use]
    pub fn paired(&self, item: &SceneItem) -> Option<SceneItemId> {
        if item.is_group() || !self.has_own_mobile_items() {
            return None;
        }
        let showing = |canvas| -> Vec<&SceneItem> {
            walk(self.items_on(canvas))
                .filter(|other| other.content == item.content)
                .collect()
        };
        pairs(showing(StudioCanvas::Pc), showing(StudioCanvas::Mobile))
            .into_iter()
            .find_map(|(pc, mobile)| {
                if pc == item.id {
                    Some(mobile)
                } else {
                    (mobile == item.id).then_some(pc)
                }
            })
    }

    /// The items of `canvas` that stand for `item`, of either list: the one
    /// it is paired with, or for a group those of its members. A group all
    /// of whose members are among them stands for them. An item `canvas`
    /// shows itself stands for itself.
    #[must_use]
    pub fn counterparts(&self, canvas: StudioCanvas, item: &SceneItem) -> Vec<SceneItemId> {
        let there = self.items_on(canvas);
        if find(there, item.id).is_some() {
            return vec![item.id];
        }
        let paired: Vec<SceneItemId> = leaves(item).filter_map(|leaf| self.paired(leaf)).collect();
        let mut found = Vec::new();
        for other in there {
            let members = other.members();
            let whole = !members.is_empty() && members.iter().all(|m| paired.contains(&m.id));
            if whole || paired.contains(&other.id) {
                found.push(other.id);
            } else {
                found.extend(
                    members
                        .iter()
                        .map(|m| m.id)
                        .filter(|id| paired.contains(id)),
                );
            }
        }
        found
    }

    /// Whether `canvas` shows `item`, of either list, too: an item there
    /// stands for it, or for each member of a group, whatever the place and
    /// the order. An empty group is shown on its own canvas only.
    #[must_use]
    pub fn is_shown_on(&self, canvas: StudioCanvas, item: &SceneItem) -> bool {
        if find(self.items_on(canvas), item.id).is_some() {
            return true;
        }
        let mut shown = leaves(item).peekable();
        shown.peek().is_some() && shown.all(|leaf| self.paired(leaf).is_some())
    }
}

#[cfg(test)]
mod tests;
