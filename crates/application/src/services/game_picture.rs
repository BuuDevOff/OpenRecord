//! The full-screen game in the clips (ADR-0364, `TASK.md` 18.1): while the
//! clips alone hold the program pipeline, the program canvas may draw the
//! game in front of the player instead of the scene.
//!
//! A recording or a stream never holds a picture of it. A start first asks
//! for the scene again and waits for the encoder to take one
//! ([`GamePicture::back_to_scene`]); the fan-out then leaves out what was
//! still on its way ([`GamePicture::shows_game`]), and the encoder makes a
//! keyframe of the first picture of the scene, which refers to nothing
//! before it.
//!
//! The canvas marks its frames ([`GAME_FRAME`]), so that a repeat of one
//! by the pacer is known for what it shows whatever its time.

use std::fmt;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use openrecord_media_core::Timestamp;

/// The source identifier of a program frame that shows the game.
pub const GAME_FRAME: &str = "program-canvas:game";

/// How much later than a game frame's time its packet's may read, once
/// rounded to the encoder's time base: less than any frame lasts.
const ROUNDING_NS: i64 = 1_000_000;

#[derive(Debug, Default)]
struct State {
    /// The clips ask for the game.
    wanted: bool,
    /// Capture time of the last frame the canvas composed of the game.
    composed: Option<i64>,
    /// The encoder took none of a later time yet.
    waiting: bool,
    /// Whether the last frame the encoder took showed the game.
    showing: bool,
    /// Time of the last frame of the game the encoder took.
    encoded: Option<i64>,
}

/// Shared by a program canvas, its pipeline and the program's outputs.
#[derive(Default)]
pub struct GamePicture {
    state: Mutex<State>,
    scene: Condvar,
}

impl fmt::Debug for GamePicture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GamePicture").finish_non_exhaustive()
    }
}

impl GamePicture {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ask for the game, or for the scene again.
    pub fn want(&self, game: bool) {
        self.lock().wanted = game;
    }

    /// Whether the game is asked for.
    #[must_use]
    pub fn is_wanted(&self) -> bool {
        self.lock().wanted
    }

    /// The canvas is about to compose the game at `pts`. `false` when the
    /// scene was asked for meanwhile: it must draw the scene.
    #[must_use]
    pub fn compose(&self, pts: Timestamp) -> bool {
        let Ok(at) = pts.as_nanos() else {
            return false;
        };
        let mut state = self.lock();
        if state.wanted {
            state.composed = Some(at);
            state.waiting = true;
        }
        state.wanted
    }

    /// The encoder takes a frame of `pts`, captured at `captured`, that
    /// shows the `game` or the scene. Returns whether it must be a
    /// keyframe: the first of the scene after the game.
    #[must_use]
    pub fn encode(&self, game: bool, pts: Timestamp, captured: Timestamp) -> bool {
        let mut state = self.lock();
        let back = state.showing && !game;
        state.showing = game;
        if game {
            state.encoded = pts.as_nanos().ok().max(state.encoded);
        } else if state.waiting && captured.as_nanos().ok() > state.composed {
            state.waiting = false;
            self.scene.notify_all();
        }
        back
    }

    /// Ask for the scene and wait, `limit` at most, for the encoder to take
    /// a frame of it. `false` when none came in time.
    #[must_use]
    pub fn back_to_scene(&self, limit: Duration) -> bool {
        let mut state = self.lock();
        state.wanted = false;
        let (state, _) = self
            .scene
            .wait_timeout_while(state, limit, |state| state.waiting)
            .unwrap_or_else(PoisonError::into_inner);
        !state.waiting
    }

    /// A pipeline is about to open: nothing of an older one is waited for.
    pub fn renew(&self) {
        let mut state = self.lock();
        // Its times say nothing of the new one's either.
        *state = State::default();
    }

    /// Whether the packet of `pts` may show the game.
    #[must_use]
    pub fn shows_game(&self, pts: Timestamp) -> bool {
        let state = self.lock();
        match (state.encoded, pts.as_nanos()) {
            (None, _) => false,
            (Some(last), Ok(at)) => at <= last.saturating_add(ROUNDING_NS),
            // A time that cannot be read is not said to be the scene's.
            (Some(_), Err(_)) => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(at: i64) -> Timestamp {
        Timestamp::from_nanos(at * 1_000_000)
    }

    #[test]
    fn packets_up_to_the_last_game_frame_may_show_it_and_later_ones_do_not() {
        let picture = GamePicture::default();
        assert!(!picture.shows_game(ms(0)), "no game was ever drawn");
        picture.want(true);
        assert!(picture.compose(ms(10)));
        assert!(!picture.encode(true, ms(10), ms(10)));
        // A repeat of it, later.
        assert!(!picture.encode(true, ms(26), ms(10)));
        assert!(picture.shows_game(ms(10)) && picture.shows_game(ms(26)));
        assert!(!picture.shows_game(ms(43)));
        picture.want(false);
        assert!(!picture.compose(ms(43)), "the scene was asked for");
        assert!(picture.encode(false, ms(43), ms(43)), "a keyframe");
        assert!(!picture.encode(false, ms(60), ms(60)), "only the first");
        assert!(!picture.shows_game(ms(60)) && picture.shows_game(ms(26)));
    }

    #[test]
    fn a_start_waits_for_the_scene_and_gives_up_at_its_limit() {
        let picture = std::sync::Arc::new(GamePicture::default());
        assert!(picture.back_to_scene(Duration::ZERO), "nothing to wait for");
        picture.want(true);
        assert!(picture.compose(ms(10)));
        assert!(!picture.back_to_scene(Duration::from_millis(5)));
        assert!(!picture.is_wanted(), "the scene stays asked for");
        // An older picture of the scene, repeated: the game is still to come.
        assert!(!picture.encode(false, ms(12), ms(1)));
        assert!(!picture.back_to_scene(Duration::ZERO));
        let encoder = std::sync::Arc::clone(&picture);
        let thread = std::thread::spawn(move || {
            let _ = encoder.encode(true, ms(17), ms(10));
            let _ = encoder.encode(false, ms(33), ms(33));
        });
        assert!(picture.back_to_scene(Duration::from_secs(30)));
        thread.join().unwrap();
        // A pipeline of its own waits for nothing older.
        picture.want(true);
        assert!(picture.compose(ms(50)));
        let _ = picture.encode(true, ms(50), ms(50));
        picture.renew();
        assert!(picture.back_to_scene(Duration::ZERO));
        assert!(!picture.shows_game(ms(1)), "times that start again");
    }
}
