//! What one canvas's outputs draw, frame by frame, in studio mode and out
//! of it (TASK.md 5.7a, 5.7b).
//!
//! A [`ProgramTrack`] belongs to the loop of one canvas (PC 16:9 or
//! Mobile 9:16). For each frame, stamped with its presentation time, it
//! reads the [`StudioService`] and says what that frame shows: the
//! Program scene, or a transition from the former Program to the new
//! one, with the media time it started at. The compositor then draws that
//! transition with its own engine (ADR-0079): its progress is computed
//! from the start and the frame's timestamps, never from the wall clock,
//! and this track ends the transition on the frame the engine reaches 1.
//!
//! The Preview never appears here: it is a scene for the on-screen
//! preview only, so a track never asks the outputs to compose it, and
//! studio mode adds no capture and no encoder session to them
//! (ADR-0078 section 4). Only during a transition does a frame name two
//! scenes, the outgoing and the incoming Program.
//!
//! A track is plain state, owned by its canvas loop; it takes no lock but
//! the service's, and that only when the service's lock-free revision
//! moved since the last frame.

use openrecord_domain::ids::SceneId;
use openrecord_domain::studio::{StudioCanvas, Transition, TransitionKind};
use openrecord_media_core::Timestamp;

use super::StudioService;

/// What one frame of a canvas's outputs shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramFrame {
    /// No scene is on air on this canvas.
    Empty,
    /// The Program scene alone.
    Scene(SceneId),
    /// A transition from the former Program to the new one, started on
    /// the frame stamped `start`. The compositor computes the progress
    /// from `start` and the frame's own timestamp.
    Transition {
        /// The outgoing Program.
        from: SceneId,
        /// The incoming Program.
        to: SceneId,
        /// How it changes.
        transition: Transition,
        /// The presentation time of the transition's first frame.
        start: Timestamp,
    },
}

impl ProgramFrame {
    /// The scenes this frame composes: none, one, or two during a
    /// transition (outgoing first).
    #[must_use]
    pub fn scenes(self) -> Vec<SceneId> {
        match self {
            Self::Empty => Vec::new(),
            Self::Scene(scene) => vec![scene],
            Self::Transition { from, to, .. } => vec![from, to],
        }
    }
}

/// A transition in progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Running {
    from: SceneId,
    to: SceneId,
    transition: Transition,
    start: Timestamp,
}

/// Follows the Program of one canvas for its outputs. See the module
/// documentation.
#[derive(Debug, Clone)]
pub struct ProgramTrack {
    canvas: StudioCanvas,
    /// The service revision read last; the service is locked again only
    /// when its revision moves.
    polled: u64,
    /// The revision of the last Program change taken.
    taken: u64,
    /// The collection opened (`StudioService::opened`) the scenes below
    /// are of.
    opened: u64,
    /// The scene on air once any transition ends.
    on_air: Option<SceneId>,
    running: Option<Running>,
}

impl ProgramTrack {
    /// A track for `canvas`, showing its Program as it is now. A change
    /// made before the track exists is not replayed as a transition.
    #[must_use]
    pub fn new(canvas: StudioCanvas, studio: &StudioService) -> Self {
        // Read the revision first: the state read after is at least this new.
        let polled = studio.revision();
        let taken = studio.last_change(canvas).map_or(0, |last| last.revision);
        Self {
            canvas,
            polled,
            taken,
            opened: studio.opened(),
            on_air: studio.program(canvas),
            running: None,
        }
    }

    /// The canvas this track follows.
    #[must_use]
    pub const fn canvas(&self) -> StudioCanvas {
        self.canvas
    }

    /// Whether a transition is drawing.
    #[must_use]
    pub const fn is_transitioning(&self) -> bool {
        self.running.is_some()
    }

