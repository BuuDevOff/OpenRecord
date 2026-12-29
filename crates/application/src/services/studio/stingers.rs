//! The stinger of each canvas, read from its folder (TASK.md 5.7a, 5.7b;
//! ADR-0141, ADR-0194).
//!
//! A [`StingerSettings`] says where a canvas's stinger frames are and how
//! they play; [`StudioStingers`] reads them through a [`StingerLoader`]
//! (in the adapters, the compositor's stinger over the frames a
//! [`StingerFrames`] decodes from the folder),
//! the frames decoded once, when the stinger is chosen, so nothing reads
//! the disk while a transition is on air. Once read, the stinger becomes
//! the transition of its canvases in the [`StudioService`], with the
//! length of the frames found, and is handed to every drawer connected,
//! such as the Program view, which plays it over the Program change.
//!
//! Reading the frames blocks on the disk: [`StudioStingers::set`],
//! [`StudioStingers::choose`] and [`StudioStingers::read_kept`] are called
//! off the UI thread. A folder that cannot be played changes nothing.
//! When two reads for a canvas overlap, the one asked last wins; one that
//! fails leaves the canvas to the other. Errors and logs never name the
//! folder or a file: they are the user's content.
//!
//! The stingers chosen are kept between runs with the studio (ADR-0291):
//! [`StudioStingers::keep`] takes them back at startup without reading
//! anything, and [`StudioStingers::read_kept`] reads later, on a thread of
//! its own, the frames of those that are their canvas's transition. The
//! others take no memory until they are chosen again (ADR-0431). Until then, or when a folder is gone, a
//! stinger transition is drawn as a cut and
//! [`StudioStingers::problem`] says why.

pub mod in_memory;
#[cfg(test)]
mod tests;

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use openrecord_domain::studio::{
    CanvasStingers, CanvasTarget, StingerSettings, StudioCanvas, StudioError, Transition,
    TransitionKind,
};
use openrecord_media_core::{FrameRate, VideoFrame};
use thiserror::Error;
use tracing::warn;

use super::StudioService;
use crate::ports::compositor::StingerOverlay;

/// A stinger read from its folder.
#[derive(Clone)]
pub struct LoadedStinger {
    /// Its frames and when each shows over a Program change.
    pub overlay: Arc<dyn StingerOverlay>,
    /// How many frames it has.
    pub frames: usize,
}

impl std::fmt::Debug for LoadedStinger {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoadedStinger")
            .field("frames", &self.frames)
            .finish_non_exhaustive()
    }
}

/// Decodes the frames of a stinger from its folder, in play order: the
/// image sequence loader, in the adapters.
pub trait StingerFrames: Send + Sync {
    /// The frames of the stinger in `folder`: CPU frames of one size,
    /// with straight alpha.
    ///
    /// # Errors
    ///
    /// A sentence for the user that names no file.
    fn read(&self, folder: &Path) -> Result<Vec<VideoFrame>, String>;
}

/// Reads a stinger from its folder: the frames of a [`StingerFrames`]
/// played by the compositor's stinger, in the adapters.
pub trait StingerLoader: Send + Sync {
    /// The stinger whose frames are the images of `folder`, played at
    /// `frame_rate` and cutting to the incoming scene `cut_point` after
    /// its start.
    ///
    /// # Errors
    ///
    /// A sentence for the user that names no file: the folder cannot be
    /// read or holds no frame it can play.
    fn load(
        &self,
        folder: &Path,
        frame_rate: FrameRate,
        cut_point: Duration,
    ) -> Result<LoadedStinger, String>;

    /// As [`load`](Self::load), cutting `cut_point` of the number of
    /// frames read after its start, for a cut point that depends on the
    /// stinger's length. Reads the folder twice unless overridden.
    ///
    /// # Errors
    ///
    /// As [`load`](Self::load).
    fn load_cutting(
        &self,
        folder: &Path,
        frame_rate: FrameRate,
        cut_point: &dyn Fn(usize) -> Duration,
    ) -> Result<LoadedStinger, String> {
        let counted = self.load(folder, frame_rate, Duration::ZERO)?;
        self.load(folder, frame_rate, cut_point(counted.frames))
    }
}

