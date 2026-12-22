//! Tests of several scene collections (ADR-0129).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

use futures::executor::block_on;
use futures::FutureExt;
use openrecord_domain::ids::SceneId;
use openrecord_domain::scene::{NameProblem, SceneError};

use super::*;
use crate::in_memory::InMemorySceneLibrary;
use crate::services::scene::{EditLabel, SaveState};

/// A library that can fail its saves, or hold the next save until the
/// test lets it go.
#[derive(Default)]
struct Library {
    inner: InMemorySceneLibrary,
    fail_saves: AtomicBool,
    /// `(entered, release)`: the next save says it started, then waits.
    hold: Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>>,
}

impl Library {
    fn hold_next_save(&self) -> (mpsc::Receiver<()>, mpsc::Sender<()>) {
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        *self.hold.lock().unwrap() = Some((entered_tx, release_rx));
        (entered_rx, release_tx)
    }
}

impl SceneCollectionLibrary for Library {
    fn list(&self) -> Result<Vec<CollectionSummary>, ApplicationError> {
        self.inner.list()
    }

    fn load(&self, key: &CollectionKey) -> Result<SceneDocument, ApplicationError> {
        self.inner.load(key)
    }

    fn save(&self, key: &CollectionKey, document: &SceneDocument) -> Result<(), ApplicationError> {
        let held = self.hold.lock().unwrap().take();
        if let Some((entered, release)) = held {
            entered.send(()).unwrap();
            release.recv().unwrap();
        }
        if self.fail_saves.load(Ordering::SeqCst) {
            return Err(ApplicationError::Adapter("disk full".into()));
        }
        self.inner.save(key, document)
    }

    fn create(&self, document: &SceneDocument) -> Result<CollectionKey, ApplicationError> {
        self.inner.create(document)
    }

    fn delete(&self, key: &CollectionKey) -> Result<(), ApplicationError> {
        self.inner.delete(key)
    }

    fn current(&self) -> Result<Option<CollectionKey>, ApplicationError> {
        self.inner.current()
    }

    fn set_current(&self, key: &CollectionKey) -> Result<(), ApplicationError> {
        self.inner.set_current(key)
    }
}

/// A saved document named `name` with one scene per entry of `scenes`.
fn document(name: &str, scenes: &[&str]) -> SceneDocument {
    let service = SceneService::in_memory();
    service.rename_collection(name).unwrap();
    for scene in scenes {
        service.add_scene(Some(scene)).unwrap();
    }
    service.document()
}

fn names(collections: &SceneCollections) -> Vec<Option<String>> {
    collections
        .list()
        .unwrap()
        .into_iter()
        .map(|entry| entry.name)
        .collect()
}

fn scene_names(service: &SceneService) -> Vec<String> {
    service
        .snapshot()
        .scenes()
        .iter()
        .map(|scene| scene.name.clone())
        .collect()
}

/// A library with Alpha (scenes A1, A2) and Gamma (scene G1), opened on
/// Alpha.
struct Two {
    library: Arc<Library>,
    collections: SceneCollections,
    alpha: CollectionKey,
    gamma: CollectionKey,
}

fn two() -> Two {
    let library = Arc::new(Library::default());
    let alpha = library.create(&document("Alpha", &["A1", "A2"])).unwrap();
    let gamma = library.create(&document("Gamma", &["G1"])).unwrap();
    let opened = SceneCollections::open(library.clone()).unwrap();
    assert_eq!(opened.unreadable, Vec::<CollectionKey>::new());
    assert!(!opened.created);
    assert_eq!(opened.collections.open_key(), alpha);
    Two {
        library,
        collections: opened.collections,
        alpha,
        gamma,
    }
}

#[test]
fn an_empty_library_gets_an_untitled_collection() {
    let library = Arc::new(Library::default());
    let opened = SceneCollections::open(library.clone()).unwrap();
    assert!(opened.created);
    assert_eq!(opened.unreadable, Vec::<CollectionKey>::new());
    let collections = opened.collections;
    assert_eq!(names(&collections), [Some("Untitled".to_owned())]);
    assert_eq!(library.current().unwrap(), Some(collections.open_key()));
    assert_eq!(collections.service().snapshot().name(), "Untitled");
    assert_eq!(collections.service().save_state(), SaveState::Saved);
}

