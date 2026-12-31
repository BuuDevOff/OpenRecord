//! Studio mode saved across runs (TASK.md 5.7a, ADR-0273).
//!
//! [`SavedStudio`] is what is kept: whether studio mode is on, each
//! canvas's Program, Preview and transition, its stinger and its preview
//! switch (ADR-0291), and the key of the scene collection those scenes
//! belong to. Scene identifiers are per
//! collection (ADR-0129), so the scenes are put back only when the same
//! collection is open again; the switch and the transitions are put back
//! whatever collection is open.
//!
//! [`StudioStateStore`] is the port that keeps it; [`StudioSaver`] writes
//! the studio through it after every change, on a thread the caller
//! gives it, and once more at exit.

use std::sync::{Arc, Mutex, PoisonError, Weak};

use openrecord_domain::ids::SceneId;
use openrecord_domain::studio::{CanvasStingers, CanvasTarget, StudioCanvas, Transition};
use tracing::warn;

use super::stingers::{ChosenStingers, StudioStingers};
use super::{index, CollectionPairs, StudioService};
use crate::errors::ApplicationError;
use crate::ports::scenes::CollectionKey;

/// One canvas as it is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavedCanvas {
    /// The scene on air.
    pub program: Option<SceneId>,
    /// The scene in the Preview; `None` outside studio mode.
    pub preview: Option<SceneId>,
    /// The transition the next Program change uses.
    pub transition: Transition,
}

/// Studio mode as it is kept between runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedStudio {
    /// The collection the scenes belong to; `None` when the scenes were
    /// not kept on disk, and then never put back.
    pub collection: Option<CollectionKey>,
    /// Whether studio mode is on.
    pub enabled: bool,
    /// Each canvas, PC first.
    pub canvases: [SavedCanvas; 2],
    /// The stinger chosen for each canvas, whatever its transition is.
    pub stingers: CanvasStingers,
    /// Whether each canvas's previews are drawn, PC first.
    pub previews: [bool; 2],
    /// The pairs of scenes that have a transition of their own, by
    /// collection (ADR-0463).
    pub pairs: Vec<CollectionPairs>,
}

impl SavedStudio {
    /// The kept state of `canvas`.
    #[must_use]
    pub const fn canvas(&self, canvas: StudioCanvas) -> SavedCanvas {
        self.canvases[index(canvas)]
    }
}

/// Keeps studio mode between runs.
pub trait StudioStateStore: Send + Sync {
    /// The state last saved; `None` when nothing was saved, or what was
    /// saved cannot be read.
    ///
    /// # Errors
    ///
    /// The store cannot be read.
    fn load(&self) -> Result<Option<SavedStudio>, ApplicationError>;

    /// Keep `studio`. Blocks on the disk.
    ///
    /// # Errors
    ///
    /// It could not be written; what was kept before stays.
    fn save(&self, studio: &SavedStudio) -> Result<(), ApplicationError>;
}

/// What [`StudioService::restore`] put back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Restored {
    /// Studio mode was turned on.
    pub enabled: bool,
    /// How many Programs and Previews were put back; none when another
    /// collection is open.
    pub scenes: usize,
    /// How many scenes kept were no longer in the collection.
    pub missing: usize,
}

impl StudioService {
    /// The studio as it is now, to keep, its scenes belonging to the
    /// collection `collection`. The stingers are not the studio's:
    /// [`StudioSaver::with_stingers`] adds them.
    #[must_use]
    pub fn saved(&self, collection: Option<CollectionKey>) -> SavedStudio {
        let studio = self.snapshot();
        let canvas = |canvas| SavedCanvas {
            program: studio.program(canvas),
            preview: studio.preview(canvas),
            transition: studio.transition_for(canvas),
        };
        SavedStudio {
            collection,
            enabled: studio.is_enabled(),
            canvases: [canvas(StudioCanvas::Pc), canvas(StudioCanvas::Mobile)],
            stingers: CanvasStingers::default(),
            previews: StudioCanvas::ALL.map(|canvas| self.is_preview_on(canvas)),
            pairs: self.kept_pairs(),
        }
    }

