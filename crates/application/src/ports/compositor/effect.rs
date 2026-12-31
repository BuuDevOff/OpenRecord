//! What the compositors are given of an effect of a plugin (ADR-0455): its
//! shaders made ready, what one layer has of it, and what it costs.
//!
//! The application answers every question the package asks of the settings
//! before a compositor sees them: [`EffectRun`] names no key.

use std::fmt;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use openrecord_domain::plugin::effect::{EffectDescription, EffectPass, MAX_ACTIONS};
use openrecord_domain::plugin::settings::{SettingValues, MAX_SETTINGS};

/// The shaders of a plugin's effect, made ready before anything draws them.
/// Keep one for each effect, and one more for each file of the user's: the
/// compositors hold its shaders as long as someone holds it.
pub struct EffectProgram {
    /// Its passes, in order.
    pub passes: Vec<EffectPass>,
    /// The pass whose last picture its shaders read, by place.
    pub remembers: Option<usize>,
    /// Each shader, in the form the compositor runs. Empty for one that only
    /// passes left out run, as a file the user has not chosen.
    pub code: Vec<Arc<[u8]>>,
}

impl fmt::Debug for EffectProgram {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EffectProgram")
            .field("passes", &self.passes)
            .field("remembers", &self.remembers)
            .finish_non_exhaustive()
    }
}

/// Which picture of its past an effect reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectMemory {
    /// Names the effect on one item of a scene: the same at each frame,
    /// another for each other item and effect, and for each view that
    /// filters through the same `SceneFilterer`.
    pub owner: u64,
    /// Names the frame being drawn: another at each frame of the view, the
    /// same for all its layers and for both scenes of a transition. The
    /// past moves on once for each.
    pub moment: u64,
}

/// What the shader is given of an action never pressed.
pub const NOT_PRESSED: [f32; 4] = [0.0, 1e9, 0.0, 0.0];

/// What the shader is given of an action: whether it is on, seconds since
/// the last press, and how many there were.
#[must_use]
pub fn pressed(on: bool, since: Duration, presses: u32) -> [f32; 4] {
    #[allow(clippy::cast_precision_loss)] // Exact to 2^24 presses.
    let presses = presses as f32;
    [f32::from(u8::from(on)), since.as_secs_f32(), presses, 0.0]
}

/// Seconds after a press past which an effect that does not move is drawn
/// again only when something else changes.
const SETTLED: f32 = 60.0;

/// An effect as one layer has it.
#[derive(Debug, Clone)]
pub struct EffectRun {
    /// What runs.
    pub program: Arc<EffectProgram>,
    /// What its shaders are given.
    pub params: [[f32; 4]; MAX_SETTINGS],
    /// Whether it changes with time.
    pub moves: bool,
    /// Seconds it has been moving for; 0 when it does not move.
    pub time: f32,
    /// Transparent pixels added on each side of the source.
    pub grow: u32,
    /// The passes left out: bit `n` for pass `n`.
    pub left_out: u16,
    /// The user's picture, by its index among the sources, as the image of
    /// a mask. `None` without one, or when it could not be read.
    pub picture: Option<usize>,
    /// What its shaders are given of each action ([`pressed`]).
    pub actions: [[f32; 4]; MAX_ACTIONS],
    /// Whose past it reads. Without it, an effect that remembers finds a
    /// transparent picture.
    pub memory: Option<EffectMemory>,
    /// Whether its source must not be drawn without it: a compositor that
    /// cannot run it fails.
    pub hides: bool,
    /// Told how long it takes. Keep one for each effect of each item.
    pub cost: Arc<EffectCost>,
}

impl EffectRun {
    /// `program` with `params`: it does not move, adds no room, leaves no
    /// pass out, and has neither picture nor past.
    #[must_use]
    pub fn new(program: Arc<EffectProgram>, params: [[f32; 4]; MAX_SETTINGS]) -> Self {
        Self {
            program,
            params,
            moves: false,
            time: 0.0,
            grow: 0,
            left_out: 0,
            picture: None,
            actions: [NOT_PRESSED; MAX_ACTIONS],
            memory: None,
            hides: false,
            cost: Arc::default(),
        }
    }