#[test]
fn opening_prefers_the_current_collection_and_skips_unreadable_ones() {
    let library = Arc::new(Library::default());
    let alpha = library.create(&document("Alpha", &["A1"])).unwrap();
    let broken = library.inner.add_unreadable().unwrap();
    let gamma = library.create(&document("Gamma", &["G1"])).unwrap();

    library.set_current(&gamma).unwrap();
    let opened = SceneCollections::open(library.clone()).unwrap();
    assert_eq!(opened.collections.open_key(), gamma);
    assert_eq!(opened.unreadable, Vec::<CollectionKey>::new());
    assert_eq!(scene_names(opened.collections.service()), ["G1"]);
    drop(opened);

    // The current one is corrupt: the first readable one opens instead,
    // is recorded as current, and the corrupt one stays listed.
    library.set_current(&broken).unwrap();
    let opened = SceneCollections::open(library.clone()).unwrap();
    assert_eq!(opened.collections.open_key(), alpha);
    assert_eq!(opened.unreadable, [broken]);
    assert!(!opened.created);
    assert_eq!(library.current().unwrap(), Some(alpha.clone()));
    assert_eq!(
        names(&opened.collections),
        [Some("Alpha".to_owned()), None, Some("Gamma".to_owned())]
    );
}

#[test]
fn with_nothing_readable_an_untitled_collection_is_created_beside_them() {
    let library = Arc::new(Library::default());
    let first = library.inner.add_unreadable().unwrap();
    let second = library.inner.add_unreadable().unwrap();
    library.set_current(&second).unwrap();
    let opened = SceneCollections::open(library.clone()).unwrap();
    assert!(opened.created);
    assert_eq!(opened.unreadable, [second, first]);
    assert_eq!(
        names(&opened.collections),
        [None, None, Some("Untitled".to_owned())]
    );
}

#[test]
fn switching_saves_the_open_collection_and_swaps_the_other_in() {
    let two = two();
    let service = Arc::clone(two.collections.service());
    let mut subscription = service.subscribe();
    let a2 = service.snapshot().scenes()[1].id;
    service.set_active(a2).unwrap();
    service.add_scene(Some("A3")).unwrap();
    assert_eq!(service.save_state(), SaveState::Pending);
    block_on(subscription.changed()).unwrap();
    let revision = service.revision();

    two.collections.switch(&two.gamma).unwrap();
    assert_eq!(two.collections.open_key(), two.gamma);
    assert_eq!(two.library.current().unwrap(), Some(two.gamma.clone()));
    // Alpha was saved with its change and its active scene.
    let saved = two.library.load(&two.alpha).unwrap();
    assert_eq!(saved.collection.scenes().len(), 3);
    assert_eq!(saved.active, Some(a2));
    // The same service now holds Gamma, with no history to undo.
    assert_eq!(service.snapshot().name(), "Gamma");
    assert_eq!(scene_names(&service), ["G1"]);
    assert_eq!(service.undo_depth(), 0);
    assert_eq!(service.redo_depth(), 0);
    assert_eq!(service.undo(), Ok(None));
    assert!(service.revision() > revision);
    assert_eq!(service.save_state(), SaveState::Saved);
    let event = block_on(subscription.changed()).unwrap();
    assert_eq!(event.revision, service.revision());

    // Edits now go to Gamma, and switching back finds Alpha as it was.
    service.add_scene(Some("G2")).unwrap();
    two.collections.switch(&two.alpha).unwrap();
    assert_eq!(
        two.library
            .load(&two.gamma)
            .unwrap()
            .collection
            .scenes()
            .len(),
        2
    );
    assert_eq!(scene_names(&service), ["A1", "A2", "A3"]);
    assert_eq!(service.active(), Some(a2));
    // The allocator came back too: no identifier is handed out twice.
    let fresh = service.add_scene(None).unwrap();
    assert!(fresh.get() >= saved.next_id);

    // Switching to the open collection does nothing.
    let revision = service.revision();
    two.collections.switch(&two.alpha).unwrap();
    assert_eq!(service.revision(), revision);
}

#[test]
fn switching_to_an_unreadable_collection_changes_nothing() {
    let two = two();
    let broken = two.library.inner.add_unreadable().unwrap();
    let service = two.collections.service();
    service.add_scene(Some("A3")).unwrap();
    let before = service.document();
    let revision = service.revision();
    let error = two.collections.switch(&broken).unwrap_err();
    assert!(matches!(error, CollectionError::Library(_)));
    let error = two
        .collections
        .switch(&CollectionKey::new("missing"))
        .unwrap_err();
    assert!(matches!(error, CollectionError::Library(_)));
    assert_eq!(two.collections.open_key(), two.alpha);
    assert_eq!(service.document(), before);
    assert_eq!(service.revision(), revision);
    assert_eq!(service.undo_label(), Some(EditLabel::AddScene));
    assert_eq!(service.save_state(), SaveState::Pending);
    assert_eq!(two.library.current().unwrap(), Some(two.alpha.clone()));
}

