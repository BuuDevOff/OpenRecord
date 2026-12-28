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
//!
//! The user chooses the canvases (ADR-0392): each has its own pipeline and
//! its own turn.

use std::fmt;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use openrecord_domain::canvas::CanvasSet;
use tracing::{error, warn};

use crate::ports::clips::{ClipState, ClipStatus, ClipStorage};
use crate::ports::preferences::{ClipCanvases, PreferencesStore};
use crate::services::clip_canvases::{feed_replay, ClippedCanvases, ClipsBeside, NO_MOBILE_CANVAS};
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

/// The clips of one canvas.
struct Kept {
    outputs: Arc<ProgramOutputs>,
    on: bool,
    picture: Option<Picture>,
    /// When the last failure may be tried again.
    not_before: Option<Instant>,
}

impl Kept {
    fn new(outputs: Arc<ProgramOutputs>) -> Self {
        Self {
            outputs,
            on: false,
            picture: None,
            not_before: None,
        }
    }

    fn stop(&mut self) {
        if self.on || self.not_before.is_some() {
            self.outputs.stop_clipping();
            self.on = false;
            self.not_before = None;
        }
    }

    /// Bring the pipeline to `picture`, showing the `game` in front if
    /// asked. `None` while a failure waits to be tried again.
    fn keep(&mut self, game: bool, picture: Option<Picture>, retry: Duration) -> Option<ClipState> {
        if self.not_before.is_some_and(|at| Instant::now() < at) {
            return None;
        }
        self.outputs.set_clip_game(game);
        let result = if self.on {
            let renew = picture.is_some() && picture != self.picture;
            self.outputs.keep_clipping(renew)
        } else {
            self.outputs.start_clipping().map(|()| true)
        };
        Some(match result {
            Ok(applied) => {
                // Settings changed during a recording or a stream apply
                // once it stops: they still differ then.
                if applied && picture.is_some() {
                    self.picture = picture;
                }
                self.on = true;
                self.not_before = None;
                ClipState::On
            }
            Err(error) => {
                self.not_before = Some(Instant::now() + retry);
                ClipState::Waiting(sentence(&error))
            }
        })
    }
}

