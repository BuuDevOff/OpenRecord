//! The scene service (ADR-0026).

use std::collections::HashSet;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::{
    self, normalize_name, ItemContent, ItemLocation, RenderList, Scene, SceneCollection,
    SceneError, SceneItem, Transform,
};
use openrecord_domain::source::{Source, SourceKind, SourceRegion};

use super::edit::Edit;
use super::history::{
    CoalesceKey, CoalesceTarget, EditLabel, Entry, GestureId, History, HISTORY_CAPACITY,
};
use super::import;
use super::items::{self, Ids};
use super::notify::{Notifier, SceneSubscription};
use super::playlists::PlaylistBoard;
use super::sounds::SoundBoard;
use crate::errors::ApplicationError;
use crate::in_memory::InMemorySceneRepository;
use crate::ports::scenes::{CollectionKey, SceneCollectionRepository, SceneDocument};

/// Whether the latest changes reached the repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveState {
    /// Everything is saved.
    Saved,
    /// Changes are waiting for the next [`SceneService::flush`].
    Pending,
    /// The last flush failed with this message; the changes stay in
    /// memory and the next flush tries again.
    Failed(String),
}

struct State {
    collection: Arc<SceneCollection>,
    active: Option<SceneId>,
    ids: Ids,
    history: History,
    revision: u64,
    /// Collections opened in place of the first one: one more at each
    /// [`SceneService::open_document`].
    opened: u64,
}

struct SaveStatus {
    revision: u64,
    failure: Option<String>,
}

/// The one place that edits the scene collection.
///
/// # Threading
///
/// Edits, undo, redo and `set_active` change memory only, under a lock
/// held while one edit is applied to a copy of the collection; they never
/// call a port, so the UI thread may call them. [`SceneService::flush`] is
/// the only method that blocks on the disk: call it from a background
/// executor. It holds its own lock across the repository call, which no
/// other method takes, so edits and [`SceneService::save_state`] never
/// wait for the disk. [`SceneService::revision`] is lock-free.
///
/// # Edits
///
/// Every intent builds one [`Edit`], applies it to a copy of the
/// collection, and swaps the copy in only on success: a refused intent
/// changes nothing, not even the history or the identifier allocator. An
/// intent that changes nothing records nothing. The active scene is saved
/// but is not part of the history.
pub struct SceneService {
    state: Mutex<State>,
    revision: Arc<AtomicU64>,
    /// Serialises flushes. Held across the repository call, and taken by
    /// [`SceneService::flush`] only.
    flushing: Mutex<()>,
    /// What the last flush did. Held only to read or update it, never
    /// across a repository call.
    save: Mutex<SaveStatus>,
    notifier: Notifier,
    repository: Arc<dyn SceneCollectionRepository>,
    gestures: AtomicU64,
    /// What the media playlists of the collection play (ADR-0274).
    playlists: Arc<PlaylistBoard>,
    /// What the videos of the collection play, for their sound (ADR-0304).
    sounds: Arc<SoundBoard>,
}

impl fmt::Debug for SceneService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SceneService")
            .field("revision", &self.revision())
            .finish_non_exhaustive()
    }
}

fn unchanged(before: &SceneCollection, after: &SceneCollection) -> bool {
    before.name() == after.name()
        && before.sources() == after.sources()
        && before.scenes().len() == after.scenes().len()
        && before
            .scenes()
            .iter()
            .zip(after.scenes())
            .all(|(old, new)| Arc::ptr_eq(old, new) || old == new)
}

fn scene_of(collection: &SceneCollection, id: SceneId) -> Result<&Scene, SceneError> {
    collection.scene(id).ok_or(SceneError::UnknownScene(id))
}

fn item_of(scene: &Scene, id: SceneItemId) -> Result<&SceneItem, SceneError> {
    scene.item(id).ok_or(SceneError::UnknownItem(id))
}

impl SceneService {
    /// A service over `repository`, starting from what it holds, or from
    /// an empty collection when it holds nothing. The loaded document is
    /// repaired (see [`SceneDocument::repaired`]) and saved again on the
    /// next flush if that changed it.
    pub fn new(repository: Arc<dyn SceneCollectionRepository>) -> Result<Self, ApplicationError> {
        let loaded = repository.load()?;
        Ok(Self::from_loaded(repository, loaded))
    }

