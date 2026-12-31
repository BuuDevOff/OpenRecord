//! Studio mode on both canvases (TASK.md 5.7a).
//!
//! [`StudioService`] owns the [`Studio`] state: a Program per canvas (PC
//! 16:9 and Mobile 9:16) and, in studio mode, a Preview per canvas. It
//! checks every scene against the [`SceneService`]'s collection and
//! repairs references to removed scenes before each command, so a scene
//! that is gone never goes on air. A collection switch removes every
//! scene: identifiers are per collection (ADR-0129), so a Program kept
//! across it could name another scene of the new collection.
//!
//! The Program of a canvas is what its recordings, streams and virtual
//! camera receive; the Preview is a scene to compose for the user only.
//! In studio mode each Program is composed from a copy of the collection
//! taken at its last Transition ([`StudioService::program_scenes`]), so
//! edits made in the Preview stay off the Program until the next one
//! (ADR-0273).
//! This service holds no capture, compositor or encoder port: studio
//! mode is state, and the Preview needs no capture or encoder session of
//! its own.
//!
//! Every command that changes a Program returns one [`ProgramChange`] per
//! canvas, with the [`Transition`] to draw it with, and the service keeps
//! the last change of each canvas for a canvas loop that polls
//! [`StudioService::revision`] instead of being called.
//!
//! Threading: one lock around the state, held for the length of a
//! command only; [`StudioService::revision`] is lock-free. Subscribers are
//! woken through a [`StudioSubscription`] after the lock is released.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use futures::channel::mpsc;
use futures::StreamExt;
use openrecord_domain::canvas::{CanvasMode, Size};
use openrecord_domain::ids::{SceneId, SourceId};
use openrecord_domain::scene::{render_list_played, SceneCollection, SceneError};
use openrecord_domain::studio::{
    CanvasTarget, ProgramChange, Studio, StudioCanvas, StudioError, Transition,
};

use self::frozen::{Followed, FrozenPrograms};
use self::pairs::KnownPairs;

use crate::ports::recorder::SceneOnAir;
use crate::services::canvas_previews::PreviewSwitches;
use crate::services::scene::playback::PlayClock;
use crate::services::scene::SceneService;

mod by_rule;
mod frozen;
#[cfg(test)]
mod frozen_tests;
pub(crate) mod motion;
mod names;
mod pairs;
mod previews;
pub mod saved;
#[cfg(test)]
mod saved_tests;
pub mod shared_capture;
pub mod stingers;
mod track;

pub use self::pairs::CollectionPairs;
pub use self::track::{ProgramFrame, ProgramTrack};

/// The studio state changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StudioEvent {
    /// Revision of the studio state when the subscriber woke.
    pub revision: u64,
}

/// A stream of change notifications, from [`StudioService::subscribe`].
/// Several changes since the last wake wake once.
#[derive(Debug)]
pub struct StudioSubscription {
    receiver: mpsc::Receiver<()>,
    revision: Arc<AtomicU64>,
}

impl StudioSubscription {
    /// Wait for the next change, with the latest revision. `None` once
    /// the service is gone.
    pub async fn changed(&mut self) -> Option<StudioEvent> {
        self.receiver.next().await.map(|()| StudioEvent {
            revision: self.revision.load(Ordering::Acquire),
        })
    }
}

/// The last Program change of a canvas, stamped with the revision that
/// made it, so a poller tells a new change from one it has seen even
/// when both are alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LastChange {
    /// The [`StudioService::revision`] the change was made at.
    pub revision: u64,
    /// The change.
    pub change: ProgramChange,
}

/// The collection a frame of a Program is drawn from.
#[derive(Debug, Clone)]
pub(crate) struct CollectionOnAir {
    /// The scenes: the Program's own copy in studio mode, the live
    /// collection otherwise (ADR-0273).
    pub scenes: Arc<SceneCollection>,
    /// The scene service's [`SceneService::opened`] they go with.
    pub opened: u64,
    /// When the timelines of its items started (ADR-0463).
    pub clock: PlayClock,
    /// Which copy it is: 0 for the live collection, another for the one each
    /// canvas's Program keeps in studio mode.
    pub copy: u32,
}

impl CollectionOnAir {
    /// `scene` laid out on `canvas` as it is at the time of this frame.
    pub(crate) fn lay_out(
        &self,
        scene: SceneId,
        canvas: Size,
        size_of: &dyn Fn(SourceId) -> Option<Size>,
    ) -> Result<motion::LaidOut, SceneError> {
        render_list_played(&self.scenes, scene, canvas, size_of, &|item| {
            self.clock.elapsed(scene, item)
        })
    }