/// Hands a canvas's stinger, or none, to a drawer.
pub type StingerSink = Arc<dyn Fn(StudioCanvas, Option<Arc<dyn StingerOverlay>>) + Send + Sync>;

/// Why a stinger was not set.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum StingerError {
    /// Its frames could not be read; the sentence names no file.
    #[error("{0}")]
    Unreadable(String),
    /// Its frames do not make a transition: too long, or the cut point
    /// after the last frame.
    #[error(transparent)]
    Transition(#[from] StudioError),
}

/// The stingers chosen for each canvas, shared with what keeps them between
/// runs: the studio outlives its stingers at exit, when it is written last.
#[derive(Clone, Default)]
pub(super) struct ChosenStingers(Arc<Mutex<CanvasStingers>>);

impl ChosenStingers {
    fn lock(&self) -> MutexGuard<'_, CanvasStingers> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The stingers as they are now, or were last.
    pub(super) fn now(&self) -> CanvasStingers {
        self.lock().clone()
    }
}

/// A stinger ready to play: its frames, and the transition playing them.
#[derive(Clone)]
struct Ready {
    overlay: Arc<dyn StingerOverlay>,
    transition: Transition,
}

/// The stinger of one canvas, beside its settings.
#[derive(Clone, Default)]
struct Slot {
    ready: Option<Ready>,
    /// Why the stinger kept from the last run is not ready.
    problem: Option<String>,
    /// The last read asked for this canvas.
    asked: u64,
    /// The read this slot comes from: an older one that ends later changes
    /// nothing.
    taken: u64,
}

impl Slot {
    /// Take the stinger the read `asked` made, unless a later read was
    /// taken already. Returns whether it was taken.
    fn take(&mut self, asked: u64, ready: &Ready) -> bool {
        if asked <= self.taken {
            return false;
        }
        *self = Self {
            ready: Some(ready.clone()),
            problem: None,
            asked: self.asked,
            taken: asked,
        };
        true
    }
}

struct State {
    settings: ChosenStingers,
    /// Each canvas, PC first.
    slots: [Slot; 2],
    sinks: Vec<StingerSink>,
}

impl State {
    /// A new read of the `target` canvases' stingers begins: its number.
    fn ask(&mut self, target: CanvasTarget) -> [u64; 2] {
        for canvas in target.canvases() {
            self.slots[index(canvas)].asked += 1;
        }
        [self.slots[0].asked, self.slots[1].asked]
    }

    /// Hand `canvas`'s stinger to every sink.
    fn hand_out(&self, canvas: StudioCanvas) {
        let ready = &self.slots[index(canvas)].ready;
        for sink in &self.sinks {
            sink(
                canvas,
                ready.as_ref().map(|ready| Arc::clone(&ready.overlay)),
            );
        }
    }
}

const fn index(canvas: StudioCanvas) -> usize {
    match canvas {
        StudioCanvas::Pc => 0,
        StudioCanvas::Mobile => 1,
    }
}

/// The stingers of the canvases of one studio. See the module
/// documentation.
pub struct StudioStingers {
    studio: Arc<StudioService>,
    loader: Arc<dyn StingerLoader>,
    state: Mutex<State>,
}

impl std::fmt::Debug for StudioStingers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StudioStingers").finish_non_exhaustive()
    }
}

