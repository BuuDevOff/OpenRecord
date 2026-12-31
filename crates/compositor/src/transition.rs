//! Transitions between two scenes of one canvas: cut, fade, wipe and
//! stinger.
//!
//! A transition mixes the outgoing scene's canvas `a` with the incoming
//! scene's canvas `b`, pixel by pixel, with a weight `w` of the incoming:
//!
//! ```text
//! out = a · (1 − w) + b · w
//! ```
//!
//! on the premultiplied `f32` canvases, before the quantization to 8 bits,
//! so a weight of 0 or 1 gives exactly the frame of one scene.
//!
//! - **Cut**: `w = 1` from the first frame; it has no duration.
//! - **Fade** (cross-dissolve): `w = progress` on every pixel.
//! - **Wipe**: an edge crosses the canvas in [`WipeDirection`], revealing
//!   the incoming scene behind it. With a soft edge, `w` ramps from 1 to 0
//!   over a band whose width is a fraction of the canvas along the wipe.
//! - **Stinger**: no mix; frames with alpha play over the outgoing scene,
//!   then over the incoming one from the cut point on. Its frames are a
//!   [`Stinger`](crate::Stinger), drawn by
//!   [`CpuSceneCompositor::compose_stinger`](crate::CpuSceneCompositor::compose_stinger)
//!   (ADR-0141); [`MixParams`] refuses it.
//!
//! Progress comes from media time ([`Transition::progress`]): the frame's
//! presentation timestamp against the transition's start, never the wall
//! clock, so a recording shows every step on the frame it belongs to.
//!
//! [`MixParams`] are the numbers a pixel's weight is computed from; they
//! are derived once per frame in `f32`, so a GPU pass given the same
//! values computes the same weights as the CPU reference
//! ([`CpuSceneCompositor::compose_transition`](crate::CpuSceneCompositor::compose_transition)).

use std::time::Duration;

use openrecord_application::ports::compositor::CompositorError;
use openrecord_media_core::Timestamp;

/// Direction the edge of a wipe travels across the canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WipeDirection {
    /// From the right side to the left: the incoming scene appears on the
    /// right first.
    Left,
    /// From the left side to the right: the incoming scene appears on the
    /// left first.
    Right,
    /// From the bottom to the top: the incoming scene appears at the
    /// bottom first.
    Up,
    /// From the top to the bottom: the incoming scene appears at the top
    /// first.
    Down,
}

/// How the incoming scene replaces the outgoing one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TransitionKind {
    /// The incoming scene, at once.
    Cut,
    /// Cross-dissolve: the incoming scene's weight grows evenly.
    Fade,
    /// An edge crossing the canvas.
    Wipe {
        /// Where the edge travels.
        direction: WipeDirection,
        /// Width of the soft edge as a fraction of the canvas along the
        /// wipe, 0 (a hard edge) to 1.
        softness: f32,
    },
    /// Frames with alpha over the switch, cutting to the incoming scene
    /// at `cut_point` from the start. The frames are a
    /// [`Stinger`](crate::Stinger), which has its own cut point; this one
    /// is the domain's (ADR-0141).
    Stinger {
        /// When the incoming scene replaces the outgoing one.
        cut_point: Duration,
    },
}

/// A transition kind and its duration in media time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transition {
    /// What the transition looks like.
    pub kind: TransitionKind,
    /// How long it lasts. Ignored by a cut; a zero duration ends any
    /// transition on its first frame.
    pub duration: Duration,
}

impl Transition {
    /// A cut.
    #[must_use]
    pub const fn cut() -> Self {
        Self {
            kind: TransitionKind::Cut,
            duration: Duration::ZERO,
        }
    }

    /// A fade lasting `duration`.
    #[must_use]
    pub const fn fade(duration: Duration) -> Self {
        Self {
            kind: TransitionKind::Fade,
            duration,
        }
    }

    /// A wipe toward `direction` with a soft edge of `softness` (0 to 1),
    /// lasting `duration`.
    #[must_use]
    pub const fn wipe(direction: WipeDirection, softness: f32, duration: Duration) -> Self {
        Self {
            kind: TransitionKind::Wipe {
                direction,
                softness,
            },
            duration,
        }
    }

    /// A stinger lasting `duration` that cuts at `cut_point`.
    #[must_use]
    pub const fn stinger(duration: Duration, cut_point: Duration) -> Self {
        Self {
            kind: TransitionKind::Stinger { cut_point },
            duration,
        }
    }