    /// `program` as `described` says for `values`. What the settings do not
    /// tell is left to give: `time`, `picture`, `actions`, `memory`, `cost`.
    #[must_use]
    pub fn of(
        program: Arc<EffectProgram>,
        described: &EffectDescription,
        values: &SettingValues,
    ) -> Self {
        Self {
            moves: described.moves_in(values),
            grow: described.grow_in(values),
            left_out: described.left_out(values),
            hides: described.hides_in(values),
            ..Self::new(program, described.params(values))
        }
    }

    /// Whether it gives the same picture of the same source for as long as
    /// it is equal to itself. One that is not has to be drawn at each frame.
    #[must_use]
    pub fn timeless(&self) -> bool {
        !self.moves && self.program.remembers.is_none()
    }

    /// Whether a view has to draw again though nothing else changed: it
    /// moves, remembers, or was pressed less than a minute ago.
    #[must_use]
    pub fn restless(&self) -> bool {
        !self.timeless() || self.actions.iter().any(|action| action[1] < SETTLED)
    }
}

impl PartialEq for EffectRun {
    /// Whether both give the same picture of the same source.
    fn eq(&self, other: &Self) -> bool {
        let same_press = |(one, other): (&[f32; 4], &[f32; 4])| {
            let since = one[1].to_bits() == other[1].to_bits()
                || (!self.moves && one[1] >= SETTLED && other[1] >= SETTLED);
            since && [one[0], one[2]] == [other[0], other[2]]
        };
        Arc::ptr_eq(&self.program, &other.program)
            && self.params == other.params
            && (self.moves, self.grow, self.left_out, self.picture)
                == (other.moves, other.grow, other.left_out, other.picture)
            && self.time.to_bits() == other.time.to_bits()
            && self.memory == other.memory
            && self.actions.iter().zip(&other.actions).all(same_press)
    }
}

/// Makes the shaders of effects ready. It takes some milliseconds for each:
/// never on a thread that draws.
pub trait EffectCompiler: fmt::Debug + Send + Sync {
    /// `shader`, WGSL of a plugin or of the user, checked and in the form
    /// the compositor runs.
    ///
    /// # Errors
    ///
    /// Why it cannot run, with the line, for who wrote it.
    fn compile(&self, shader: &str) -> Result<Arc<[u8]>, String>;
}

/// Times kept of an effect.
const SAMPLES: usize = 8;

/// One drawing in this many is timed: four a second at 60 frames.
const TIMED_EVERY: u32 = 15;

/// One effect may take this part of a frame, at most.
const SHARE_OF_ONE: u32 = 4;

/// All the effects of a view together may take this part of a frame.
const SHARE_OF_ALL: u32 = 2;

/// How long an effect takes on the graphics card, one drawing in some.
///
/// What counts is the fastest of the last [`SAMPLES`]: the card's clock also
/// runs while a game has it, so a time is never too short, only too long.
#[derive(Debug, Default)]
pub struct EffectCost {
    drawn: AtomicU32,
    times: Mutex<Times>,
}

#[derive(Debug, Default)]
struct Times {
    last: [Duration; SAMPLES],
    taken: usize,
}

impl EffectCost {
    /// For a compositor: count a drawing, and say whether to time it.
    #[must_use]
    pub fn due(&self) -> bool {
        self.drawn
            .fetch_add(1, Ordering::Relaxed)
            .is_multiple_of(TIMED_EVERY)
    }

    /// For a compositor: a drawing took the card `time`.
    pub fn record(&self, time: Duration) {
        let mut times = self.times.lock().unwrap_or_else(PoisonError::into_inner);
        let place = times.taken % SAMPLES;
        times.last[place] = time;
        times.taken += 1;
    }