#[test]
fn a_failed_save_keeps_the_open_collection_and_its_history() {
    let two = two();
    let service = two.collections.service();
    service.add_scene(Some("A3")).unwrap();
    let before = service.document();
    two.library.fail_saves.store(true, Ordering::SeqCst);
    let error = two.collections.switch(&two.gamma).unwrap_err();
    assert!(matches!(error, CollectionError::Library(_)));
    assert_eq!(two.collections.open_key(), two.alpha);
    assert_eq!(service.document(), before);
    assert_eq!(service.undo_depth(), 1);
    assert!(matches!(service.save_state(), SaveState::Failed(_)));
    assert_eq!(two.library.current().unwrap(), Some(two.alpha.clone()));
    assert_eq!(
        two.library
            .load(&two.alpha)
            .unwrap()
            .collection
            .scenes()
            .len(),
        2
    );

    // Once the disk works again the same switch goes through.
    two.library.fail_saves.store(false, Ordering::SeqCst);
    two.collections.switch(&two.gamma).unwrap();
    assert_eq!(
        two.library
            .load(&two.alpha)
            .unwrap()
            .collection
            .scenes()
            .len(),
        3
    );
    assert_eq!(service.save_state(), SaveState::Saved);
}

#[test]
fn edits_made_while_the_switch_saves_reach_the_collection_they_were_made_in() {
    let two = Arc::new(two());
    let service = Arc::clone(two.collections.service());
    service.add_scene(Some("A3")).unwrap();
    let (entered, release) = two.library.hold_next_save();
    let switching = {
        let two = Arc::clone(&two);
        thread::spawn(move || two.collections.switch(&two.gamma))
    };
    entered.recv_timeout(Duration::from_secs(10)).unwrap();
    // The save of A3 is under way: an edit made now must not be lost.
    service.add_scene(Some("A4")).unwrap();
    assert_eq!(scene_names(&service), ["A1", "A2", "A3", "A4"]);
    release.send(()).unwrap();
    switching.join().unwrap().unwrap();
    let alpha = two.library.load(&two.alpha).unwrap();
    let saved: Vec<&str> = alpha
        .collection
        .scenes()
        .iter()
        .map(|scene| scene.name.as_str())
        .collect();
    assert_eq!(saved, ["A1", "A2", "A3", "A4"]);
    assert_eq!(scene_names(&service), ["G1"]);
    assert_eq!(
        two.library
            .load(&two.gamma)
            .unwrap()
            .collection
            .scenes()
            .len(),
        1
    );
}

#[test]
fn a_repaired_collection_is_saved_again_after_a_switch() {
    let two = two();
    let mut broken = document("Delta", &["D1"]);
    broken.active = Some(SceneId::from_raw(999));
    broken.next_id = 0;
    let delta = two.library.create(&broken).unwrap();
    let service = two.collections.service();
    two.collections.switch(&delta).unwrap();
    assert_eq!(service.active(), Some(service.snapshot().scenes()[0].id));
    assert_eq!(service.save_state(), SaveState::Pending);
    service.flush().unwrap();
    assert_eq!(two.library.load(&delta).unwrap(), service.document());
    assert_eq!(service.save_state(), SaveState::Saved);
}

#[test]
fn new_and_duplicated_collections_get_free_names_and_leave_the_open_one_open() {
    let two = two();
    let service = two.collections.service();
    let untitled = two.collections.create(None).unwrap();
    let untitled_2 = two.collections.create(None).unwrap();
    assert_eq!(
        two.library.load(&untitled).unwrap().collection.name(),
        "Untitled"
    );
    assert_eq!(
        two.library.load(&untitled_2).unwrap().collection.name(),
        "Untitled 2"
    );
    let empty = two.library.load(&untitled).unwrap();
    assert_eq!(empty.collection.scenes().len(), 0);
    let named = two.collections.create(Some("  Talk show ")).unwrap();
    assert_eq!(
        two.library.load(&named).unwrap().collection.name(),
        "Talk show"
    );
    assert!(matches!(
        two.collections.create(Some("Gamma")),
        Err(CollectionError::NameTaken)
    ));
    assert!(matches!(
        two.collections.create(Some("  ")),
        Err(CollectionError::Scene(SceneError::InvalidName(
            NameProblem::Empty
        )))
    ));

    // A duplicate holds the open collection as it is now, unsaved edits
    // included, under the same identifiers.
    service.add_scene(Some("A3")).unwrap();
    let copy = two.collections.duplicate(None).unwrap();
    let copied = two.library.load(&copy).unwrap();
    assert_eq!(copied.collection.name(), "Alpha 2");
    assert_eq!(copied.collection.scenes(), service.snapshot().scenes());
    assert_eq!(copied.next_id, service.document().next_id);
    let again = two.collections.duplicate(None).unwrap();
    assert_eq!(
        two.library.load(&again).unwrap().collection.name(),
        "Alpha 3"
    );
    let named_copy = two.collections.duplicate(Some("Backup")).unwrap();
    assert_eq!(
        two.library.load(&named_copy).unwrap().collection.name(),
        "Backup"
    );
    assert!(matches!(
        two.collections.duplicate(Some("Alpha 2")),
        Err(CollectionError::NameTaken)
    ));
    assert_eq!(two.collections.open_key(), two.alpha);
    assert_eq!(service.undo_depth(), 1);
}