    /// What the frame stamped `now` shows. Call it once per frame, with
    /// timestamps that do not go back. A Program change made while a
    /// transition draws ends that transition at once and starts the new
    /// one from the scene it was going to, which is the new change's
    /// outgoing Program; the views draw the sources of a motion from where
    /// they were (ADR-0463), so a motion that ends another has no delay. A collection switch ends it too, on the new active
    /// scene: its scenes are gone, whatever now has their numbers.
    pub fn frame(&mut self, studio: &StudioService, now: Timestamp) -> ProgramFrame {
        let revision = studio.revision();
        if revision != self.polled {
            self.polled = revision;
            self.take_changes(studio, now);
        }
        if let Some(running) = self.running {
            if finished(running.transition, running.start, now) {
                self.running = None;
            } else {
                return ProgramFrame::Transition {
                    from: running.from,
                    to: running.to,
                    transition: running.transition,
                    start: running.start,
                };
            }
        }
        self.on_air.map_or(ProgramFrame::Empty, ProgramFrame::Scene)
    }

    /// Read the service after its revision moved: start the transition of
    /// a new Program change, or follow the Program if it moved without
    /// one this track saw.
    fn take_changes(&mut self, studio: &StudioService, now: Timestamp) {
        let opened = studio.opened();
        if opened != self.opened {
            self.opened = opened;
            self.running = None;
        }
        let program = studio.program(self.canvas);
        let last = studio
            .last_change(self.canvas)
            .filter(|last| last.revision > self.taken);
        if let Some(last) = last {
            self.taken = last.revision;
            let change = last.change;
            let before = self.running.take();
            let moving = before.is_some_and(|running| {
                running.transition.kind() == TransitionKind::Motion
                    && !finished(running.transition, running.start, now)
            });
            self.on_air = change.to;
            if let (Some(from), Some(to)) = (change.from, change.to) {
                let drawn = from != to
                    && change.transition.kind() != TransitionKind::Cut
                    && change.transition.duration_ms() > 0;
                if drawn {
                    self.running = Some(Running {
                        from,
                        to,
                        transition: if moving {
                            change.transition.at_once()
                        } else {
                            change.transition
                        },
                        start: now,
                    });
                }
            }
        }
        // Several changes between two frames: the last one is drawn, and
        // the Program is always the service's.
        if self.on_air != program {
            self.running = None;
            self.on_air = program;
        }
    }
}

/// Whether a `transition` that started on the frame stamped `start` is
/// complete on the frame stamped `now`: the media time between them has
/// reached its duration. This is the exact integer test the compositor's
/// `Transition::progress` uses to reach 1, so the two agree to the frame
/// for any two time bases. A time base of zero ends it.
fn finished(transition: Transition, start: Timestamp, now: Timestamp) -> bool {
    if start.time_base_hz == 0 || now.time_base_hz == 0 {
        return true;
    }
    let duration_nanos = i128::from(transition.total_ms()) * 1_000_000;
    if transition.kind() == TransitionKind::Cut || duration_nanos == 0 {
        return true;
    }
    let now_hz = i128::from(now.time_base_hz);
    let start_hz = i128::from(start.time_base_hz);
    let elapsed = i128::from(now.ticks) * start_hz - i128::from(start.ticks) * now_hz;
    if elapsed <= 0 {
        return false;
    }
    elapsed.saturating_mul(1_000_000_000) >= (now_hz * start_hz).saturating_mul(duration_nanos)
}

/// The milliseconds from the frame stamped `start` to the one stamped
/// `now`, none when it is not after it; `None` for a time base of zero.
#[allow(clippy::cast_precision_loss)] // a transition is far under 2^52 ns
pub(super) fn elapsed_ms(start: Timestamp, now: Timestamp) -> Option<f64> {
    if start.time_base_hz == 0 || now.time_base_hz == 0 {
        return None;
    }
    let now_hz = i128::from(now.time_base_hz);
    let start_hz = i128::from(start.time_base_hz);
    let elapsed = i128::from(now.ticks) * start_hz - i128::from(start.ticks) * now_hz;
    let nanos = elapsed.max(0).saturating_mul(1_000_000_000) / (now_hz * start_hz);
    Some(nanos as f64 / 1e6)
}

#[cfg(test)]
mod tests;
