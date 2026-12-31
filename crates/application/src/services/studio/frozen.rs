//! The scenes each canvas's Program is composed from in studio mode
//! (TASK.md 5.7a, ADR-0273).
//!
//! The Preview is the active scene, which the stage draws and the user
//! edits. In studio mode the Program can show that same scene (a
//! Transition leaves the Preview on the scene it sent, as in OBS) or a
//! scene that nests it, so an edit of the live collection would reach the
//! Program at once. To keep every edit made in the Preview off the
//! Program until the next Transition, each canvas's Program is composed
//! from a copy of the collection taken when that canvas's Program was
//! last taken:
//!
//! - entering studio mode takes both canvases' copies;
//! - a Transition or a Swap takes the copy of each canvas it acts on,
//!   even when the Preview already shows the Program's scene: that is
//!   how edits made in the Preview go on air;
//! - any other Program change (a removed scene giving way to the active
//!   one) takes the copy of its canvas, and a collection switch takes
//!   both;
//! - leaving studio mode drops the copies: the Program is composed from
//!   the live collection again, so edits made in the Preview go on air
//!   then.
//!
//! The layers over all scenes (ADR-0464) are part of a copy, but for one
//! thing: switching one on or off is a command given on air, as a
//! Transition is, so it reaches the Program at once.
//!
//! Every copy is a shared snapshot of the scene service's collection, so
//! taking one costs a reference count. The outgoing scene of a fade or a
//! wipe is laid out from the canvas's copy as it is after the change.

use std::sync::Arc;

use openrecord_domain::scene::SceneCollection;
use openrecord_domain::studio::{CanvasTarget, ProgramChange, Studio, StudioCanvas};

use super::index;

/// The copies of the collection the Programs are composed from, one per
/// canvas, PC first; both `None` outside studio mode.
#[derive(Debug, Clone, Default)]
pub(super) struct FrozenPrograms {
    copies: [Option<Arc<SceneCollection>>; 2],
}

/// What a studio command did, for [`FrozenPrograms::follow`].
pub(super) struct Followed<'a> {
    /// The studio before the command.
    pub before: &'a Studio,
    /// The studio after it.
    pub after: &'a Studio,
    /// Whether the scene service opened another collection since the
    /// last command.
    pub switched: bool,
    /// The Program changes of the repair and the command.
    pub changes: &'a [ProgramChange],
    /// The canvases whose Program the command took from its Preview (a
    /// Transition or a Swap), whether or not their scene changed.
    pub taken: Option<CanvasTarget>,
}

impl FrozenPrograms {
    /// The copy `canvas`'s Program is composed from; `None` outside
    /// studio mode, where the live collection is.
    pub(super) fn get(&self, canvas: StudioCanvas) -> Option<Arc<SceneCollection>> {
        self.copies[index(canvas)].clone()
    }

    /// [`get`](Self::get), its layers on or off as those of `live`, the
    /// collection the copies were taken of as it is now.
    pub(super) fn switched_as(
        &mut self,
        canvas: StudioCanvas,
        live: &SceneCollection,
    ) -> Option<Arc<SceneCollection>> {
        let copy = self.copies[index(canvas)].as_mut()?;
        if let Some(switched) = copy.switched_as(live) {
            *copy = Arc::new(switched);
        }
        Some(Arc::clone(copy))
    }

    /// Make `change` in the copies too. Returns whether one changed.
    pub(super) fn change(&mut self, mut change: impl FnMut(&mut SceneCollection) -> bool) -> bool {
        let mut changed = false;
        for copy in self.copies.iter_mut().flatten() {
            let mut work = SceneCollection::clone(copy);
            if change(&mut work) {
                *copy = Arc::new(work);
                changed = true;
            }
        }
        changed
    }

    /// Follow a command that left the studio as `followed` says, with
    /// `live` the collection it was checked against. Returns whether a
    /// copy was taken or dropped.
    pub(super) fn follow(&mut self, followed: &Followed<'_>, live: &Arc<SceneCollection>) -> bool {
        if !followed.after.is_enabled() {
            let had = self.copies.iter().any(Option::is_some);
            self.copies = [None, None];
            return had;
        }
        let mut take = [false; 2];
        if !followed.before.is_enabled() || followed.switched {
            take = [true; 2];
        }
        for change in followed.changes {
            take[index(change.canvas)] = true;
        }
        if let Some(target) = followed.taken {
            for canvas in target.canvases() {
                take[index(canvas)] = true;
            }
        }
        for canvas in StudioCanvas::ALL {
            if take[index(canvas)] {
                self.copies[index(canvas)] = Some(Arc::clone(live));
            }
        }
        take.contains(&true)
    }
}