    /// Progress, 0 to 1, of the frame stamped `now` in a transition that
    /// started on the frame stamped `start`: the media time between them
    /// over the duration, computed exactly from the ticks, then clamped.
    /// A cut, or a zero duration, is complete at once.
    ///
    /// For example, a 500 ms fade starting at frame 0 of a 60 fps canvas
    /// is at 0.5 on frame 15 and complete from frame 30 on.
    pub fn progress(&self, start: Timestamp, now: Timestamp) -> Result<f32, CompositorError> {
        if start.time_base_hz == 0 || now.time_base_hz == 0 {
            return Err(CompositorError::InvalidFrame(format!(
                "a transition needs time bases above zero, not {start} and {now}"
            )));
        }
        let duration_nanos = self.duration.as_nanos();
        if self.kind == TransitionKind::Cut || duration_nanos == 0 {
            return Ok(1.0);
        }
        // elapsed = now.ticks / now.hz − start.ticks / start.hz seconds,
        // over duration_nanos / 1e9 seconds, as one ratio of integers.
        // Ticks are i64 and time bases u32, so `elapsed · 1e9` stays below
        // 2^126; the denominator saturates only for durations of thousands
        // of years, which can only make the progress smaller.
        let now_hz = i128::from(now.time_base_hz);
        let start_hz = i128::from(start.time_base_hz);
        let elapsed = i128::from(now.ticks) * start_hz - i128::from(start.ticks) * now_hz;
        if elapsed <= 0 {
            return Ok(0.0);
        }
        let numerator = elapsed.saturating_mul(1_000_000_000);
        let denominator =
            (now_hz * start_hz).saturating_mul(i128::try_from(duration_nanos).unwrap_or(i128::MAX));
        if numerator >= denominator {
            return Ok(1.0);
        }
        // A ratio in (0, 1): the f64 quotient is correctly rounded, and
        // halves, quarters and the like are exact.
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
        let progress = (numerator as f64 / denominator as f64) as f32;
        Ok(progress)
    }
}

impl From<openrecord_domain::studio::WipeDirection> for WipeDirection {
    fn from(studio: openrecord_domain::studio::WipeDirection) -> Self {
        use openrecord_domain::studio::WipeDirection as Studio;
        match studio {
            Studio::Left => Self::Left,
            Studio::Right => Self::Right,
            Studio::Up => Self::Up,
            Studio::Down => Self::Down,
        }
    }
}

/// The soft edge of a studio mode wipe, as a fraction of the canvas along
/// the wipe, which the studio model does not carry yet.
pub const STUDIO_WIPE_SOFTNESS: f32 = 0.1;

/// The transition a studio mode Program change asks for (ADR-0078), as
/// this compositor draws it: the same kind and duration; a wipe keeps its
/// direction, with a soft edge of [`STUDIO_WIPE_SOFTNESS`]; a stinger
/// keeps its cut point, and its frames are drawn with a
/// [`Stinger`](crate::Stinger).
impl From<openrecord_domain::studio::Transition> for Transition {
    fn from(studio: openrecord_domain::studio::Transition) -> Self {
        use openrecord_domain::studio::TransitionKind as Studio;
        match studio.kind() {
            // The sources of a motion move in one scene (ADR-0463): there is
            // nothing to mix.
            Studio::Cut | Studio::Motion => Self::cut(),
            Studio::Fade => Self::fade(studio.duration()),
            Studio::Wipe => Self::wipe(
                studio.wipe_direction().unwrap_or_default().into(),
                STUDIO_WIPE_SOFTNESS,
                studio.duration(),
            ),
            Studio::Stinger => {
                Self::stinger(studio.duration(), studio.cut_point().unwrap_or_default())
            }
        }
    }
}

/// The weight of the incoming scene at each pixel of one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum MixParams {
    /// The same weight everywhere: a cut or a fade.
    Uniform(f32),
    /// A wipe. The pixel's distance `s` along the wipe is its center's
    /// coordinate on `axis` (0 for x, 1 for y), measured from the far side
    /// (`extent − coordinate`) when `reversed`. The weight is
    /// `clamp((front − s) · inverse_band, 0, 1)`, or for a hard edge
    /// (`inverse_band == 0`) 1 where `s < front` and 0 elsewhere.
    Wipe {
        axis: usize,
        reversed: bool,
        extent: f32,
        front: f32,
        inverse_band: f32,
    },
}