    /// Put back `saved` with the collection `open` open: each canvas's
    /// transition and preview switch, the pairs of scenes, studio mode, and when `saved` names the open
    /// collection, each canvas's Program and Preview. A scene no longer
    /// in the collection is skipped: that canvas keeps the active scene.
    /// Call it at startup, before any canvas follows the studio: the
    /// Programs put back are not drawn as transitions.
    pub fn restore(&self, saved: &SavedStudio, open: Option<&CollectionKey>) -> Restored {
        let mut restored = Restored::default();
        for canvas in StudioCanvas::ALL {
            self.set_canvas_transition(CanvasTarget::One(canvas), saved.canvas(canvas).transition);
            self.set_preview_on(canvas, saved.previews[index(canvas)]);
        }
        self.put_back_pairs(&saved.pairs);
        if !saved.enabled {
            return restored;
        }
        let same = saved.collection.is_some() && saved.collection.as_ref() == open;
        let mut count = |result: Result<bool, ()>| match result {
            Ok(true) => restored.scenes += 1,
            Ok(false) => {}
            Err(()) => restored.missing += 1,
        };
        // Programs change only outside studio mode, Previews only in it.
        for canvas in StudioCanvas::ALL {
            if let Some(program) = saved.canvas(canvas).program.filter(|_| same) {
                count(
                    self.set_program(CanvasTarget::One(canvas), program)
                        .map(|changes| !changes.is_empty())
                        .map_err(drop),
                );
            }
        }
        restored.enabled = self.enter();
        for canvas in StudioCanvas::ALL {
            if let Some(preview) = saved.canvas(canvas).preview.filter(|_| same) {
                count(
                    self.set_preview(CanvasTarget::One(canvas), preview)
                        .map_err(drop),
                );
            }
        }
        restored
    }
}

/// Names the collection open now, for [`StudioSaver`].
pub type OpenCollection = Arc<dyn Fn() -> Option<CollectionKey> + Send + Sync>;

/// Writes a studio through a [`StudioStateStore`] whenever it changes.
/// It does not keep the studio alive: once the studio is gone it writes
/// nothing more and [`run`](Self::run) returns.
pub struct StudioSaver {
    studio: Weak<StudioService>,
    /// The studio's stingers, kept with it.
    stingers: Option<ChosenStingers>,
    store: Arc<dyn StudioStateStore>,
    open: OpenCollection,
    /// The state written last, so an unchanged state is not written
    /// again.
    written: Mutex<Option<SavedStudio>>,
}

impl std::fmt::Debug for StudioSaver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StudioSaver").finish_non_exhaustive()
    }
}

impl StudioSaver {
    /// A saver of `studio` into `store`, its scenes said to belong to
    /// the collection `open` names at each write. `loaded` is what the
    /// store holds now, so putting it back writes nothing.
    #[must_use]
    pub fn new(
        studio: &Arc<StudioService>,
        store: Arc<dyn StudioStateStore>,
        open: OpenCollection,
        loaded: Option<SavedStudio>,
    ) -> Self {
        Self {
            studio: Arc::downgrade(studio),
            stingers: None,
            store,
            open,
            written: Mutex::new(loaded),
        }
    }

    /// The same saver, keeping the stingers chosen in `stingers` too: the
    /// last ones chosen once the service is gone, since at exit the
    /// windows, which hold it, close before the studio is written last.
    #[must_use]
    pub fn with_stingers(mut self, stingers: &Arc<StudioStingers>) -> Self {
        self.stingers = Some(stingers.chosen_handle());
        self
    }

    /// Write the studio as it is now, unless it is what was written
    /// last. Blocks on the disk. Returns whether it wrote.
    pub fn save_now(&self) -> bool {
        let Some(studio) = self.studio.upgrade() else {
            return false;
        };
        // Repaired first, so no removed scene, and no scene of the
        // collection open before a switch, is written under the open
        // collection's key.
        studio.reconcile();
        // Read under the lock of what was written last: of two saves at
        // once, as at exit, the older state is never written over the
        // newer.
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        let mut saved = studio.saved((self.open)());
        if let Some(stingers) = &self.stingers {
            saved.stingers = stingers.now();
        }
        drop(studio);
        if written.as_ref() == Some(&saved) {
            return false;
        }
        match self.store.save(&saved) {
            Ok(()) => {
                *written = Some(saved);
                true
            }
            Err(error) => {
                warn!(%error, "studio mode could not be saved");
                false
            }
        }
    }

    /// Write the studio after each change until it is gone. Blocks:
    /// run it on a thread of its own.
    pub fn run(&self) {
        let Some(mut changes) = self.studio.upgrade().map(|studio| studio.subscribe()) else {
            return;
        };
        // A change made before the subscription is written now.
        self.save_now();
        while futures::executor::block_on(changes.changed()).is_some() {
            self.save_now();
        }
    }
}