    /// What it takes, once enough drawings were timed: some two seconds.
    #[must_use]
    pub fn time(&self) -> Option<Duration> {
        let times = self.times.lock().unwrap_or_else(PoisonError::into_inner);
        (times.taken >= SAMPLES)
            .then(|| times.last.iter().min().copied())
            .flatten()
    }
}

/// Which of the effects a view draws has to be turned off, by its place in
/// `costs`, for the view to keep a frame each `interval`: the slowest, when
/// it takes more than a quarter of a frame or all of them more than half.
/// Ask again some seconds after turning one off, with a new [`EffectCost`]
/// for one turned on again.
#[must_use]
pub fn effect_to_stop<'a>(
    costs: impl IntoIterator<Item = &'a EffectCost>,
    interval: Duration,
) -> Option<usize> {
    let mut all = Duration::ZERO;
    let mut slowest: Option<(usize, Duration)> = None;
    for (place, cost) in costs.into_iter().enumerate() {
        let Some(time) = cost.time() else { continue };
        all += time;
        if slowest.is_none_or(|(_, most)| time > most) {
            slowest = Some((place, time));
        }
    }
    let (place, most) = slowest?;
    (most > interval / SHARE_OF_ONE || all > interval / SHARE_OF_ALL).then_some(place)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(remembers: Option<usize>) -> EffectRun {
        let program = EffectProgram {
            passes: Vec::new(),
            remembers,
            code: Vec::new(),
        };
        EffectRun::new(Arc::new(program), [[0.0; 4]; MAX_SETTINGS])
    }

    #[test]
    fn a_press_counts_for_a_minute() {
        let at = |seconds| {
            let mut run = run(None);
            run.actions[1] = pressed(true, Duration::from_secs(seconds), 1);
            run
        };
        let first = at(1);
        let later = |seconds, moves| {
            let actions = at(seconds).actions;
            EffectRun {
                moves,
                actions,
                ..first.clone()
            }
        };
        assert_eq!(first, first.clone());
        assert_ne!(first, later(2, false));
        assert!(first.restless() && first.timeless());
        assert_eq!(later(70, false), later(80, false));
        assert!(!later(70, false).restless());
        assert_ne!(later(70, true), later(80, true));
        let mut off = later(80, false);
        off.actions[1][0] = 0.0;
        assert_ne!(later(70, false), off);
    }

    #[test]
    fn an_effect_that_remembers_is_another_at_each_moment() {
        let mut one = run(Some(0));
        one.memory = Some(EffectMemory {
            owner: 7,
            moment: 1,
        });
        let mut next = one.clone();
        assert_eq!(one, next);
        assert!(!one.timeless());
        next.memory = Some(EffectMemory {
            owner: 7,
            moment: 2,
        });
        assert_ne!(one, next);
    }

    #[test]
    fn the_slowest_is_turned_off_when_a_frame_has_no_room() {
        let frame = Duration::from_millis(16);
        let cost = |times: &[u64]| {
            let cost = EffectCost::default();
            for time in times.iter().cycle().take(SAMPLES) {
                cost.record(Duration::from_millis(*time));
            }
            cost
        };
        assert_eq!(effect_to_stop(&[cost(&[3]), cost(&[4])], frame), None);
        assert_eq!(effect_to_stop(&[cost(&[3]), cost(&[5])], frame), Some(1));
        let three = [cost(&[3]), cost(&[4]), cost(&[3])];
        assert_eq!(effect_to_stop(&three, frame), Some(1));
        // A game that holds the card now and then is not the effect's.
        assert_eq!(effect_to_stop(&[cost(&[40, 1])], frame), None);
        let few = EffectCost::default();
        few.record(Duration::from_secs(1));
        assert_eq!(effect_to_stop(&[few], frame), None);
        let due = EffectCost::default();
        assert_eq!((0..60).filter(|_| due.due()).count(), 4);
    }
}