impl MixParams {
    /// The weights of `kind` at `progress` on a `canvas` of width and
    /// height in pixels, or the reason they cannot be computed.
    pub(crate) fn new(
        kind: TransitionKind,
        progress: f32,
        (width, height): (u32, u32),
    ) -> Result<Self, CompositorError> {
        if !(0.0..=1.0).contains(&progress) {
            return Err(CompositorError::Unsupported(format!(
                "transition progress {progress} is outside 0 to 1"
            )));
        }
        let (direction, softness) = match kind {
            TransitionKind::Cut => return Ok(Self::Uniform(1.0)),
            TransitionKind::Fade => return Ok(Self::Uniform(progress)),
            TransitionKind::Wipe {
                direction,
                softness,
            } => (direction, softness),
            TransitionKind::Stinger { .. } => {
                return Err(CompositorError::Unsupported(
                    "a stinger is drawn over one scene with its frames, not mixed".into(),
                ))
            }
        };
        if !(0.0..=1.0).contains(&softness) {
            return Err(CompositorError::Unsupported(format!(
                "wipe softness {softness} is outside 0 to 1"
            )));
        }
        let (axis, reversed) = match direction {
            WipeDirection::Right => (0, false),
            WipeDirection::Left => (0, true),
            WipeDirection::Down => (1, false),
            WipeDirection::Up => (1, true),
        };
        let extent = as_f32(if axis == 0 { width } else { height });
        let band = softness * extent;
        // The front runs from 0 to past the far side by the band, so the
        // first frame is all outgoing and the last all incoming.
        let front = progress * (extent + band);
        let inverse_band = if band > 0.0 { 1.0 / band } else { 0.0 };
        Ok(Self::Wipe {
            axis,
            reversed,
            extent,
            front,
            inverse_band,
        })
    }

    /// The weight everywhere, when it does not depend on the pixel.
    pub(crate) fn uniform(&self) -> Option<f32> {
        match *self {
            Self::Uniform(weight) => Some(weight),
            Self::Wipe { .. } => None,
        }
    }

    /// The incoming scene's weight at the pixel whose center is
    /// `position` (canvas pixels, as `SV_Position` reports it).
    pub(crate) fn weight(&self, position: [f32; 2]) -> f32 {
        match *self {
            Self::Uniform(weight) => weight,
            Self::Wipe {
                axis,
                reversed,
                extent,
                front,
                inverse_band,
            } => {
                let s = if reversed {
                    extent - position[axis]
                } else {
                    position[axis]
                };
                // A hard edge is spelled out: `inverse_band` is 0 for it.
                #[allow(clippy::float_cmp)]
                let hard = inverse_band == 0.0;
                if hard {
                    if s < front {
                        1.0
                    } else {
                        0.0
                    }
                } else {
                    ((front - s) * inverse_band).clamp(0.0, 1.0)
                }
            }
        }
    }
}

/// `a · (1 − weight) + b · weight`, channel by channel.
pub(crate) fn mix(a: [f32; 4], b: [f32; 4], weight: f32) -> [f32; 4] {
    let keep = 1.0 - weight;
    std::array::from_fn(|channel| a[channel] * keep + b[channel] * weight)
}