    /// [`SceneService::new`] with the document already loaded from
    /// `repository`, or `None` when it held nothing.
    pub(super) fn from_loaded(
        repository: Arc<dyn SceneCollectionRepository>,
        loaded: Option<SceneDocument>,
    ) -> Self {
        let (document, revision) = match loaded {
            Some(loaded) => {
                let repaired = loaded.clone().repaired();
                let revision = u64::from(repaired != loaded);
                (repaired, revision)
            }
            None => (SceneDocument::empty(), 0),
        };
        Self::with_document(repository, document, revision)
    }

    /// A service over an in-memory repository, starting empty. Nothing
    /// survives the process.
    #[must_use]
    pub fn in_memory() -> Self {
        Self::with_document(
            Arc::new(InMemorySceneRepository::default()),
            SceneDocument::empty(),
            0,
        )
    }

    fn with_document(
        repository: Arc<dyn SceneCollectionRepository>,
        document: SceneDocument,
        revision: u64,
    ) -> Self {
        let shared = Arc::new(AtomicU64::new(revision));
        Self {
            state: Mutex::new(State {
                collection: Arc::new(document.collection),
                active: document.active,
                ids: Ids {
                    next: document.next_id,
                },
                history: History::new(HISTORY_CAPACITY),
                revision,
                opened: 0,
            }),
            notifier: Notifier::new(Arc::clone(&shared)),
            revision: shared,
            flushing: Mutex::new(()),
            save: Mutex::new(SaveStatus {
                revision: 0,
                failure: None,
            }),
            repository,
            gestures: AtomicU64::new(1),
            playlists: Arc::default(),
            sounds: Arc::default(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn save_status(&self) -> MutexGuard<'_, SaveStatus> {
        self.save.lock().unwrap_or_else(PoisonError::into_inner)
    }

    // ----------------------------------------------------------------
    // Reading
    // ----------------------------------------------------------------

    /// What the media playlists play, written by the inputs that play
    /// them and read by the views (ADR-0274).
    #[must_use]
    pub fn playlists(&self) -> Arc<PlaylistBoard> {
        Arc::clone(&self.playlists)
    }

    /// What the videos and playlists play, written by the inputs that
    /// show them and followed by the audio engine (ADR-0304).
    #[must_use]
    pub fn sounds(&self) -> Arc<SoundBoard> {
        Arc::clone(&self.sounds)
    }

    /// The collection as it is now. Cheap: the scenes are shared.
    #[must_use]
    pub fn snapshot(&self) -> Arc<SceneCollection> {
        Arc::clone(&self.state().collection)
    }

    /// The collection as it is now and its key in the library, read as
    /// one; no key when it is not one of a library. Scene identifiers are
    /// per collection (ADR-0129), so whoever keeps one across a switch or
    /// a restart keeps this key with it.
    #[must_use]
    pub fn keyed_snapshot(&self) -> (Option<CollectionKey>, Arc<SceneCollection>) {
        let state = self.state();
        (self.repository.key(), Arc::clone(&state.collection))
    }

    /// The scene shown in Production; `None` only when there is no scene.
    #[must_use]
    pub fn active(&self) -> Option<SceneId> {
        self.state().active
    }

    /// The active scene, the collection it is one of and
    /// [`opened`](Self::opened), read as one: the scene of one collection
    /// is never looked up in another.
    #[must_use]
    pub fn on_air(&self) -> (Option<SceneId>, Arc<SceneCollection>, u64) {
        let state = self.state();
        (state.active, Arc::clone(&state.collection), state.opened)
    }

    /// A number that grows with every change of the collection or the
    /// active scene. Lock-free, so a compositor can poll it to keep a
    /// cached render list.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    /// How many collections were opened in place of the first one (a
    /// collection switch, ADR-0129). Identifiers are per collection, so a
    /// reader that keeps scene identifiers (the studio, ADR-0078) tells by
    /// this number that they may now name other scenes. Read it before the
    /// snapshot it goes with: a switch in between is then seen at the next
    /// read rather than missed.
    #[must_use]
    pub fn opened(&self) -> u64 {
        self.state().opened
    }

    /// Notifications of every change.
    #[must_use]
    pub fn subscribe(&self) -> SceneSubscription {
        self.notifier.subscribe()
    }

    /// The document to save or export.
    #[must_use]
    pub fn document(&self) -> SceneDocument {
        Self::document_of(&self.state())
    }

    fn document_of(state: &State) -> SceneDocument {
        SceneDocument {
            collection: SceneCollection::clone(&state.collection),
            active: state.active,
            next_id: state.ids.next,
        }
    }

    /// The render list of `scene` (see
    /// [`openrecord_domain::scene::render_list`]).
    pub fn render_list(
        &self,
        scene: SceneId,
        canvas: Size,
        size_of: &dyn Fn(SourceId) -> Option<Size>,
    ) -> Result<RenderList, SceneError> {
        scene::render_list(&self.snapshot(), scene, canvas, size_of)
    }

    /// What the next undo would undo.
    #[must_use]
    pub fn undo_label(&self) -> Option<EditLabel> {
        self.state().history.undo_label()
    }

    /// What the next redo would redo.
    #[must_use]
    pub fn redo_label(&self) -> Option<EditLabel> {
        self.state().history.redo_label()
    }

    /// Number of entries that can be undone.
    #[must_use]
    pub fn undo_depth(&self) -> usize {
        self.state().history.undo_len()
    }

    /// Number of entries that can be redone.
    #[must_use]
    pub fn redo_depth(&self) -> usize {
        self.state().history.redo_len()
    }

    // ----------------------------------------------------------------
    // Machinery
    // ----------------------------------------------------------------

    fn bump(&self, state: &mut State) {
        state.revision += 1;
        self.revision.store(state.revision, Ordering::Release);
    }

    /// Point `active` at an existing scene: keep it if it exists, else
    /// the scene now at its former position (or the last one), else none.
    fn repair_active(state: &mut State, former_index: Option<usize>) {
        let collection = &state.collection;
        if state
            .active
            .is_some_and(|id| collection.scene(id).is_some())
        {
            return;
        }
        let scenes = collection.scenes();
        state.active = if scenes.is_empty() {
            None
        } else {
            let index = former_index.unwrap_or(0).min(scenes.len() - 1);
            Some(scenes[index].id)
        };
    }

    /// Apply `edit` and record it. Returns whether anything changed.
    fn commit(
        &self,
        state: &mut State,
        label: EditLabel,
        key: Option<CoalesceKey>,
        edit: Edit,
    ) -> Result<bool, SceneError> {
        let mut work = SceneCollection::clone(&state.collection);
        let inverse = edit.apply(&mut work)?;
        if unchanged(&state.collection, &work) {
            return Ok(false);
        }
        let former_index = state
            .active
            .and_then(|active| state.collection.scene_index(active));
        state.collection = Arc::new(work);
        state.history.record(label, inverse, key);
        Self::repair_active(state, former_index);
        self.bump(state);
        Ok(true)
    }

    /// Run an intent: `plan` reads the collection and hands out
    /// identifiers, and returns the edit and the intent's result.
    pub(super) fn run<T>(
        &self,
        label: EditLabel,
        key: Option<CoalesceKey>,
        plan: impl FnOnce(&SceneCollection, &mut Ids) -> Result<(Edit, T), SceneError>,
    ) -> Result<T, SceneError> {
        let mut state = self.state();
        let mut ids = state.ids;
        let (edit, output) = plan(&state.collection, &mut ids)?;
        let changed = self.commit(&mut state, label, key, edit)?;
        state.ids = ids;
        drop(state);
        if changed {
            self.notifier.notify();
        }
        Ok(output)
    }

    pub(super) fn key(target: CoalesceTarget, gesture: Option<GestureId>) -> Option<CoalesceKey> {
        gesture.map(|gesture| CoalesceKey { target, gesture })
    }

    // ----------------------------------------------------------------
    // History
    // ----------------------------------------------------------------

    /// Undo the last entry; returns its label, or `None` when there is
    /// nothing to undo.
    pub fn undo(&self) -> Result<Option<EditLabel>, SceneError> {
        self.step(true)
    }

    /// Redo the last undone entry; returns its label, or `None` when there
    /// is nothing to redo.
    pub fn redo(&self) -> Result<Option<EditLabel>, SceneError> {
        self.step(false)
    }

    fn step(&self, undo: bool) -> Result<Option<EditLabel>, SceneError> {
        let mut state = self.state();
        let entry = if undo {
            state.history.pop_undo()
        } else {
            state.history.pop_redo()
        };
        let Some(entry) = entry else {
            return Ok(None);
        };
        let mut work = SceneCollection::clone(&state.collection);
        match entry.edit.clone().apply(&mut work) {
            Ok(opposite) => {
                let former_index = state
                    .active
                    .and_then(|active| state.collection.scene_index(active));
                state.collection = Arc::new(work);
                let label = entry.label;
                if undo {
                    state.history.push_redo(Entry::new(label, opposite));
                } else {
                    state.history.push_redone(Entry::new(label, opposite));
                }
                Self::repair_active(&mut state, former_index);
                self.bump(&mut state);
                drop(state);
                self.notifier.notify();
                Ok(Some(label))
            }
            Err(error) => {
                if undo {
                    state.history.restore_undo(entry);
                } else {
                    state.history.restore_redo(entry);
                }
                Err(error)
            }
        }
    }

    /// Start a gesture: edits made with its identifier, one after another
    /// on the same target, merge into one undo entry.
    pub fn begin_gesture(&self) -> GestureId {
        GestureId(self.gestures.fetch_add(1, Ordering::Relaxed))
    }

    /// End a gesture: the next edit starts a new entry even with the same
    /// key.
    pub fn end_gesture(&self, gesture: GestureId) {
        self.state().history.end_gesture(gesture);
    }

    // ----------------------------------------------------------------
    // Active scene
    // ----------------------------------------------------------------

    /// Show `scene` in Production. Saved, but not part of the history.
    pub fn set_active(&self, scene: SceneId) -> Result<(), SceneError> {
        let mut state = self.state();
        if state.collection.scene(scene).is_none() {
            return Err(SceneError::UnknownScene(scene));
        }
        if state.active == Some(scene) {
            return Ok(());
        }
        state.active = Some(scene);
        self.bump(&mut state);
        drop(state);
        self.notifier.notify();
        Ok(())
    }

    // ----------------------------------------------------------------
    // Collection
    // ----------------------------------------------------------------

    /// Rename the collection. One undo entry; the name is trimmed and
    /// checked like a scene name.
    pub fn rename_collection(&self, name: &str) -> Result<(), SceneError> {
        self.run(EditLabel::RenameCollection, None, |_, _| {
            let name = normalize_name(name).map_err(SceneError::InvalidName)?;
            Ok((Edit::RenameCollection { name }, ()))
        })
    }

    // ----------------------------------------------------------------
    // Scenes
    // ----------------------------------------------------------------

    /// Add an empty scene at the end of the list. Without a name it is
    /// called `Scene`, or the first free `Scene 2`, `Scene 3`…; a name
    /// another scene has is refused.
    pub fn add_scene(&self, name: Option<&str>) -> Result<SceneId, SceneError> {
        self.run(EditLabel::AddScene, None, |collection, ids| {
            let name = match name {
                Some(raw) => {
                    let name = normalize_name(raw).map_err(SceneError::InvalidName)?;
                    if collection.scene_name_taken(&name, None) {
                        return Err(SceneError::DuplicateSceneName);
                    }
                    name
                }
                None => items::unique_name("Scene", |candidate| {
                    collection.scene_name_taken(candidate, None)
                }),
            };
            let id = ids.scene();
            Ok((
                Edit::InsertScene {
                    index: collection.scenes().len(),
                    scene: Scene::new(id, name),
                },
                id,
            ))
        })
    }

    /// Copy `scene` right after it, named `<name> 2` (or the first free
    /// number). Items get new identifiers and place the same sources, so
    /// the copy shares them.
    pub fn duplicate_scene(&self, scene: SceneId) -> Result<SceneId, SceneError> {
        self.run(EditLabel::DuplicateScene, None, |collection, ids| {
            let original = scene_of(collection, scene)?;
            let index = collection.scene_index(scene).unwrap_or_default();
            let name = items::next_free_name(&original.name, |candidate| {
                collection.scene_name_taken(candidate, None)
            });
            let id = ids.scene();
            let copy = Scene {
                id,
                name,
                items: original
                    .items
                    .iter()
                    .map(|item| items::with_fresh_ids(item, ids))
                    .collect(),
                mobile_items: None,
            };
            Ok((
                Edit::InsertScene {
                    index: index + 1,
                    scene: copy,
                },
                id,
            ))
        })
    }

    /// Remove `scene`, the items that place it in other scenes, and the
    /// sources only it placed. One undo restores all of it in place.
    pub fn remove_scene(&self, scene: SceneId) -> Result<(), SceneError> {
        self.run(EditLabel::RemoveScene, None, |collection, _| {
            let target = scene_of(collection, scene)?;
            let mut edits = Vec::new();
            for host in collection.scenes() {
                if host.id != scene && host.nested_scenes().any(|nested| nested == scene) {
                    edits.push(Edit::ReplaceItems {
                        scene: host.id,
                        items: items::remove_scene_placements(&host.items, scene),
                    });
                }
            }
            edits.push(Edit::RemoveScene { scene });
            for source in items::placed_sources(&target.items) {
                let elsewhere = collection.scenes().iter().any(|other| {
                    other.id != scene && other.placed_sources().any(|placed| placed == source)
                });
                if !elsewhere {
                    edits.push(Edit::RemoveSource { source });
                }
            }
            Ok((Edit::Batch(edits), ()))
        })
    }

    /// Rename `scene`; a name another scene has is refused.
    pub fn rename_scene(&self, scene: SceneId, name: &str) -> Result<(), SceneError> {
        self.run(EditLabel::RenameScene, None, |collection, _| {
            scene_of(collection, scene)?;
            let name = normalize_name(name).map_err(SceneError::InvalidName)?;
            if collection.scene_name_taken(&name, Some(scene)) {
                return Err(SceneError::DuplicateSceneName);
            }
            Ok((Edit::RenameScene { scene, name }, ()))
        })
    }

    /// Move `scene` to position `to` of the list (counted after it was
    /// taken out). Repeated moves with one gesture merge.
    pub fn move_scene(
        &self,
        scene: SceneId,
        to: usize,
        gesture: Option<GestureId>,
    ) -> Result<(), SceneError> {
        let key = Self::key(CoalesceTarget::Scene(scene), gesture);
        self.run(EditLabel::MoveScene, key, |_, _| {
            Ok((Edit::MoveScene { scene, to }, ()))
        })
    }

    // ----------------------------------------------------------------
    // Items
    // ----------------------------------------------------------------

    /// Add a new source of `kind` to `scene`, in front of every item.
    /// Without a name it is named after its kind (`Display`, then
    /// `Display 2`…). Returns the source and its item.
    pub fn add_source(
        &self,
        scene: SceneId,
        kind: SourceKind,
        name: Option<&str>,
    ) -> Result<(SourceId, SceneItemId), SceneError> {
        self.run(EditLabel::AddSource, None, |collection, ids| {
            let host = scene_of(collection, scene)?;
            let name = match name {
                Some(raw) => normalize_name(raw).map_err(SceneError::InvalidName)?,
                None => items::unique_name(kind.tag().label(), |candidate| {
                    collection
                        .sources()
                        .iter()
                        .any(|source| source.name == candidate)
                }),
            };
            let source = ids.source();
            let item = ids.item();
            let mut placed = host.items.clone();
            placed.push(SceneItem::new(item, ItemContent::Source(source)));
            Ok((
                Edit::Batch(vec![
                    Edit::InsertSource {
                        index: collection.sources().len(),
                        source: Source::new(source, name, kind),
                    },
                    Edit::ReplaceItems {
                        scene,
                        items: placed,
                    },
                ]),
                (source, item),
            ))
        })
    }

    /// Place the scene `nested` in `host`, in front of every item. Refused
    /// when it would form a cycle or nest too deep.
    pub fn add_nested_scene(
        &self,
        host: SceneId,
        nested: SceneId,
    ) -> Result<SceneItemId, SceneError> {
        self.run(EditLabel::AddNestedScene, None, |collection, ids| {
            collection.can_nest(host, nested)?;
            let mut placed = scene_of(collection, host)?.items.clone();
            let item = ids.item();
            placed.push(SceneItem::new(item, ItemContent::Scene(nested)));
            Ok((
                Edit::ReplaceItems {
                    scene: host,
                    items: placed,
                },
                item,
            ))
        })
    }

    /// Remove `items` from `scene` (a group takes its members), and the
    /// sources no item places any more. A source placed elsewhere stays.
    pub fn remove_items(&self, scene: SceneId, items: &[SceneItemId]) -> Result<(), SceneError> {
        self.run(EditLabel::RemoveItems, None, |collection, _| {
            if items.is_empty() {
                return Err(SceneError::NothingSelected);
            }
            let host = scene_of(collection, scene)?;
            for id in items {
                item_of(host, *id)?;
            }
            let selected: HashSet<SceneItemId> = items.iter().copied().collect();
            let mut kept = host.items.clone();
            let removed = items::remove(&mut kept, &selected);
            let mut edits = vec![Edit::ReplaceItems {
                scene,
                items: kept.clone(),
            }];
            let still_here = items::placed_sources(&kept);
            for source in items::placed_sources(&removed) {
                let elsewhere = still_here.contains(&source)
                    || collection.scenes().iter().any(|other| {
                        other.id != scene && other.placed_sources().any(|placed| placed == source)
                    });
                if !elsewhere {
                    edits.push(Edit::RemoveSource { source });
                }
            }
            Ok((Edit::Batch(edits), ()))
        })
    }

    /// Name `item`, or clear its name with `None` or a blank name.
    pub fn rename_item(
        &self,
        scene: SceneId,
        item: SceneItemId,
        name: Option<&str>,
    ) -> Result<(), SceneError> {
        self.run(EditLabel::RenameItem, None, |_, _| {
            let name = match name.map(str::trim) {
                None | Some("") => None,
                Some(raw) => Some(normalize_name(raw).map_err(SceneError::InvalidName)?),
            };
            Ok((Edit::SetItemName { scene, item, name }, ()))
        })
    }

    /// Copy `item` right in front of it, with new identifiers (a group's
    /// members too) and the same source or scene.
    pub fn duplicate_item(
        &self,
        scene: SceneId,
        item: SceneItemId,
    ) -> Result<SceneItemId, SceneError> {
        self.run(EditLabel::DuplicateItem, None, |collection, ids| {
            let host = scene_of(collection, scene)?;
            let original = item_of(host, item)?;
            let location = host.locate(item).ok_or(SceneError::UnknownItem(item))?;
            let copy = items::with_fresh_ids(original, ids);
            let id = copy.id;
            let mut placed = host.items.clone();
            items::insert(
                &mut placed,
                ItemLocation {
                    index: location.index + 1,
                    ..location
                },
                copy,
            )?;
            Ok((
                Edit::ReplaceItems {
                    scene,
                    items: placed,
                },
                id,
            ))
        })
    }

    /// Move `item` to `to`: another position in its list, into a group or
    /// out of one. The index counts after the item was taken out. An item
    /// that enters or leaves a group keeps its place on the canvas, which
    /// needs the group to be scaled evenly. Repeated moves with one
    /// gesture merge.
    pub fn move_item(
        &self,
        scene: SceneId,
        item: SceneItemId,
        to: ItemLocation,
        gesture: Option<GestureId>,
    ) -> Result<(), SceneError> {
        let key = Self::key(CoalesceTarget::Item { scene, item }, gesture);
        self.run(EditLabel::MoveItem, key, |collection, _| {
            let mut placed = scene_of(collection, scene)?.items.clone();
            let (mut moving, from) = items::take(&mut placed, item)?;
            if from.group != to.group {
                if let Some(group) = from.group {
                    let frame = group_transform(&placed, group)?;
                    moving.transform = moving
                        .transform
                        .leave_group(&frame)
                        .ok_or(SceneError::GroupNotUniform)?;
                }
                if let Some(group) = to.group {
                    if moving.is_group() {
                        return Err(SceneError::GroupInGroup);
                    }
                    let frame = group_transform(&placed, group)?;
                    moving.transform = moving
                        .transform
                        .enter_group(&frame)
                        .ok_or(SceneError::GroupNotUniform)?;
                }
            }
            items::insert(&mut placed, to, moving)?;
            Ok((
                Edit::ReplaceItems {
                    scene,
                    items: placed,
                },
                (),
            ))
        })
    }

    /// Show or hide `item`.
    pub fn set_item_visible(
        &self,
        scene: SceneId,
        item: SceneItemId,
        visible: bool,
    ) -> Result<(), SceneError> {
        let label = if visible {
            EditLabel::ShowItem
        } else {
            EditLabel::HideItem
        };
        self.run(label, None, |_, _| {
            Ok((
                Edit::SetItemVisible {
                    scene,
                    item,
                    visible,
                },
                (),
            ))
        })
    }

    /// Lock or unlock `item`.
    pub fn set_item_locked(
        &self,
        scene: SceneId,
        item: SceneItemId,
        locked: bool,
    ) -> Result<(), SceneError> {
        let label = if locked {
            EditLabel::LockItem
        } else {
            EditLabel::UnlockItem
        };
        self.run(label, None, |_, _| {
            Ok((
                Edit::SetItemLocked {
                    scene,
                    item,
                    locked,
                },
                (),
            ))
        })
    }

    /// Replace the transform of `item`; refused while it is locked.
    /// Repeated changes with one gesture merge.
    pub fn set_item_transform(
        &self,
        scene: SceneId,
        item: SceneItemId,
        transform: Transform,
        gesture: Option<GestureId>,
    ) -> Result<(), SceneError> {
        let key = Self::key(CoalesceTarget::Item { scene, item }, gesture);
        self.run(EditLabel::TransformItem, key, |collection, _| {
            if item_of(scene_of(collection, scene)?, item)?.locked {
                return Err(SceneError::Locked);
            }
            Ok((
                Edit::SetItemTransform {
                    scene,
                    item,
                    transform,
                },
                (),
            ))
        })
    }

    /// Put `items`, which must be at the root of `scene` and not groups,
    /// into a new group placed where the front-most of them was. They
    /// keep their order and their place on the canvas. The group is named
    /// `Group`, or the first free `Group 2`, `Group 3`… in the scene.
    pub fn group_items(
        &self,
        scene: SceneId,
        items: &[SceneItemId],
    ) -> Result<SceneItemId, SceneError> {
        self.run(EditLabel::Group, None, |collection, ids| {
            let host = scene_of(collection, scene)?;
            let selected: HashSet<SceneItemId> = items.iter().copied().collect();
            if selected.is_empty() {
                return Err(SceneError::NothingSelected);
            }
            for id in &selected {
                let location = host.locate(*id).ok_or(SceneError::UnknownItem(*id))?;
                if location.group.is_some() || item_of(host, *id)?.is_group() {
                    return Err(SceneError::GroupInGroup);
                }
            }
            let front = host
                .items
                .iter()
                .rposition(|item| selected.contains(&item.id))
                .unwrap_or_default();
            let mut placed = host.items.clone();
            let members = items::remove(&mut placed, &selected);
            let index = front + 1 - members.len();
            let name = items::unique_name("Group", |candidate| {
                host.walk()
                    .any(|item| item.name.as_deref() == Some(candidate))
            });
            let id = ids.item();
            let mut group = SceneItem::new(id, ItemContent::Group(members));
            group.name = Some(name);
            placed.insert(index, group);
            Ok((
                Edit::ReplaceItems {
                    scene,
                    items: placed,
                },
                id,
            ))
        })
    }

    /// Replace `group` by its members, in order, where it was. They keep
    /// their place on the canvas (which needs the group to be scaled
    /// evenly) and a hidden group leaves them hidden.
    pub fn ungroup(&self, scene: SceneId, group: SceneItemId) -> Result<(), SceneError> {
        self.run(EditLabel::Ungroup, None, |collection, _| {
            let host = scene_of(collection, scene)?;
            let target = item_of(host, group)?;
            let ItemContent::Group(members) = &target.content else {
                return Err(SceneError::NotAGroup);
            };
            let mut freed = Vec::with_capacity(members.len());
            for member in members {
                let transform = member
                    .transform
                    .leave_group(&target.transform)
                    .ok_or(SceneError::GroupNotUniform)?;
                freed.push(SceneItem {
                    transform,
                    visible: member.visible && target.visible,
                    ..member.clone()
                });
            }
            let mut placed = host.items.clone();
            let index = placed
                .iter()
                .position(|item| item.id == group)
                .ok_or(SceneError::UnknownItem(group))?;
            placed.splice(index..=index, freed);
            Ok((
                Edit::ReplaceItems {
                    scene,
                    items: placed,
                },
                (),
            ))
        })
    }

    // ----------------------------------------------------------------
    // Sources
    // ----------------------------------------------------------------

    /// Rename `source`. Several sources may share a name.
    pub fn rename_source(&self, source: SourceId, name: &str) -> Result<(), SceneError> {
        self.run(EditLabel::RenameSource, None, |_, _| {
            Ok((
                Edit::RenameSource {
                    source,
                    name: name.to_owned(),
                },
                (),
            ))
        })
    }

    /// Replace the settings of `source`; its kind cannot change. Repeated
    /// changes with one gesture (typing a text) merge.
    pub fn set_source_kind(
        &self,
        source: SourceId,
        kind: SourceKind,
        gesture: Option<GestureId>,
    ) -> Result<(), SceneError> {
        let key = Self::key(CoalesceTarget::Source(source), gesture);
        self.run(EditLabel::EditSource, key, |_, _| {
            Ok((Edit::SetSourceKind { source, kind }, ()))
        })
    }

    /// Keep only `region` of the display `source` captures, or the whole
    /// display with `None` (ADR-0196). Repeated changes with one gesture
    /// (a rectangle being drawn) merge.
    pub fn set_source_region(
        &self,
        source: SourceId,
        region: Option<SourceRegion>,
        gesture: Option<GestureId>,
    ) -> Result<(), SceneError> {
        let key = Self::key(CoalesceTarget::Source(source), gesture);
        self.run(EditLabel::EditSource, key, |_, _| {
            Ok((Edit::SetSourceRegion { source, region }, ()))
        })
    }

    /// Replace the settings of `source` and the region it keeps in one
    /// undo step: choosing another display drops a region that does not
    /// fit it (ADR-0196).
    pub fn set_source_kind_and_region(
        &self,
        source: SourceId,
        kind: SourceKind,
        region: Option<SourceRegion>,
    ) -> Result<(), SceneError> {
        self.run(EditLabel::EditSource, None, |_, _| {
            Ok((
                Edit::Batch(vec![
                    Edit::SetSourceKind { source, kind },
                    Edit::SetSourceRegion { source, region },
                ]),
                (),
            ))
        })
    }

    // ----------------------------------------------------------------
    // Files
    // ----------------------------------------------------------------

    /// Merge the collection of `document` into this one, as one undo
    /// entry: every identifier is new, and imported scenes whose name is
    /// taken get the first free number. Its active scene and allocator are
    /// ignored. Returns the new scenes, in order.
    pub fn import(&self, document: &SceneDocument) -> Result<Vec<SceneId>, SceneError> {
        self.run(EditLabel::Import, None, |collection, ids| {
            import::plan(collection, &document.collection, ids)
        })
    }

    /// Save the document if it changed since the last successful save.
    /// Blocks on the repository: call it off the UI thread. Flushes run
    /// one at a time; edits and [`SceneService::save_state`] go on while
    /// one is writing. On failure the changes stay in memory and in the
    /// history, [`SaveState::Failed`] reports it, and the next call tries
    /// again.
    pub fn flush(&self) -> Result<(), ApplicationError> {
        let _flushing = self.flushing.lock().unwrap_or_else(PoisonError::into_inner);
        // Only flushes change the saved revision, and they run one at a
        // time, so it cannot move until this one ends.
        let saved = self.save_status().revision;
        let (document, revision) = {
            let state = self.state();
            if state.revision == saved {
                return Ok(());
            }
            (Self::document_of(&state), state.revision)
        };
        self.save_document(&document, revision)
    }

    /// Save `document`, the state at `revision`, and record the outcome.
    /// The caller holds `flushing`.
    fn save_document(
        &self,
        document: &SceneDocument,
        revision: u64,
    ) -> Result<(), ApplicationError> {
        let result = self.repository.save(document);
        let mut save = self.save_status();
        match result {
            Ok(()) => {
                save.revision = revision;
                save.failure = None;
                Ok(())
            }
            Err(error) => {
                save.failure = Some(error.to_string());
                Err(error)
            }
        }
    }

    /// Open another collection in place of this one (ADR-0129).
    ///
    /// First saves every change not saved yet, the ones made while this
    /// runs included, through the repository; if a save fails, nothing
    /// changes and the error is returned. Then, under the state lock so
    /// that no edit slips in between, calls `retarget` (which points the
    /// repository at the other collection: it must not block) and swaps
    /// `document` in, repaired, with an empty history. The revision and
    /// [`opened`](Self::opened) grow and subscribers are woken. A document
    /// that repair changed is saved again on the next flush.
    ///
    /// Blocks on the repository: call it off the UI thread.
    pub(super) fn open_document(
        &self,
        document: &SceneDocument,
        retarget: impl FnOnce(),
    ) -> Result<(), ApplicationError> {
        let repaired = document.clone().repaired();
        let unsaved_repair = &repaired != document;
        let _flushing = self.flushing.lock().unwrap_or_else(PoisonError::into_inner);
        let mut state = loop {
            let saved = self.save_status().revision;
            let state = self.state();
            if state.revision == saved {
                break state;
            }
            // Edits go on while the save writes: loop until one save
            // catches up with them.
            let (pending, revision) = (Self::document_of(&state), state.revision);
            drop(state);
            self.save_document(&pending, revision)?;
        };
        retarget();
        state.collection = Arc::new(repaired.collection);
        state.active = repaired.active;
        state.ids = Ids {
            next: repaired.next_id,
        };
        state.history = History::new(HISTORY_CAPACITY);
        state.opened += 1;
        self.bump(&mut state);
        {
            let mut save = self.save_status();
            save.revision = if unsaved_repair {
                state.revision - 1
            } else {
                state.revision
            };
            save.failure = None;
        }
        drop(state);
        self.notifier.notify();
        Ok(())
    }

    /// Whether the latest changes are saved. Never waits for a flush in
    /// progress: during one, the changes it writes are still `Pending`.
    #[must_use]
    pub fn save_state(&self) -> SaveState {
        let save = self.save_status();
        if let Some(failure) = &save.failure {
            SaveState::Failed(failure.clone())
        } else if self.revision() == save.revision {
            SaveState::Saved
        } else {
            SaveState::Pending
        }
    }
}

/// The transform of the group `group` at the root of `items`.
fn group_transform(items: &[SceneItem], group: SceneItemId) -> Result<Transform, SceneError> {
    let item = items
        .iter()
        .find(|item| item.id == group)
        .ok_or(SceneError::UnknownItem(group))?;
    if item.is_group() {
        Ok(item.transform)
    } else {
        Err(SceneError::NotAGroup)
    }
}
