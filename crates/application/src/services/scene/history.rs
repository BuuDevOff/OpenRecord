//! Bounded undo and redo history with deterministic coalescing
//! (ADR-0026).
//!
//! Each entry is an [`EditLabel`] and the inverse [`Edit`] that undoes it.
//! A new edit clears the redo stack. At most [`HISTORY_CAPACITY`] entries
//! are kept; the oldest are dropped.
//!
//! Repeated edits of one gesture (a drag, a key held down) merge into one
//! entry: an edit may carry a [`CoalesceKey`], and consecutive edits with
//! the same label and an equal key keep the first edit's inverse, which
//! restores the state from before the gesture. The clock is never used.
//! Undo, redo, an edit with another key or without one, and
//! `end_gesture` end the merge.

use std::collections::VecDeque;

use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};

use super::edit::Edit;

/// Most entries kept for undo.
pub const HISTORY_CAPACITY: usize = 100;

/// Identifier of one user gesture, from `SceneService::begin_gesture`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GestureId(pub(super) u64);

/// What a coalescing edit changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CoalesceTarget {
    /// An item of a scene.
    Item {
        /// The scene holding the item.
        scene: SceneId,
        /// The item.
        item: SceneItemId,
    },
    /// A scene, or several items of its PC canvas together.
    Scene(SceneId),
    /// Several items of the Mobile canvas of a scene together (ADR-0419).
    Mobile(SceneId),
    /// A source.
    Source(SourceId),
}

/// Edits with an equal key, made one after another, merge into one entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CoalesceKey {
    /// What the edit changes.
    pub target: CoalesceTarget,
    /// The gesture it belongs to.
    pub gesture: GestureId,
}

/// What an entry did, for "Undo …" and "Redo …" in menus and accessible
/// names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EditLabel {
    /// A scene was added.
    AddScene,
    /// A scene was duplicated.
    DuplicateScene,
    /// A scene was removed.
    RemoveScene,
    /// A scene was renamed.
    RenameScene,
    /// A scene was moved in the list.
    MoveScene,
    /// A source was added to a scene.
    AddSource,
    /// A source already in the collection was placed again (ADR-0458).
    PlaceSource,
    /// A scene was placed in another scene.
    AddNestedScene,
    /// Items were removed.
    RemoveItems,
    /// An item was renamed.
    RenameItem,
    /// An item was duplicated.
    DuplicateItem,
    /// An item was moved.
    MoveItem,
    /// An item was shown.
    ShowItem,
    /// An item was hidden.
    HideItem,
    /// An item was locked.
    LockItem,
    /// An item was unlocked.
    UnlockItem,
    /// An item was moved, scaled, rotated, cropped or bounded.
    TransformItem,
    /// Items were grouped.
    Group,
    /// A group was ungrouped.
    Ungroup,
    /// A source was renamed.
    RenameSource,
    /// The settings of a source changed.
    EditSource,
    /// Scenes were imported from a file.
    Import,
    /// The collection was renamed.
    RenameCollection,
    /// The blend mode of an item changed (ADR-0127).
    BlendItem,
    /// A filter was added to an item.
    AddFilter,
    /// A filter was removed from an item.
    RemoveFilter,
    /// A filter was moved in its item's chain.
    MoveFilter,
    /// The settings of a filter changed.
    EditFilter,
    /// A filter was switched on (ADR-0144).
    EnableFilter,
    /// A filter was switched off (ADR-0144).
    DisableFilter,
    /// The scale filter of items changed (ADR-0293).
    ScaleItem,
    /// A blurred background was given to an item, or taken away.
    BackgroundItem,
    /// The opacity of an item changed (ADR-0458).
    OpacityItem,
    /// Items were copied to a scene.
    PasteItems,
    /// The filters of an item were copied to others.
    PasteFilters,
    /// Items of one canvas were put on the other (ADR-0419).
    PutOnCanvas,
    /// The timeline of an item changed (ADR-0463).
    AnimateItem,
    /// A scene was made a layer over the others (ADR-0464).
    AddLayer,
    /// A layer was taken away; its scene stays.
    RemoveLayer,
    /// A layer was moved in front of another or behind it.
    MoveLayer,
    /// A layer was switched on.
    ShowLayer,
    /// A layer was switched off.
    HideLayer,
    /// Where a layer shows or how it comes and goes changed.
    EditLayer,
}

impl EditLabel {
    /// The label of an item shown or hidden.
    pub(super) const fn of_visibility(visible: bool) -> Self {
        if visible {
            Self::ShowItem
        } else {
            Self::HideItem
        }
    }

    /// The label of an item locked or unlocked.
    pub(super) const fn of_lock(locked: bool) -> Self {
        if locked {
            Self::LockItem
        } else {
            Self::UnlockItem
        }
    }