    /// Whether an item `canvas` draws of `scene` is on its way, so that
    /// its next frame is another.
    pub(crate) fn moves(&self, scene: SceneId, canvas: StudioCanvas) -> bool {
        self.clock.moves(&self.scenes, scene, canvas)
    }

    /// The active scene of `scenes` and its live collection, for a frame
    /// of that scene.
    pub(crate) fn live(scenes: &SceneService) -> (Option<SceneId>, Self) {
        let (active, collection, opened) = scenes.on_air();
        let now = Instant::now();
        let (since, asked) = scenes.playback((active, opened), now);
        let on_air = Self {
            scenes: collection,
            opened,
            clock: PlayClock::new(now, active.zip(since).into_iter().collect(), asked),
            copy: 0,
        };
        (active, on_air)
    }
}

#[derive(Debug)]
struct State {
    studio: Studio,
    /// The last Program change of each canvas, PC first.
    last: [Option<LastChange>; 2],
    /// The scene service's [`SceneService::opened`] the studio was last
    /// repaired against.
    opened: u64,
    /// The collections the Programs are composed from in studio mode.
    frozen: FrozenPrograms,
    /// Which canvases' previews are switched off (ADR-0166).
    previews: PreviewSwitches,
    /// The pairs of scenes that have a transition of their own (ADR-0463).
    pairs: KnownPairs,
    /// When the last two Programs of each canvas started, the newest first.
    started: [Vec<(SceneId, Instant)>; 2],
}

/// Studio mode on the PC and Mobile canvases. See the module
/// documentation.
#[derive(Debug)]
pub struct StudioService {
    scenes: Arc<SceneService>,
    state: Mutex<State>,
    revision: Arc<AtomicU64>,
    subscribers: Mutex<Vec<mpsc::Sender<()>>>,
}

/// Whether the repair against `collection` keeps `scene`: it is in the
/// collection and, after a collection switch, it is the new active
/// scene `fallback` (identifiers are per collection, ADR-0129).
fn kept(
    collection: &SceneCollection,
    switched: bool,
    fallback: Option<SceneId>,
) -> impl Fn(SceneId) -> bool + '_ {
    move |scene| collection.scene(scene).is_some() && (!switched || Some(scene) == fallback)
}

const fn index(canvas: StudioCanvas) -> usize {
    match canvas {
        StudioCanvas::Pc => 0,
        StudioCanvas::Mobile => 1,
    }
}

impl StudioService {
    /// Studio mode off, both canvases showing the scene service's active
    /// scene, and the default transition.
    pub fn new(scenes: Arc<SceneService>) -> Self {
        let (key, opened) = scenes.open_key();
        let studio = Studio::new(scenes.active());
        Self {
            scenes,
            state: Mutex::new(State {
                studio,
                last: [None; 2],
                opened,
                frozen: FrozenPrograms::default(),
                previews: PreviewSwitches::new(),
                pairs: KnownPairs::new(key),
                started: [const { Vec::new() }; 2],
            }),
            revision: Arc::new(AtomicU64::new(0)),
            subscribers: Mutex::new(Vec::new()),
        }
    }

