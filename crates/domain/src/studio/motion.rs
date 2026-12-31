//! How the Motion transition moves the sources from one scene to the next
//! (ADR-0463).
//!
//! [`Motion`] is part of a [`Transition`](super::Transition), which is
//! copied and compared: every number is a whole one, the points of a curve
//! in thousandths and the times in milliseconds. What it moves is computed
//! by [`between`](crate::scene::between).

use super::StudioError;

/// How far a source is along its way when a share of the time has passed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Easing {
    /// The same speed all along.
    Linear,
    /// Starts slowly.
    In,
    /// Ends slowly.
    Out,
    /// Starts and ends slowly.
    #[default]
    InOut,
    /// A curve set by the user.
    Curve(Bezier),
}

impl Easing {
    /// How far along at `time`, both from 0 to 1. The ends are exact; a
    /// [curve](Self::Curve) may go under 0 or past 1 on its way.
    #[must_use]
    pub fn at(self, time: f64) -> f64 {
        if time.is_nan() || time <= 0.0 {
            return 0.0;
        }
        if time >= 1.0 {
            return 1.0;
        }
        let left = 1.0 - time;
        match self {
            Self::Linear => time,
            Self::In => time * time * time,
            Self::Out => 1.0 - left * left * left,
            Self::InOut if time < 0.5 => 4.0 * time * time * time,
            Self::InOut => 1.0 - 4.0 * left * left * left,
            Self::Curve(curve) => curve.at(time),
        }
    }
}

/// A cubic Bezier curve from (0, 0) to (1, 1), by its two other points, in
/// thousandths. Across is the time, up is how far the source is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Bezier {
    points: [i16; 4],
}

impl Bezier {
    /// The least and the most a point is across: time never goes back.
    pub const ACROSS: (i16, i16) = (0, 1000);
    /// The least and the most a point is up.
    pub const UP: (i16, i16) = (-1000, 2000);
    /// The curve offered first: a slow start and a slower end.
    pub const DEFAULT: Self = Self {
        points: [400, 0, 200, 1000],
    };
    /// A curve that goes a little too far and comes back.
    pub const PAST_THE_END: Self = Self {
        points: [300, 1400, 600, 1000],
    };

    /// The curve through the points (`x1`, `y1`) and (`x2`, `y2`), in
    /// thousandths, refused outside [`ACROSS`](Self::ACROSS) and
    /// [`UP`](Self::UP).
    pub fn new(points: [i16; 4]) -> Result<Self, StudioError> {
        let [x1, y1, x2, y2] = points;
        let within = |value: i16, (least, most): (i16, i16)| (least..=most).contains(&value);
        if [x1, x2].iter().all(|x| within(*x, Self::ACROSS))
            && [y1, y2].iter().all(|y| within(*y, Self::UP))
        {
            Ok(Self { points })
        } else {
            Err(StudioError::MotionCurve)
        }
    }

    /// `[x1, y1, x2, y2]`, in thousandths.
    #[must_use]
    pub const fn points(self) -> [i16; 4] {
        self.points
    }

    /// The height of the curve at `time` across, strictly from 0 to 1.
    fn at(self, time: f64) -> f64 {
        let [x1, y1, x2, y2] = self.points.map(|point| f64::from(point) / 1000.0);
        let along = |one: f64, two: f64, at: f64| {
            let left = 1.0 - at;
            3.0 * left * left * at * one + 3.0 * left * at * at * two + at * at * at
        };
        // Across never goes back, so halving finds the place; 40 times is
        // far below what a pixel shows.
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..40 {
            let middle = f64::midpoint(low, high);
            if along(x1, x2, middle) < time {
                low = middle;
            } else {
                high = middle;
            }
        }
        along(y1, y2, f64::midpoint(low, high))
    }
}

/// Which way a source turns to its new angle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Turn {
    /// The shorter way; clockwise for a half turn.
    #[default]
    Shortest,
    /// Always clockwise.
    Clockwise,
    /// Always counterclockwise.
    Counterclockwise,
}

impl Turn {
    /// Every way.
    pub const ALL: [Self; 3] = [Self::Shortest, Self::Clockwise, Self::Counterclockwise];

    /// The degrees to turn, clockwise, from the angle `from` to `to`. A
    /// source that keeps its angle does not turn.
    #[must_use]
    pub fn degrees(self, from: f64, to: f64) -> f64 {
        /// Rounding of the angles read from a map.
        const SLACK: f64 = 1e-6;
        let clockwise = (to - from).rem_euclid(360.0);
        if clockwise < SLACK || clockwise > 360.0 - SLACK {
            return 0.0;
        }
        match self {
            Self::Shortest if clockwise > 180.0 + SLACK => clockwise - 360.0,
            Self::Shortest | Self::Clockwise => clockwise,
            Self::Counterclockwise => clockwise - 360.0,
        }
    }
}

/// A side of the canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Side {
    /// The left side.
    #[default]
    Left,
    /// The right side.
    Right,
    /// The top.
    Top,
    /// The bottom.
    Bottom,
}

/// How a source that only one of the two scenes shows comes or goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Passage {
    /// In place, by its opacity.
    #[default]
    Fade,
    /// From past that side of the canvas, or to past it.
    Slide(Side),
    /// In place, by its size, from nothing or to nothing.
    Scale,
}

impl Passage {
    /// Every way, in the order the settings offer them.
    pub const ALL: [Self; 6] = [
        Self::Fade,
        Self::Slide(Side::Left),
        Self::Slide(Side::Right),
        Self::Slide(Side::Top),
        Self::Slide(Side::Bottom),
        Self::Scale,
    ];
}

/// How the sources of two scenes move. See the module documentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Motion {
    /// The speed along the way.
    pub easing: Easing,
    /// Which way a source turns.
    pub turn: Turn,
    /// How the sources of the new scene alone come.
    pub enter: Passage,
    /// How the sources of the former scene alone go.
    pub leave: Passage,
    /// How long nothing moves first, in milliseconds.
    pub delay_ms: u32,
}

impl Motion {
    /// The longest delay, in milliseconds.
    pub const MAX_DELAY_MS: u32 = 10_000;
}

/// A motion ready to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MotionPreset {
    /// A slow start and a slow end; the rest fades.
    Smooth,
    /// Short, ending slowly.
    Quick,
    /// A little too far, then back; the rest grows and shrinks.
    Spring,
    /// The new sources push from the right, the former go to the left.
    Push,
}

impl MotionPreset {
    /// Every preset, in the order the settings offer them.
    pub const ALL: [Self; 4] = [Self::Smooth, Self::Quick, Self::Spring, Self::Push];

    /// Its length in milliseconds and its motion.
    #[must_use]
    pub fn settings(self) -> (u32, Motion) {
        let plain = Motion::default();
        match self {
            Self::Smooth => (600, plain),
            Self::Quick => (
                300,
                Motion {
                    easing: Easing::Out,
                    ..plain
                },
            ),
            Self::Spring => (
                700,
                Motion {
                    easing: Easing::Curve(Bezier::PAST_THE_END),
                    enter: Passage::Scale,
                    leave: Passage::Scale,
                    ..plain
                },
            ),
            Self::Push => (
                600,
                Motion {
                    enter: Passage::Slide(Side::Right),
                    leave: Passage::Slide(Side::Left),
                    ..plain
                },
            ),
        }
    }
}

#[cfg(test)]
mod tests;