    /// The label, sentence case, to follow "Undo " or "Redo ".
    #[must_use]
    pub const fn text(self) -> &'static str {
        match self {
            Self::AddScene => "Add scene",
            Self::DuplicateScene => "Duplicate scene",
            Self::RemoveScene => "Remove scene",
            Self::RenameScene => "Rename scene",
            Self::MoveScene => "Move scene",
            Self::AddSource => "Add source",
            Self::PlaceSource => "Place source",
            Self::AddNestedScene => "Add nested scene",
            Self::RemoveItems => "Remove item",
            Self::RenameItem => "Rename item",
            Self::DuplicateItem => "Duplicate item",
            Self::MoveItem => "Move item",
            Self::ShowItem => "Show item",
            Self::HideItem => "Hide item",
            Self::LockItem => "Lock item",
            Self::UnlockItem => "Unlock item",
            Self::TransformItem => "Transform item",
            Self::Group => "Group items",
            Self::Ungroup => "Ungroup",
            Self::RenameSource => "Rename source",
            Self::EditSource => "Edit source",
            Self::Import => "Import scenes",
            Self::RenameCollection => "Rename collection",
            Self::BlendItem => "Change blend mode",
            Self::AddFilter => "Add filter",
            Self::RemoveFilter => "Remove filter",
            Self::MoveFilter => "Move filter",
            Self::EditFilter => "Edit filter",
            Self::EnableFilter => "Turn filter on",
            Self::DisableFilter => "Turn filter off",
            Self::ScaleItem => "Change scale filter",
            Self::BackgroundItem => "Change blurred background",
            Self::OpacityItem => "Change opacity",
            Self::PasteItems => "Paste item",
            Self::PasteFilters => "Paste filters",
            Self::PutOnCanvas => "Put on the other canvas",
            Self::AnimateItem => "Change animation",
            Self::AddLayer => "Add layer",
            Self::RemoveLayer => "Remove layer",
            Self::MoveLayer => "Move layer",
            Self::ShowLayer => "Show layer",
            Self::HideLayer => "Hide layer",
            Self::EditLayer => "Edit layer",
        }
    }
}

/// One undo or redo entry.
#[derive(Debug, Clone)]
pub(super) struct Entry {
    pub(super) label: EditLabel,
    /// The edit that undoes (on the undo stack) or redoes (on the redo
    /// stack) the entry.
    pub(super) edit: Edit,
    key: Option<CoalesceKey>,
}

impl Entry {
    pub(super) fn new(label: EditLabel, edit: Edit) -> Self {
        Self {
            label,
            edit,
            key: None,
        }
    }
}

/// The undo and redo stacks.
#[derive(Debug)]
pub(super) struct History {
    undo: VecDeque<Entry>,
    redo: Vec<Entry>,
    capacity: usize,
    /// Whether the next edit with the last entry's key merges into it.
    merging: bool,
}

impl History {
    pub(super) fn new(capacity: usize) -> Self {
        Self {
            undo: VecDeque::new(),
            redo: Vec::new(),
            capacity: capacity.max(1),
            merging: false,
        }
    }

    /// Record a new edit by its inverse. Returns `true` when it merged
    /// into the last entry.
    pub(super) fn record(
        &mut self,
        label: EditLabel,
        inverse: Edit,
        key: Option<CoalesceKey>,
    ) -> bool {
        self.redo.clear();
        if let (Some(key), true) = (key, self.merging) {
            if self
                .undo
                .back()
                .is_some_and(|last| last.label == label && last.key == Some(key))
            {
                // Keep the oldest inverse: it restores the state from
                // before the gesture.
                return true;
            }
        }
        self.push_undo(Entry {
            label,
            edit: inverse,
            key,
        });
        self.merging = key.is_some();
        false
    }

    /// Stop merging if the last entry belongs to `gesture`.
    pub(super) fn end_gesture(&mut self, gesture: GestureId) {
        if self
            .undo
            .back()
            .and_then(|last| last.key)
            .is_some_and(|key| key.gesture == gesture)
        {
            self.merging = false;
        }
    }

    fn push_undo(&mut self, entry: Entry) {
        self.undo.push_back(entry);
        while self.undo.len() > self.capacity {
            self.undo.pop_front();
        }
    }

    /// Take the entry to undo.
    pub(super) fn pop_undo(&mut self) -> Option<Entry> {
        self.merging = false;
        self.undo.pop_back()
    }

    /// Put back an entry whose undo failed.
    pub(super) fn restore_undo(&mut self, entry: Entry) {
        self.undo.push_back(entry);
    }

    /// Take the entry to redo.
    pub(super) fn pop_redo(&mut self) -> Option<Entry> {
        self.merging = false;
        self.redo.pop()
    }

    /// Put back an entry whose redo failed.
    pub(super) fn restore_redo(&mut self, entry: Entry) {
        self.redo.push(entry);
    }

    /// Record an undone entry for redo, by the edit that redoes it.
    pub(super) fn push_redo(&mut self, entry: Entry) {
        self.redo.push(entry);
    }