#[test]
fn an_added_file_becomes_its_own_collection() {
    let two = two();
    let mut imported = document("Gamma", &["I1", "I2"]);
    imported.active = None;
    let key = two.collections.add(imported.clone()).unwrap();
    let stored = two.library.load(&key).unwrap();
    assert_eq!(stored.collection.name(), "Gamma 2");
    assert_eq!(stored.collection.scenes(), imported.collection.scenes());
    // Repaired: the active scene points at a scene.
    assert_eq!(stored.active, Some(stored.collection.scenes()[0].id));
    let fresh = two.collections.add(document("Epsilon", &[])).unwrap();
    assert_eq!(
        two.library.load(&fresh).unwrap().collection.name(),
        "Epsilon"
    );
    assert_eq!(two.collections.open_key(), two.alpha);
}

#[test]
fn renaming_the_open_collection_is_undoable_and_others_are_saved_at_once() {
    let two = two();
    let service = two.collections.service();
    two.collections.rename(&two.alpha, "Morning").unwrap();
    assert_eq!(service.snapshot().name(), "Morning");
    assert_eq!(service.undo_label(), Some(EditLabel::RenameCollection));
    assert_eq!(
        names(&two.collections),
        [Some("Morning".to_owned()), Some("Gamma".to_owned())]
    );
    // Not saved until the next flush.
    assert_eq!(
        two.library.load(&two.alpha).unwrap().collection.name(),
        "Alpha"
    );
    service.flush().unwrap();
    assert_eq!(
        two.library.load(&two.alpha).unwrap().collection.name(),
        "Morning"
    );

    two.collections.rename(&two.gamma, "Evening").unwrap();
    assert_eq!(
        two.library.load(&two.gamma).unwrap().collection.name(),
        "Evening"
    );
    assert_eq!(service.undo_depth(), 1);
    // Its own name is not taken; another's is.
    two.collections.rename(&two.gamma, "Evening").unwrap();
    assert!(matches!(
        two.collections.rename(&two.gamma, "Morning"),
        Err(CollectionError::NameTaken)
    ));
    assert!(matches!(
        two.collections.rename(&two.alpha, "Evening"),
        Err(CollectionError::NameTaken)
    ));
    let broken = two.library.inner.add_unreadable().unwrap();
    assert!(matches!(
        two.collections.rename(&broken, "Fixed"),
        Err(CollectionError::Library(_))
    ));
}

#[test]
fn only_a_collection_that_is_not_open_can_be_deleted() {
    let two = two();
    assert!(matches!(
        two.collections.delete(&two.alpha),
        Err(CollectionError::DeleteOpen)
    ));
    assert!(matches!(
        two.collections.delete(&CollectionKey::new("missing")),
        Err(CollectionError::Unknown)
    ));
    let broken = two.library.inner.add_unreadable().unwrap();
    two.collections.delete(&broken).unwrap();
    two.collections.delete(&two.gamma).unwrap();
    assert_eq!(names(&two.collections), [Some("Alpha".to_owned())]);
    assert!(two.collections.switch(&two.gamma).is_err());
    assert_eq!(two.collections.open_key(), two.alpha);
}

#[test]
fn nothing_is_woken_by_a_refused_switch() {
    let two = two();
    let broken = two.library.inner.add_unreadable().unwrap();
    let mut subscription = two.collections.service().subscribe();
    assert!(two.collections.switch(&broken).is_err());
    assert_eq!(subscription.changed().now_or_never(), None);
}

/// `opened` tells a reader holding scene identifiers that they may name
/// scenes of another collection: it grows with a switch only.
#[test]
fn only_a_switch_to_another_collection_counts_as_opened() {
    let two = two();
    let service = Arc::clone(two.collections.service());
    assert_eq!(service.opened(), 0);
    two.collections.switch(&two.alpha).unwrap();
    assert!(two
        .collections
        .switch(&CollectionKey::new("missing"))
        .is_err());
    service.add_scene(None).unwrap();
    assert_eq!(service.opened(), 0);
    two.collections.switch(&two.gamma).unwrap();
    assert_eq!(service.opened(), 1);
    two.collections.switch(&two.alpha).unwrap();
    assert_eq!(service.opened(), 2);
}
