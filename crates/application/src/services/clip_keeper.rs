//! Keeps the clips as the user's switch says (ADR-0364, `TASK.md` 18.2).
//!
//! One thread reads the preferences each `every`: it turns the clips of the
//! program's outputs on and off, opens their pipeline again when it ended on
//! its own, and renews it when the settings of the picture changed while
//! nothing else ran on it. What failed is tried again after [`RETRY`], and
//! said meanwhile.
//!
//! With a [`GameWatch`], each turn also looks at the program in full screen
//! while the clips run or may start with a game (ADR-0389): the user can
//! have clips kept while a game is open, and only then.

use std::fmt;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use openrecord_domain::canvas::CanvasSet;
use tracing::warn;

use crate::ports::clips::{ClipState, ClipStatus};
use crate::ports::preferences::PreferencesStore;
use crate::services::clip_games::GameWatch;
use crate::services::encoder_settings::output::OutputVideoSettings;
use crate::services::program_output::{OutputError, ProgramOutputs};

/// How long after a failure the clips are tried again.
pub const RETRY: Duration = Duration::from_secs(5);

/// Name of the keeper's thread.
pub const KEEPER_THREAD: &str = "openrecord-clips";

/// Why the clips do not run, when nothing more precise applies.
pub const CLIPS_FAILED: &str = "Clips could not start.";

/// The settings a pipeline reads when it opens.
#[derive(Debug, Clone, PartialEq)]
struct Picture {
    canvases: Option<CanvasSet>,
    encoder: Option<OutputVideoSettings>,
}

impl Picture {
    /// As `preferences` keep them now; `None` when they cannot be read,
    /// which changes nothing.
    fn read(preferences: &dyn PreferencesStore) -> Option<Self> {
        Some(Self {
            canvases: preferences.canvas_set().ok()?,
            encoder: preferences.output_video().ok()?,
        })
    }
}

/// The keeper's turns, without its thread.
struct Turns {
    outputs: Arc<ProgramOutputs>,
    preferences: Arc<dyn PreferencesStore>,
    /// The game that is played, to start with it.
    games: Option<Arc<GameWatch>>,
    /// Whether the app may be used at all.
    open: Box<dyn Fn() -> bool + Send>,
    state: Arc<Mutex<ClipState>>,
    on: bool,
    picture: Option<Picture>,
    retry: Duration,
    /// When the last failure may be tried again.
    not_before: Option<Instant>,
}

impl Turns {
    /// Whether clips are to be kept now. What cannot be read is off:
    /// nothing is captured then.
    fn wanted(&self) -> bool {
        if !(self.open)() {
            return false;
        }
        let always = self.preferences.clipping().unwrap_or(false);
        let Some(games) = &self.games else {
            return always;
        };
        let with_games = self
            .preferences
            .clip_preferences()
            .is_ok_and(|clips| clips.with_games);
        if always || with_games {
            games.look();
        }
        always || (with_games && games.is_playing())
    }

    /// Bring the clips to what the preferences say.
    fn turn(&mut self) {
        if !self.wanted() {
            if self.on || self.not_before.is_some() {
                self.outputs.stop_clipping();
                self.on = false;
                self.not_before = None;
                self.say(ClipState::Off);
            }
            return;
        }
        if self.not_before.is_some_and(|at| Instant::now() < at) {
            return;
        }
        // Clips that cannot be read show the scene.
        let game = self
            .preferences
            .clip_preferences()
            .is_ok_and(|clips| clips.game);
        self.outputs.set_clip_game(game);
        let picture = Picture::read(self.preferences.as_ref());
        let result = if self.on {
            let renew = picture.is_some() && picture != self.picture;
            self.outputs.keep_clipping(renew)
        } else {
            self.outputs.start_clipping().map(|()| true)
        };
        match result {
            Ok(applied) => {
                // Settings changed during a recording or a stream apply
                // once it stops: they still differ then.
                if applied && picture.is_some() {
                    self.picture = picture;
                }
                self.on = true;
                self.not_before = None;
                self.say(ClipState::On);
            }
            Err(error) => {
                self.not_before = Some(Instant::now() + self.retry);
                self.say(ClipState::Waiting(sentence(&error)));
            }
        }
    }

    fn say(&self, state: ClipState) {
        let mut said = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if let ClipState::Waiting(reason) = &state {
            if *said != state {
                warn!(reason, "the clips do not run");
            }
        }
        *said = state;
    }
}

/// Why the clips do not run, for the user.
fn sentence(error: &OutputError) -> String {
    match error {
        OutputError::Unavailable(reason) | OutputError::Launch(reason) => reason.clone(),
        other => {
            warn!(error = %other, "the clips could not start");
            CLIPS_FAILED.to_owned()
        }
    }
}

/// Keeps the clips until dropped, which turns them off and waits for their
/// pipeline to stop.
pub struct ClipKeeper {
    games: Option<Arc<GameWatch>>,
    state: Arc<Mutex<ClipState>>,
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl fmt::Debug for ClipKeeper {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClipKeeper").finish_non_exhaustive()
    }
}

/// Reads where a [`ClipKeeper`]'s clips stand.
#[derive(Debug, Clone)]
pub struct KeptClips {
    state: Arc<Mutex<ClipState>>,
    games: Option<Arc<GameWatch>>,
}

impl ClipStatus for KeptClips {
    fn state(&self) -> ClipState {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn skip_game(&self) {
        if let Some(games) = &self.games {
            games.skip();
        }
    }
}

impl ClipKeeper {
    /// Keep the clips of `outputs` as `preferences` say, read each `every`,
    /// and only while `open` says that the app may be used. `games` tells
    /// when a game is open, for the user who has clips kept only then.
    #[must_use]
    pub fn start(
        outputs: Arc<ProgramOutputs>,
        preferences: Arc<dyn PreferencesStore>,
        games: Option<Arc<GameWatch>>,
        open: impl Fn() -> bool + Send + 'static,
        every: Duration,
    ) -> Self {
        Self::retrying(outputs, preferences, games, open, every, RETRY)
    }

    /// [`Self::start`], trying again `retry` after a failure.
    pub(crate) fn retrying(
        outputs: Arc<ProgramOutputs>,
        preferences: Arc<dyn PreferencesStore>,
        games: Option<Arc<GameWatch>>,
        open: impl Fn() -> bool + Send + 'static,
        every: Duration,
        retry: Duration,
    ) -> Self {
        let state = Arc::<Mutex<ClipState>>::default();
        let followed = games.clone();
        let (stop, stopped) = mpsc::channel::<()>();
        let mut turns = Turns {
            outputs,
            preferences,
            games,
            open: Box::new(open),
            state: Arc::clone(&state),
            on: false,
            picture: None,
            retry,
            not_before: None,
        };
        let thread = std::thread::Builder::new()
            .name(KEEPER_THREAD.to_owned())
            .spawn(move || {
                loop {
                    turns.turn();
                    match stopped.recv_timeout(every) {
                        Err(RecvTimeoutError::Timeout) => {}
                        Ok(()) | Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
                turns.outputs.stop_clipping();
            })
            .inspect_err(|error| warn!(%error, "the clips cannot be kept"))
            .ok();
        Self {
            games: followed,
            state,
            stop: Some(stop),
            thread,
        }
    }

    /// Where the clips stand, for the window.
    #[must_use]
    pub fn status(&self) -> KeptClips {
        KeptClips {
            state: Arc::clone(&self.state),
            games: self.games.clone(),
        }
    }
}

impl Drop for ClipKeeper {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests;