    /// Record a redone entry for undo, keeping the redo stack.
    pub(super) fn push_redone(&mut self, entry: Entry) {
        self.push_undo(entry);
    }

    pub(super) fn undo_label(&self) -> Option<EditLabel> {
        self.undo.back().map(|entry| entry.label)
    }

    pub(super) fn redo_label(&self) -> Option<EditLabel> {
        self.redo.last().map(|entry| entry.label)
    }

    pub(super) fn undo_len(&self) -> usize {
        self.undo.len()
    }

    pub(super) fn redo_len(&self) -> usize {
        self.redo.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(n: usize) -> Edit {
        Edit::MoveScene {
            scene: SceneId::from_raw(1),
            to: n,
        }
    }

    #[allow(clippy::unnecessary_wraps)] // `record` takes an option
    fn key(gesture: u64) -> Option<CoalesceKey> {
        Some(CoalesceKey {
            target: CoalesceTarget::Scene(SceneId::from_raw(1)),
            gesture: GestureId(gesture),
        })
    }

    #[test]
    fn equal_keys_merge_and_keep_the_oldest_inverse() {
        let mut history = History::new(10);
        assert!(!history.record(EditLabel::MoveScene, edit(0), key(1)));
        assert!(history.record(EditLabel::MoveScene, edit(1), key(1)));
        assert!(history.record(EditLabel::MoveScene, edit(2), key(1)));
        assert_eq!(history.undo_len(), 1);
        assert_eq!(history.pop_undo().unwrap().edit, edit(0));
    }

    #[test]
    fn other_keys_labels_and_plain_edits_do_not_merge() {
        let mut history = History::new(10);
        history.record(EditLabel::MoveScene, edit(0), key(1));
        history.record(EditLabel::MoveScene, edit(1), key(2));
        history.record(EditLabel::RenameScene, edit(2), key(2));
        history.record(EditLabel::RenameScene, edit(3), None);
        history.record(EditLabel::RenameScene, edit(4), None);
        assert_eq!(history.undo_len(), 5);
    }

    #[test]
    fn a_plain_edit_between_two_keyed_ones_ends_the_merge() {
        let mut history = History::new(10);
        history.record(EditLabel::MoveScene, edit(0), key(1));
        history.record(EditLabel::RenameScene, edit(1), None);
        history.record(EditLabel::MoveScene, edit(2), key(1));
        assert_eq!(history.undo_len(), 3);
    }

    #[test]
    fn ending_the_gesture_ends_the_merge() {
        let mut history = History::new(10);
        history.record(EditLabel::MoveScene, edit(0), key(1));
        history.end_gesture(GestureId(2));
        assert!(history.record(EditLabel::MoveScene, edit(1), key(1)));
        history.end_gesture(GestureId(1));
        assert!(!history.record(EditLabel::MoveScene, edit(2), key(1)));
        assert_eq!(history.undo_len(), 2);
    }

    #[test]
    fn undo_and_redo_end_the_merge() {
        let mut history = History::new(10);
        history.record(EditLabel::MoveScene, edit(0), key(1));
        history.record(EditLabel::MoveScene, edit(1), key(1));
        let undone = history.pop_undo().unwrap();
        history.push_redo(Entry::new(undone.label, edit(9)));
        let redone = history.pop_redo().unwrap();
        history.push_redone(Entry::new(redone.label, undone.edit));
        assert!(!history.record(EditLabel::MoveScene, edit(2), key(1)));
        assert_eq!(history.undo_len(), 2);
    }

    #[test]
    fn a_new_edit_clears_redo() {
        let mut history = History::new(10);
        history.record(EditLabel::AddScene, edit(0), None);
        let entry = history.pop_undo().unwrap();
        history.push_redo(entry);
        assert_eq!(history.redo_label(), Some(EditLabel::AddScene));
        history.record(EditLabel::RenameScene, edit(1), None);
        assert_eq!(history.redo_len(), 0);
        assert_eq!(history.undo_label(), Some(EditLabel::RenameScene));
    }

    #[test]
    fn the_capacity_drops_the_oldest_entries() {
        let mut history = History::new(3);
        for n in 0..5 {
            history.record(EditLabel::MoveScene, edit(n), None);
        }
        assert_eq!(history.undo_len(), 3);
        let kept: Vec<Edit> = std::iter::from_fn(|| history.pop_undo().map(|e| e.edit)).collect();
        assert_eq!(kept, [edit(4), edit(3), edit(2)]);
    }

    #[test]
    fn every_label_reads_as_a_short_phrase() {
        assert_eq!(EditLabel::RenameScene.text(), "Rename scene");
        assert_eq!(EditLabel::Import.text(), "Import scenes");
        assert_eq!(EditLabel::BlendItem.text(), "Change blend mode");
        assert_eq!(EditLabel::DisableFilter.text(), "Turn filter off");
    }
}