/// The keeper's turns, without its thread.
struct Turns {
    program: Kept,
    /// The clips of the Mobile canvas, while they are asked for.
    mobile: Option<Kept>,
    /// The canvases beside the program.
    beside: Option<ClipsBeside>,
    preferences: Arc<dyn PreferencesStore>,
    /// The game that is played, to start with it.
    games: Option<Arc<GameWatch>>,
    /// Whether the app may be used at all.
    open: Box<dyn Fn() -> bool + Send>,
    state: Arc<Mutex<ClipState>>,
    storage: Arc<Mutex<ClipStorage>>,
    retry: Duration,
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
        let wanted = self.wanted();
        // Clips that cannot be read show the scene of the program.
        let (game, chosen) = self
            .preferences
            .clip_preferences()
            .map_or((false, ClipCanvases::Program), |clips| {
                (clips.game, clips.canvases)
            });
        let canvases = self.beside.as_ref().map(|beside| &beside.canvases);
        let clipped = ClippedCanvases::of(chosen, canvases);
        // Fed by a recording or a stream of that canvas too, as the
        // program's buffer is.
        self.follow_mobile(clipped.mobile);
        if !wanted {
            self.stop();
            self.say(ClipState::Off);
            return;
        }
        let picture = Picture::read(self.preferences.as_ref());
        let mut states = Vec::new();
        if clipped.program {
            states.push(self.program.keep(game, picture.clone(), self.retry));
        } else {
            self.program.stop();
        }
        if let Some(mobile) = &mut self.mobile {
            // Its scene, never the game: a wide picture has no place there.
            states.push(mobile.keep(false, picture, self.retry));
        }
        if clipped.no_mobile {
            states.push(Some(ClipState::Waiting(NO_MOBILE_CANVAS.to_owned())));
        }
        // One that waits says why for both, until it is tried again.
        if states.iter().any(Option::is_none) {
            return;
        }
        let mut states = states.into_iter().flatten();
        let waits = states.find(|state| matches!(state, ClipState::Waiting(_)));
        self.say(waits.unwrap_or(ClipState::On));
    }

    /// Keep the clips of the Mobile canvas on `outputs`, and no longer on
    /// the ones before them.
    fn follow_mobile(&mut self, outputs: Option<Arc<ProgramOutputs>>) {
        let same = match (&self.mobile, &outputs) {
            (Some(kept), Some(outputs)) => Arc::ptr_eq(&kept.outputs, outputs),
            (None, None) => true,
            _ => false,
        };
        if !same {
            if let Some(mut former) = self.mobile.take() {
                former.stop();
                former.outputs.set_replay(None);
                former.outputs.set_store_hook(None);
            }
            let hook = self.beside.as_ref().and_then(|beside| beside.hook.clone());
            self.mobile = outputs.map(|outputs| {
                outputs.set_store_hook(hook);
                Kept::new(outputs)
            });
        }
        if let Some(kept) = &self.mobile {
            feed_replay(&kept.outputs, self.preferences.as_ref());
        }
    }

    fn stop(&mut self) {
        self.program.stop();
        if let Some(mobile) = &mut self.mobile {
            mobile.stop();
        }
    }

    /// Say where the content waits, of every canvas together: one the disk
    /// refused is told first.
    fn say_storage(&self) {
        let kept = std::iter::once(&self.program).chain(&self.mobile);
        let storage =
            kept.filter(|kept| kept.on)
                .filter_map(|kept| kept.outputs.replay())
                .map(|replay| replay.storage())
                .fold(ClipStorage::Memory, |all, one| match (all, one) {
                    (refused @ ClipStorage::Refused(_), _)
                    | (_, refused @ ClipStorage::Refused(_)) => refused,
                    (ClipStorage::Disk { bytes }, ClipStorage::Disk { bytes: more }) => {
                        ClipStorage::Disk {
                            bytes: bytes.saturating_add(more),
                        }
                    }
                    (disk @ ClipStorage::Disk { .. }, _) | (_, disk) => disk,
                });
        *self.storage.lock().unwrap_or_else(PoisonError::into_inner) = storage;
    }

    /// The app ends: what waits on the disk goes with its file.
    fn end(&mut self) {
        self.stop();
        for kept in std::iter::once(&self.program).chain(&self.mobile) {
            if let Some(replay) = kept.outputs.replay() {
                if replay.settings().is_on_disk() {
                    replay.end();
                }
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
        OutputError::Recording(error) if error.is_expected() => {
            warn!(%error, "the clips could not start");
            CLIPS_FAILED.to_owned()
        }
        other => {
            error!(error = %other, "the clips could not start");
            CLIPS_FAILED.to_owned()
        }
    }
}

/// Keeps the clips until dropped, which turns them off and waits for their
/// pipeline to stop.
pub struct ClipKeeper {
    games: Option<Arc<GameWatch>>,
    state: Arc<Mutex<ClipState>>,
    storage: Arc<Mutex<ClipStorage>>,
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
    storage: Arc<Mutex<ClipStorage>>,
    games: Option<Arc<GameWatch>>,
}

impl ClipStatus for KeptClips {
    fn state(&self) -> ClipState {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn storage(&self) -> ClipStorage {
        self.storage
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
    ///
    /// `beside` holds the canvases beside the program, whose Mobile one may
    /// be clipped too.
    #[must_use]
    pub fn start(
        outputs: Arc<ProgramOutputs>,
        beside: Option<ClipsBeside>,
        preferences: Arc<dyn PreferencesStore>,
        games: Option<Arc<GameWatch>>,
        open: impl Fn() -> bool + Send + 'static,
        every: Duration,
    ) -> Self {
        Self::retrying(outputs, beside, preferences, games, open, every, RETRY)
    }

    /// [`Self::start`], trying again `retry` after a failure.
    pub(crate) fn retrying(
        outputs: Arc<ProgramOutputs>,
        beside: Option<ClipsBeside>,
        preferences: Arc<dyn PreferencesStore>,
        games: Option<Arc<GameWatch>>,
        open: impl Fn() -> bool + Send + 'static,
        every: Duration,
        retry: Duration,
    ) -> Self {
        let state = Arc::<Mutex<ClipState>>::default();
        let storage = Arc::<Mutex<ClipStorage>>::default();
        let followed = games.clone();
        let (stop, stopped) = mpsc::channel::<()>();
        let mut turns = Turns {
            program: Kept::new(outputs),
            mobile: None,
            beside,
            preferences,
            games,
            open: Box::new(open),
            state: Arc::clone(&state),
            storage: Arc::clone(&storage),
            retry,
        };
        let thread = std::thread::Builder::new()
            .name(KEEPER_THREAD.to_owned())
            .spawn(move || {
                loop {
                    turns.turn();
                    turns.say_storage();
                    match stopped.recv_timeout(every) {
                        Err(RecvTimeoutError::Timeout) => {}
                        Ok(()) | Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
                turns.end();
            })
            .inspect_err(|error| warn!(%error, "the clips cannot be kept"))
            .ok();
        Self {
            games: followed,
            state,
            storage,
            stop: Some(stop),
            thread,
        }
    }

    /// Where the clips stand, for the window.
    #[must_use]
    pub fn status(&self) -> KeptClips {
        KeptClips {
            state: Arc::clone(&self.state),
            storage: Arc::clone(&self.storage),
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