    /// The scene service whose scenes this studio puts on air.
    pub fn scenes(&self) -> &Arc<SceneService> {
        &self.scenes
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A copy of the whole studio state.
    pub fn snapshot(&self) -> Studio {
        self.state().studio
    }

    /// Whether studio mode is on.
    pub fn is_enabled(&self) -> bool {
        self.state().studio.is_enabled()
    }

    /// The scene on air on `canvas`.
    pub fn program(&self, canvas: StudioCanvas) -> Option<SceneId> {
        self.state().studio.program(canvas)
    }

    /// The Preview of `canvas`; `None` outside studio mode.
    pub fn preview(&self, canvas: StudioCanvas) -> Option<SceneId> {
        self.state().studio.preview(canvas)
    }

    /// The transition the next Program change uses.
    pub fn transition_value(&self) -> Transition {
        self.state().studio.transition_value()
    }

    /// The last Program change of `canvas`, and so the transition to
    /// show it with, stamped with its revision; `None` before the first
    /// change, and after a collection switch until the next one: the scenes
    /// it names were the former collection's. Other changes (a Preview pick,
    /// the transition value) raise [`revision`](Self::revision) but not this
    /// stamp.
    pub fn last_change(&self, canvas: StudioCanvas) -> Option<LastChange> {
        self.state().last[index(canvas)]
    }

    /// The collection the Program of `canvas` is composed from in studio
    /// mode: a copy taken when that Program was last taken from the
    /// Preview, so edits made since stay off it. `None` outside studio
    /// mode, where the Program is composed from the scene service's live
    /// collection. Taking or dropping a copy raises
    /// [`revision`](Self::revision). A layer over all scenes is on or off
    /// in it as it is now (ADR-0464), which raises the scene service's.
    pub fn program_scenes(&self, canvas: StudioCanvas) -> Option<Arc<SceneCollection>> {
        let (_, live, opened) = self.scenes.on_air();
        let mut state = self.state();
        if state.opened == opened {
            state.frozen.switched_as(canvas, &live)
        } else {
            // Of a collection that is closed: its scenes are others.
            state.frozen.get(canvas)
        }
    }

    /// The scene service's [`SceneService::opened`] the studio's scenes are
    /// of. Another one than before means that every scene identifier read
    /// before may now name another scene.
    fn opened(&self) -> u64 {
        self.state().opened
    }

    /// The scene on air on `canvas` now, the collection it is one of and
    /// the scene service's `opened()` of it, read as one, so that the scene
    /// is never looked up in another collection: the canvas's Program in
    /// studio mode, the active scene otherwise.
    #[must_use]
    pub fn now_on_air(&self, canvas: StudioCanvas) -> (Option<SceneId>, Arc<SceneCollection>, u64) {
        let program = || self.is_enabled().then(|| self.program(canvas));
        match self.on_air(canvas, program) {
            (Some(scene), on_air) => (scene, on_air.scenes, on_air.opened),
            (None, _) => self.scenes.on_air(),
        }
    }

    /// What a loop drawing `canvas`'s Program reads for one frame: what
    /// `read` says of the studio, with the collection to draw it from.
    ///
    /// Identifiers are per collection (ADR-0129) and a collection switch
    /// happens on another thread than the one that repairs the studio, so
    /// the studio is brought to the open collection first, and both are
    /// read again when a switch came in between: a scene of the former
    /// collection is never drawn as the one of the new collection that has
    /// its number. So it is when the scene on air was just removed, which
    /// would leave the outputs without a scene until the repair.
    pub(crate) fn on_air<T>(
        &self,
        canvas: StudioCanvas,
        mut read: impl FnMut() -> T,
    ) -> (T, CollectionOnAir) {
        let mut repaired = false;
        loop {
            let opened = self.scenes.opened();
            if self.opened() != opened {
                self.reconcile();
            }
            let value = read();
            let own = self.program_scenes(canvas);
            let copy = match canvas {
                _ if own.is_none() => 0,
                StudioCanvas::Pc => 1,
                StudioCanvas::Mobile => 2,
            };
            let scenes = own.unwrap_or_else(|| self.scenes.snapshot());
            let removed = |scene| scenes.scene(scene).is_none();
            if !repaired && self.program(canvas).is_some_and(removed) {
                self.reconcile();
                repaired = true;
                continue;
            }
            if self.opened() == opened && self.scenes.opened() == opened {
                let now = Instant::now();
                let (_, asked) = self.scenes.playback((self.scenes.active(), opened), now);
                let started = self.state().started[index(canvas)].clone();
                let clock = PlayClock::new(now, started, asked);
                let on_air = CollectionOnAir {
                    scenes,
                    opened,
                    clock,
                    copy,
                };
                return (value, on_air);
            }
        }
    }

    /// A counter that grows with every change. Lock-free, so a canvas
    /// loop can poll it.
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    /// Wake on every change.
    pub fn subscribe(&self) -> StudioSubscription {
        // A buffer of zero gives the one sender one guaranteed slot.
        let (sender, receiver) = mpsc::channel(0);
        self.subscribers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(sender);
        StudioSubscription {
            receiver,
            revision: Arc::clone(&self.revision),
        }
    }

    fn notify(&self) {
        self.subscribers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain_mut(|sender| match sender.try_send(()) {
                Ok(()) => true,
                Err(error) => !error.is_disconnected(),
            });
    }

    /// Run `command` on the studio after bringing it back to the current
    /// collection, under one lock. `command` returns a value and the
    /// Program changes it made. A refused command leaves the state as it
    /// was, repair included; so does a `scene` not in the collection the
    /// repair read. Returns the value and the Program changes of the
    /// repair and the command, in that order.
    ///
    /// After a collection switch the repair keeps no scene of the former
    /// collection, even one whose identifier the new collection reuses:
    /// every Program and Preview goes to the new active scene, with a cut,
    /// and the changes made before are forgotten. That raises the revision
    /// even when the scenes keep their numbers, so that a transition of the
    /// former collection ends.
    ///
    /// `taken` names the canvases whose Program the command takes from
    /// the Preview (a Transition or a Swap): their copies of the
    /// collection are taken again even when no scene changed.
    fn apply<T>(
        &self,
        scene: Option<SceneId>,
        taken: Option<CanvasTarget>,
        command: impl FnOnce(&mut Studio) -> Result<(T, Vec<ProgramChange>), StudioError>,
    ) -> Result<(T, Vec<ProgramChange>), StudioError> {
        // Before the snapshot: see `SceneService::opened`.
        let (key, opened) = self.scenes.open_key();
        let collection = self.scenes.snapshot();
        let fallback = self.scenes.active();
        if let Some(scene) = scene.filter(|scene| collection.scene(*scene).is_none()) {
            return Err(StudioError::UnknownScene(scene));
        }
        let mut state = self.state();
        let before = state.studio;
        let mut studio = before;
        let mut changes = studio.reconcile(
            kept(&collection, state.opened != opened, fallback),
            fallback,
        );
        let (value, mut made) = command(&mut studio)?;
        let switched = state.opened != opened;
        if switched {
            state.pairs.switch(key);
        }
        for change in &mut made {
            state.pairs.open().choose(change);
        }
        changes.append(&mut made);
        state.opened = opened;
        let refrozen = state.frozen.follow(
            &Followed {
                before: &before,
                after: &studio,
                switched,
                changes: &changes,
                taken,
            },
            &collection,
        );
        if studio == before && !refrozen && !switched {
            return Ok((value, changes));
        }
        if switched {
            state.last = [None; 2];
            state.started = [const { Vec::new() }; 2];
        }
        state.studio = studio;
        let revision = self.revision.fetch_add(1, Ordering::AcqRel) + 1;
        for change in &changes {
            if let Some(to) = change.to {
                let started = &mut state.started[index(change.canvas)];
                started.insert(0, (to, Instant::now()));
                started.truncate(2);
            }
            state.last[index(change.canvas)] = Some(LastChange {
                revision,
                change: *change,
            });
        }
        drop(state);
        self.notify();
        Ok((value, changes))
    }

    /// [`apply`](Self::apply) for a command that returns only its
    /// Program changes.
    fn apply_changes(
        &self,
        scene: Option<SceneId>,
        taken: Option<CanvasTarget>,
        command: impl FnOnce(&mut Studio) -> Result<Vec<ProgramChange>, StudioError>,
    ) -> Result<Vec<ProgramChange>, StudioError> {
        self.apply(scene, taken, |studio| {
            command(studio).map(|changes| ((), changes))
        })
        .map(|((), changes)| changes)
    }

    /// [`apply`](Self::apply) for a command that changes no Program.
    fn apply_flag(
        &self,
        scene: Option<SceneId>,
        command: impl FnOnce(&mut Studio) -> Result<bool, StudioError>,
    ) -> Result<bool, StudioError> {
        self.apply(scene, None, |studio| {
            command(studio).map(|flag| (flag, Vec::new()))
        })
        .map(|(flag, _)| flag)
    }

    /// Bring the Programs and Previews back to the collection: a removed
    /// scene gives way to the scene service's active scene, with a cut,
    /// and so does every scene after a collection switch. Call it when
    /// the scene service reports a change; every command also does it
    /// first.
    pub fn reconcile(&self) -> Vec<ProgramChange> {
        self.apply_changes(None, None, |_| Ok(Vec::new()))
            .unwrap_or_default()
    }

    /// The transition the next Program change of `canvas` uses.
    pub fn transition_for(&self, canvas: StudioCanvas) -> Transition {
        self.state().studio.transition_for(canvas)
    }

    /// Something the studio keeps changed: raise the revision and wake.
    fn changed(&self) {
        self.revision.fetch_add(1, Ordering::AcqRel);
        self.notify();
    }

    /// Set the transition the next Program changes of both canvases use.
    /// Returns whether it changed.
    pub fn set_transition(&self, transition: Transition) -> bool {
        self.set_canvas_transition(CanvasTarget::Both, transition)
    }

    /// Set the transition the next Program changes of the `target`
    /// canvases use, such as a stinger made for one canvas's shape; the
    /// other canvas keeps its own. Returns whether it changed.
    pub fn set_canvas_transition(&self, target: CanvasTarget, transition: Transition) -> bool {
        let mut state = self.state();
        if !state.studio.set_canvas_transition(target, transition) {
            return false;
        }
        self.revision.fetch_add(1, Ordering::AcqRel);
        drop(state);
        self.notify();
        true
    }

    /// Turn studio mode on; each Preview starts as its Program. Returns
    /// whether it was off.
    pub fn enter(&self) -> bool {
        self.apply_flag(None, |studio| Ok(studio.enter()))
            .unwrap_or(false)
    }

    /// Turn studio mode off; every Program stays on air. Returns whether
    /// it was on.
    pub fn leave(&self) -> bool {
        self.apply_flag(None, |studio| Ok(studio.leave()))
            .unwrap_or(false)
    }

    /// Put `scene` in the Preview of the `target` canvases. Refused
    /// outside studio mode and for a scene not in the collection.
    pub fn set_preview(&self, target: CanvasTarget, scene: SceneId) -> Result<bool, StudioError> {
        self.apply_flag(Some(scene), |studio| studio.set_preview(target, scene))
    }

    /// Put `scene` on air on the `target` canvases with the current
    /// transition. Refused in studio mode and for a scene not in the
    /// collection.
    pub fn set_program(
        &self,
        target: CanvasTarget,
        scene: SceneId,
    ) -> Result<Vec<ProgramChange>, StudioError> {
        self.apply_changes(Some(scene), None, |studio| {
            studio.set_program(target, scene)
        })
    }

    /// The user picked `scene`: the Preview in studio mode, on air
    /// otherwise.
    pub fn pick_scene(
        &self,
        target: CanvasTarget,
        scene: SceneId,
    ) -> Result<Vec<ProgramChange>, StudioError> {
        self.apply_changes(Some(scene), None, |studio| {
            Ok(studio.pick_scene(target, scene))
        })
    }

    /// Send the Previews of the `target` canvases on air, with the edits
    /// made in them since their Programs were last taken. Refused outside
    /// studio mode.
    pub fn transition(&self, target: CanvasTarget) -> Result<Vec<ProgramChange>, StudioError> {
        self.apply_changes(None, Some(target), |studio| studio.transition(target))
    }

    /// Send the Previews of the `target` canvases on air and put the
    /// former Programs in the Previews. Refused outside studio mode.
    pub fn swap(&self, target: CanvasTarget) -> Result<Vec<ProgramChange>, StudioError> {
        self.apply_changes(None, Some(target), |studio| studio.swap(target))
    }
}

// The UI thread runs commands while a canvas thread polls the revision.
const _: () = {
    const fn shared_across_threads<T: Send + Sync>() {}
    const fn sent_across_threads<T: Send>() {}
    shared_across_threads::<StudioService>();
    sent_across_threads::<StudioSubscription>();
};

/// The scene a recording's `{scene}` names (TASK.md 8.1f): the PC
/// canvas's Program, which Record and Go Live compose (ADR-0194), in
/// studio mode or not. It is read as the next repair would leave it, so a
/// removed scene, or any scene after a collection switch, gives way to
/// the active scene; the studio itself is not changed.
impl SceneOnAir for StudioService {
    fn scene_on_air(&self) -> Option<String> {
        self.scene_on_air_on(CanvasMode::Pc)
    }

    fn scene_on_air_on(&self, mode: CanvasMode) -> Option<String> {
        let (_, name) = self.resolved(StudioCanvas::of_mode(mode))?;
        Some(name)
    }
}

impl StudioService {
    /// The scene on air on `canvas` and its name, as the studio will have
    /// it once it follows the scenes as they are now: right after the
    /// first scene is added or the one on air is removed too.
    fn resolved(&self, canvas: StudioCanvas) -> Option<(SceneId, String)> {
        let opened = self.scenes.opened();
        let collection = self.scenes.snapshot();
        let fallback = self.scenes.active();
        let (mut studio, switched) = {
            let state = self.state();
            (state.studio, state.opened != opened)
        };
        studio.reconcile(kept(&collection, switched, fallback), fallback);
        let program = studio.program(canvas)?;
        let scene = collection.scene(program)?;
        Some((program, scene.name.clone()))
    }

    /// The scene on air on `canvas`, for a program that starts now.
    #[must_use]
    pub fn scene_now(&self, canvas: StudioCanvas) -> Option<SceneId> {
        self.resolved(canvas).map(|(scene, _)| scene)
    }
}

#[cfg(test)]
mod tests;
