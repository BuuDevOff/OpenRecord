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
//! Reading the frames blocks on the disk: [`StudioStingers::set`] is
//! called off the UI thread. A folder that cannot be played changes
//! nothing. Errors and logs never name the folder or a file: they are
//! the user's content.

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

struct State {
    settings: CanvasStingers,
    /// The stinger read for each canvas, PC first.
    loaded: [Option<Arc<dyn StingerOverlay>>; 2],
    sinks: Vec<StingerSink>,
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
                settings: CanvasStingers::default(),
                loaded: [None, None],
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
        self.state().settings.get(canvas).cloned()
    }

    /// Hand each canvas's stinger to `sink`, now and whenever it changes.
    /// Sinks are called under this service's lock, in the order of the
    /// changes, so they must not call back into it.
    pub fn connect(&self, sink: StingerSink) {
        let mut state = self.state();
        for canvas in [StudioCanvas::Pc, StudioCanvas::Mobile] {
            sink(canvas, state.loaded[index(canvas)].clone());
        }
        state.sinks.push(sink);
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
        let loaded = self
            .loader
            .load(
                settings.folder(),
                settings.frame_rate(),
                Duration::from_millis(u64::from(settings.cut_ms())),
            )
            .map_err(StingerError::Unreadable)?;
        let transition = settings.transition(loaded.frames)?;
        self.studio.set_canvas_transition(target, transition);
        self.hand_out(target, Some(settings), Some(&loaded.overlay));
        Ok(())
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
        self.hand_out(target, None, None);
    }

    /// Keep `overlay` as the stinger of the `target` canvases and hand it
    /// to every sink.
    fn hand_out(
        &self,
        target: CanvasTarget,
        settings: Option<&StingerSettings>,
        overlay: Option<&Arc<dyn StingerOverlay>>,
    ) {
        let mut state = self.state();
        state.settings.set(target, settings);
        for canvas in target.canvases() {
            state.loaded[index(canvas)] = overlay.cloned();
            for sink in &state.sinks {
                sink(canvas, overlay.cloned());
            }
        }
    }
}