impl StudioStingers {
    /// No stinger yet for the canvases of `studio`, read by `loader` once
    /// chosen.
    #[must_use]
    pub fn new(studio: Arc<StudioService>, loader: Arc<dyn StingerLoader>) -> Self {
        Self {
            studio,
            loader,
            state: Mutex::new(State {
                settings: ChosenStingers::default(),
                slots: [Slot::default(), Slot::default()],
                sinks: Vec::new(),
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The studio whose canvases these stingers play on.
    #[must_use]
    pub fn studio(&self) -> &Arc<StudioService> {
        &self.studio
    }

    /// The stinger chosen for `canvas`, if any.
    #[must_use]
    pub fn settings(&self, canvas: StudioCanvas) -> Option<StingerSettings> {
        self.state().settings.lock().get(canvas).cloned()
    }

    /// Hand each canvas's stinger to `sink`, now and whenever it changes.
    /// Sinks are called under this service's lock, in the order of the
    /// changes, so they must not call back into it.
    pub fn connect(&self, sink: StingerSink) {
        let mut state = self.state();
        for canvas in [StudioCanvas::Pc, StudioCanvas::Mobile] {
            let ready = &state.slots[index(canvas)].ready;
            sink(
                canvas,
                ready.as_ref().map(|ready| Arc::clone(&ready.overlay)),
            );
        }
        state.sinks.push(sink);
    }

    /// The stingers chosen, for the studio kept between runs.
    #[must_use]
    pub fn chosen(&self) -> CanvasStingers {
        self.state().settings.now()
    }

    /// The stingers chosen, followed even once this service is gone.
    pub(super) fn chosen_handle(&self) -> ChosenStingers {
        self.state().settings.clone()
    }

    /// Whether `canvas`'s stinger is read, so its transition can be it.
    #[must_use]
    pub fn is_ready(&self, canvas: StudioCanvas) -> bool {
        self.state().slots[index(canvas)].ready.is_some()
    }

    /// Why `canvas`'s stinger kept from the last run is not ready, in a
    /// sentence that names no file.
    #[must_use]
    pub fn problem(&self, canvas: StudioCanvas) -> Option<String> {
        self.state().slots[index(canvas)].problem.clone()
    }

    /// Read the stinger of `settings` and make it the transition of the
    /// `target` canvases. Blocks on the disk.
    ///
    /// # Errors
    ///
    /// Its frames cannot be read, or do not make a transition; nothing
    /// changes then.
    pub fn set(
        &self,
        target: CanvasTarget,
        settings: &StingerSettings,
    ) -> Result<(), StingerError> {
        let asked = self.state().ask(target);
        let ready = self.read(settings)?;
        self.apply(target, asked, settings, &ready);
        Ok(())
    }

    /// Read the images of `folder` as a stinger playing at `frame_rate`
    /// that cuts halfway, and make it the transition of the `target`
    /// canvases. Blocks on the disk.
    ///
    /// # Errors
    ///
    /// As [`set`](Self::set); also a folder or a frame rate
    /// [`StingerSettings::new`] refuses.
    pub fn choose(
        &self,
        target: CanvasTarget,
        folder: &Path,
        frame_rate: FrameRate,
    ) -> Result<(), StingerError> {
        let settings = StingerSettings::new(folder, frame_rate, 0)?;
        let asked = self.state().ask(target);
        let halfway = |frames| settings.duration_ms(frames).unwrap_or_default() / 2;
        let loaded = self
            .loader
            .load_cutting(folder, frame_rate, &|frames| {
                Duration::from_millis(u64::from(halfway(frames)))
            })
            .map_err(StingerError::Unreadable)?;
        let settings = settings.cutting_at(halfway(loaded.frames));
        let ready = Ready {
            transition: settings.transition(loaded.frames)?,
            overlay: loaded.overlay,
        };
        self.apply(target, asked, &settings, &ready);
        Ok(())
    }

    /// Make each `target` canvas's stinger its transition again, after
    /// another kind was used. Returns whether every one of them has a
    /// stinger ready; one that has none keeps its transition.
    pub fn play(&self, target: CanvasTarget) -> bool {
        let state = self.state();
        let mut every = true;
        for canvas in target.canvases() {
            match &state.slots[index(canvas)].ready {
                Some(ready) => {
                    self.studio
                        .set_canvas_transition(CanvasTarget::One(canvas), ready.transition);
                }
                None => every = false,
            }
        }
        every
    }

    /// Take back the stingers `kept` from the last run. Reads nothing:
    /// [`read_kept`](Self::read_kept) does.
    pub fn keep(&self, kept: &CanvasStingers) {
        let state = self.state();
        for canvas in StudioCanvas::ALL {
            if let Some(settings) = kept.get(canvas) {
                state
                    .settings
                    .lock()
                    .set(CanvasTarget::One(canvas), Some(settings));
            }
        }
    }

    /// Read the stingers taken back by [`keep`](Self::keep) and not read
    /// yet whose canvas has a stinger as its transition, with the length its
    /// frames have now; the other canvas takes the same one when they share
    /// it. A stinger no canvas plays is left unread: choosing it again reads
    /// it. Blocks on the disk; returns how many canvases have theirs.
    pub fn read_kept(&self) -> usize {
        let mut read = 0;
        for canvas in StudioCanvas::ALL {
            let (settings, target, asked) = {
                let mut state = self.state();
                let Some(settings) = state.settings.lock().get(canvas).cloned() else {
                    continue;
                };
                if state.slots[index(canvas)].ready.is_some() {
                    read += 1;
                    continue;
                }
                if self.studio.transition_for(canvas).kind() != TransitionKind::Stinger {
                    continue;
                }
                let shared = state.settings.lock().get(canvas.other()) == Some(&settings)
                    && state.slots[index(canvas.other())].ready.is_none();
                let target = if shared {
                    CanvasTarget::Both
                } else {
                    CanvasTarget::One(canvas)
                };
                let asked = state.ask(target);
                (settings, target, asked)
            };
            match self.read(&settings) {
                Ok(ready) => {
                    self.ready_again(target, asked, &ready);
                    read += 1;
                }
                Err(error) => {
                    warn!("a stinger kept from the last run cannot be played");
                    let mut state = self.state();
                    for canvas in target.canvases() {
                        let slot = &mut state.slots[index(canvas)];
                        if slot.taken < asked[index(canvas)] {
                            slot.problem = Some(error.to_string());
                        }
                    }
                    drop(state);
                    self.studio.touch();
                    if target == CanvasTarget::Both {
                        // The other canvas's is the one that just failed.
                        break;
                    }
                }
            }
        }
        read
    }

    /// Drop the stinger of the `target` canvases. A canvas whose
    /// transition is a stinger goes back to the default transition.
    pub fn clear(&self, target: CanvasTarget) {
        for canvas in target.canvases() {
            if self.studio.transition_for(canvas).kind() == TransitionKind::Stinger {
                self.studio
                    .set_canvas_transition(CanvasTarget::One(canvas), Transition::DEFAULT);
            }
        }
        let mut state = self.state();
        let asked = state.ask(target);
        state.settings.lock().set(target, None);
        for canvas in target.canvases() {
            let asked = asked[index(canvas)];
            state.slots[index(canvas)] = Slot {
                asked,
                taken: asked,
                ..Slot::default()
            };
            state.hand_out(canvas);
        }
        drop(state);
        self.studio.touch();
    }

    /// The frames of `settings` and the transition playing them.
    fn read(&self, settings: &StingerSettings) -> Result<Ready, StingerError> {
        let loaded = self
            .loader
            .load(
                settings.folder(),
                settings.frame_rate(),
                Duration::from_millis(u64::from(settings.cut_ms())),
            )
            .map_err(StingerError::Unreadable)?;
        Ok(Ready {
            transition: settings.transition(loaded.frames)?,
            overlay: loaded.overlay,
        })
    }

    /// Make `ready` the stinger of `settings` and the transition of the
    /// `target` canvases that took no stinger asked after `asked`.
    fn apply(
        &self,
        target: CanvasTarget,
        asked: [u64; 2],
        settings: &StingerSettings,
        ready: &Ready,
    ) {
        let mut state = self.state();
        for canvas in target.canvases() {
            if !state.slots[index(canvas)].take(asked[index(canvas)], ready) {
                continue;
            }
            state
                .settings
                .lock()
                .set(CanvasTarget::One(canvas), Some(settings));
            // The frames first: a change made in between has them.
            state.hand_out(canvas);
            self.studio
                .set_canvas_transition(CanvasTarget::One(canvas), ready.transition);
        }
        drop(state);
        // Another folder of the same length changes no transition.
        self.studio.touch();
    }

    /// The stinger kept for the `target` canvases is read: only a canvas
    /// whose transition is a stinger already takes it as its transition.
    fn ready_again(&self, target: CanvasTarget, asked: [u64; 2], ready: &Ready) {
        let mut state = self.state();
        for canvas in target.canvases() {
            if !state.slots[index(canvas)].take(asked[index(canvas)], ready) {
                continue;
            }
            state.hand_out(canvas);
            if self.studio.transition_for(canvas).kind() == TransitionKind::Stinger {
                self.studio
                    .set_canvas_transition(CanvasTarget::One(canvas), ready.transition);
            }
        }
        drop(state);
        self.studio.touch();
    }
}