/// `value` as `f32`, exact below 2^24 (canvases are far smaller).
#[allow(clippy::cast_precision_loss)]
fn as_f32(value: u32) -> f32 {
    value as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    const FPS_60: u32 = 60;

    fn frame(index: i64) -> Timestamp {
        Timestamp::new(index, FPS_60)
    }

    #[test]
    fn a_studio_transition_keeps_its_kind_and_duration() {
        use openrecord_domain::studio::Transition as Studio;
        assert_eq!(Transition::from(Studio::CUT), Transition::cut());
        assert_eq!(
            Transition::from(Studio::fade(300).unwrap()),
            Transition::fade(Duration::from_millis(300))
        );
        assert_eq!(
            Transition::from(Studio::wipe(1_500).unwrap()),
            Transition::wipe(
                WipeDirection::Left,
                STUDIO_WIPE_SOFTNESS,
                Duration::from_millis(1_500)
            )
        );
        assert_eq!(
            Transition::from(Studio::stinger(1_000, 350).unwrap()),
            Transition::stinger(Duration::from_secs(1), Duration::from_millis(350))
        );
    }

    #[test]
    fn progress_follows_media_time_frame_by_frame() {
        let fade = Transition::fade(Duration::from_millis(500));
        let start = frame(120);
        assert_eq!(fade.progress(start, frame(120)).unwrap(), 0.0);
        assert_eq!(fade.progress(start, frame(135)).unwrap(), 0.5);
        assert_eq!(fade.progress(start, frame(150)).unwrap(), 1.0);
        assert_eq!(fade.progress(start, frame(151)).unwrap(), 1.0);
        assert_eq!(fade.progress(start, frame(100)).unwrap(), 0.0, "before");
        // Every frame advances by exactly one thirtieth.
        for step in 0..=30 {
            let expected = f64::from(step) / 30.0;
            let got = fade.progress(start, frame(120 + i64::from(step))).unwrap();
            assert!((f64::from(got) - expected).abs() < 1e-7, "frame {step}");
        }
    }

    #[test]
    fn progress_compares_timestamps_of_different_time_bases() {
        let wipe = Transition::wipe(WipeDirection::Left, 0.0, Duration::from_secs(1));
        // 30 at 60 Hz is 0.5 s; 1.25 s in 90 kHz ticks is 0.75 s later.
        let start = Timestamp::new(30, 60);
        let now = Timestamp::new(112_500, 90_000);
        assert_eq!(wipe.progress(start, now).unwrap(), 0.75);
        assert_eq!(
            wipe.progress(Timestamp::from_nanos(0), Timestamp::new(1, 4))
                .unwrap(),
            0.25
        );
    }

    #[test]
    fn a_cut_or_a_zero_duration_is_complete_at_once() {
        assert_eq!(Transition::cut().progress(frame(5), frame(5)).unwrap(), 1.0);
        let cut = Transition {
            kind: TransitionKind::Cut,
            duration: Duration::from_secs(2),
        };
        assert_eq!(cut.progress(frame(5), frame(5)).unwrap(), 1.0);
        let instant = Transition::fade(Duration::ZERO);
        assert_eq!(instant.progress(frame(5), frame(5)).unwrap(), 1.0);
    }

    #[test]
    fn a_zero_time_base_is_rejected() {
        let fade = Transition::fade(Duration::from_secs(1));
        assert!(fade.progress(Timestamp::new(0, 0), frame(1)).is_err());
        assert!(fade.progress(frame(0), Timestamp::new(1, 0)).is_err());
    }

    #[test]
    fn a_hard_wipe_moves_its_edge_by_whole_pixels() {
        let right = TransitionKind::Wipe {
            direction: WipeDirection::Right,
            softness: 0.0,
        };
        let params = MixParams::new(right, 0.5, (8, 4)).unwrap();
        let weights: Vec<f32> = (0..8)
            .map(|x| params.weight([as_f32(x) + 0.5, 0.5]))
            .collect();
        assert_eq!(weights, [1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
        let up = TransitionKind::Wipe {
            direction: WipeDirection::Up,
            softness: 0.0,
        };
        let params = MixParams::new(up, 0.25, (8, 4)).unwrap();
        let weights: Vec<f32> = (0..4)
            .map(|y| params.weight([0.5, as_f32(y) + 0.5]))
            .collect();
        assert_eq!(weights, [0.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn a_soft_wipe_ramps_across_its_band() {
        let soft = TransitionKind::Wipe {
            direction: WipeDirection::Down,
            softness: 0.25,
        };
        // Height 16: a band of 4, the front at 0.5 · 20 = 10.
        let params = MixParams::new(soft, 0.5, (2, 16)).unwrap();
        let weight = |y: u32| params.weight([0.5, as_f32(y) + 0.5]);
        assert_eq!(weight(5), 1.0);
        assert_eq!(weight(6), 0.875);
        assert_eq!(weight(7), 0.625);
        assert_eq!(weight(8), 0.375);
        assert_eq!(weight(9), 0.125);
        assert_eq!(weight(10), 0.0);
    }

    #[test]
    fn out_of_range_progress_and_softness_are_rejected() {
        assert!(MixParams::new(TransitionKind::Fade, 1.5, (2, 2)).is_err());
        assert!(MixParams::new(TransitionKind::Fade, f32::NAN, (2, 2)).is_err());
        let wipe = |softness| TransitionKind::Wipe {
            direction: WipeDirection::Left,
            softness,
        };
        assert!(MixParams::new(wipe(-0.1), 0.5, (2, 2)).is_err());
        assert!(MixParams::new(wipe(f32::NAN), 0.5, (2, 2)).is_err());
        assert!(MixParams::new(wipe(1.0), 0.5, (2, 2)).is_ok());
        let stinger = TransitionKind::Stinger {
            cut_point: Duration::ZERO,
        };
        assert!(MixParams::new(stinger, 0.5, (2, 2)).is_err());
    }

    #[test]
    fn a_stinger_progresses_over_its_length() {
        let stinger = Transition::stinger(Duration::from_millis(500), Duration::from_millis(200));
        assert_eq!(stinger.progress(frame(0), frame(15)).unwrap(), 0.5);
        assert_eq!(stinger.progress(frame(0), frame(30)).unwrap(), 1.0);
    }

    #[test]
    fn mixing_at_zero_and_one_gives_each_side_exactly() {
        let a = [12.25, 200.0, 0.5, 1.0];
        let b = [255.0, 0.0, 77.75, 1.0];
        assert_eq!(mix(a, b, 0.0), a);
        assert_eq!(mix(a, b, 1.0), b);
        assert_eq!(mix(a, b, 0.5), [133.625, 100.0, 39.125, 1.0]);
    }
}
