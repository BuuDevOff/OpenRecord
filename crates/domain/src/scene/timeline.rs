//! The small timeline of an item: places it goes through, then its own
//! (ADR-0463).
//!
//! A [`Timeline`] has [`Keyframe`]s in the order of their times. While it
//! plays, the item goes from one to the next: its position, its angle, its
//! size and its opacity. At the end it is back at its own place, the one it
//! has in the scene, and stays there: what is edited on the stage is always
//! the item at rest, and nothing jumps when the timeline ends. It starts at
//! its first key when that one is at the start, and at its own place
//! otherwise.
//!
//! A key is told from the item's own place: so many pixels of its parent
//! away, turned by so much, at such a share of its size and of its opacity.
//! Moving the item, or giving it to the other canvas, takes its timeline with
//! it. From 0 to 360 degrees it makes a whole turn.

use std::fmt;

use crate::studio::Easing;

use super::item::{ItemContent, SceneItem};
use super::limits::{MAX_KEYFRAMES, MAX_POSITION, MAX_ROTATION_DEG, TIMELINE_MS};
use super::transform::{Transform, Vec2};

/// A place of an item at a time, told from its own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Keyframe {
    /// When it is there, in milliseconds from the start.
    pub at_ms: u32,
    /// How far from its own place, in the parent's pixels.
    pub offset: Vec2,
    /// Degrees turned from its own angle, clockwise.
    pub turn_deg: f32,
    /// Its size as a share of its own, 0 to [`Keyframe::MAX_SIZE`].
    pub size: f32,
    /// How much of it shows, as a share of its own opacity, 0 to 1; 1 for a
    /// group or a nested scene.
    pub opacity: f32,
}

impl Keyframe {
    /// The largest size: ten times the item's own.
    pub const MAX_SIZE: f32 = 10.0;

    /// The item's own place, at `at_ms`.
    #[must_use]
    pub const fn at_rest(at_ms: u32) -> Self {
        Self {
            at_ms,
            offset: Vec2::ZERO,
            turn_deg: 0.0,
            size: 1.0,
            opacity: 1.0,
        }
    }

    /// `at` of the way from this one to `next`, 0 to 1 or a little more for a
    /// curve that goes too far.
    #[allow(clippy::cast_possible_truncation)] // stored as f32
    fn toward(&self, next: &Self, at: f64) -> Self {
        let mix =
            |from: f32, to: f32| (f64::from(from) + (f64::from(to) - f64::from(from)) * at) as f32;
        Self {
            at_ms: self.at_ms,
            offset: Vec2::new(
                mix(self.offset.x, next.offset.x),
                mix(self.offset.y, next.offset.y),
            ),
            turn_deg: mix(self.turn_deg, next.turn_deg),
            size: mix(self.size, next.size).max(0.0),
            opacity: mix(self.opacity, next.opacity).clamp(0.0, 1.0),
        }
    }
}

/// The timeline of an item. See the module documentation.
#[derive(Debug, Clone, PartialEq)]
pub struct Timeline {
    /// The keys, in the order of their times, no two at the same one.
    pub keys: Vec<Keyframe>,
    /// How long it lasts, in milliseconds: past the last key.
    pub length_ms: u32,
    /// The speed from each place to the next.
    pub easing: Easing,
    /// Whether it plays when its scene starts to show.
    pub on_start: bool,
    /// Whether it starts again at its end.
    pub repeats: bool,
}

impl Timeline {
    /// A second long, without a key, playing when the scene starts.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            keys: Vec::new(),
            length_ms: 1000,
            easing: Easing::InOut,
            on_start: true,
            repeats: false,
        }
    }

    /// Whether something moves `elapsed_ms` after the start.
    #[must_use]
    pub fn plays_at(&self, elapsed_ms: f64) -> bool {
        !self.keys.is_empty()
            && elapsed_ms >= 0.0
            && (self.repeats || elapsed_ms < f64::from(self.length_ms))
    }

    /// Where the item is `elapsed_ms` after the start; `None` when it is at
    /// rest.
    #[must_use]
    pub fn at(&self, elapsed_ms: f64) -> Option<Keyframe> {
        if !self.plays_at(elapsed_ms) {
            return None;
        }
        let length = f64::from(self.length_ms.max(1));
        let now = if self.repeats {
            elapsed_ms.rem_euclid(length)
        } else {
            elapsed_ms
        };
        let (start, end) = (Keyframe::at_rest(0), Keyframe::at_rest(self.length_ms));
        let after = self
            .keys
            .iter()
            .position(|key| f64::from(key.at_ms) > now)
            .unwrap_or(self.keys.len());
        let from = after.checked_sub(1).map_or(&start, |last| &self.keys[last]);
        let to = self.keys.get(after).unwrap_or(&end);
        let span = f64::from(to.at_ms.saturating_sub(from.at_ms).max(1));
        let share = (now - f64::from(from.at_ms)) / span;
        Some(from.toward(to, self.easing.at(share)))
    }

    /// Put `key` in its place, instead of the one at the same time.
    /// Returns its index.
    pub fn insert(&mut self, key: Keyframe) -> usize {
        match self.keys.binary_search_by_key(&key.at_ms, |key| key.at_ms) {
            Ok(index) => {
                self.keys[index] = key;
                index
            }
            Err(index) => {
                self.keys.insert(index, key);
                index
            }
        }
    }
}

impl Default for Timeline {
    fn default() -> Self {
        Self::new()
    }
}

impl SceneItem {
    /// The item `elapsed_ms` after its timeline started; `None` when it is at
    /// rest, or has none.
    pub(super) fn played(&self, elapsed_ms: f64) -> Option<Self> {
        let place = self.timeline.as_ref()?.at(elapsed_ms)?;
        let mut moved = self.clone();
        moved.transform.position.x += place.offset.x;
        moved.transform.position.y += place.offset.y;
        moved.transform.rotation_deg += place.turn_deg;
        let sized = |size: Vec2| Vec2::new(size.x * place.size, size.y * place.size);
        moved.transform.scale = sized(moved.transform.scale);
        if let Some(bounds) = &mut moved.transform.bounds {
            bounds.size = sized(bounds.size);
        }
        moved.opacity *= place.opacity;
        Some(moved)
    }

    /// The item with its transform as `map` makes it, for another parent; its
    /// timeline goes the same way there. `None` when `map` gives none.
    #[must_use]
    pub fn moved_by(&self, map: impl Fn(&Transform) -> Option<Transform>) -> Option<Self> {
        let transform = map(&self.transform)?;
        let mut moved = Self {
            transform,
            ..self.clone()
        };
        let keys = moved.timeline.iter_mut().flat_map(|line| &mut line.keys);
        for key in keys {
            let mut there = self.transform;
            there.position.x += key.offset.x;
            there.position.y += key.offset.y;
            let there = map(&there)?;
            key.offset = Vec2::new(
                there.position.x - transform.position.x,
                there.position.y - transform.position.y,
            );
            // A mirrored parent turns it the other way.
            let mut turned = self.transform;
            turned.rotation_deg += 90.0;
            let turned = map(&turned)?.rotation_deg - transform.rotation_deg;
            if turned.rem_euclid(360.0) > 180.0 {
                key.turn_deg = -key.turn_deg;
            }
        }
        Some(moved)
    }
}

/// Why a timeline was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimelineProblem {
    /// More than [`MAX_KEYFRAMES`] keys.
    TooManyKeys,
    /// It does not last as long as [`TIMELINE_MS`] says.
    Length,
    /// A key is not after the one before it, or not before the end.
    Order,
    /// A number is out of its range, or not a number.
    Value,
    /// A key of a group or a nested scene is not opaque.
    NotASource,
}

impl fmt::Display for TimelineProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooManyKeys => "an animation has more than 64 keys",
            Self::Length => "an animation does not last between 100 milliseconds and 10 minutes",
            Self::Order => "the keys of an animation are not in order before its end",
            Self::Value => "a value of an animation is out of its range",
            Self::NotASource => "only an item showing a source has keys that are not opaque",
        })
    }
}

/// Check `timeline`, of an item that shows `content`.
pub(super) fn check(timeline: &Timeline, content: &ItemContent) -> Result<(), TimelineProblem> {
    if timeline.keys.len() > MAX_KEYFRAMES {
        return Err(TimelineProblem::TooManyKeys);
    }
    if !TIMELINE_MS.contains(&timeline.length_ms) {
        return Err(TimelineProblem::Length);
    }
    let in_order = timeline
        .keys
        .windows(2)
        .all(|pair| pair[0].at_ms < pair[1].at_ms);
    let last = timeline.keys.last();
    if !in_order || last.is_some_and(|key| key.at_ms >= timeline.length_ms) {
        return Err(TimelineProblem::Order);
    }
    for key in &timeline.keys {
        let within = |value: f32, most: f32| value.abs() <= most;
        // Not a number is within nothing.
        if !(within(key.offset.x, MAX_POSITION)
            && within(key.offset.y, MAX_POSITION)
            && within(key.turn_deg, MAX_ROTATION_DEG)
            && (0.0..=Keyframe::MAX_SIZE).contains(&key.size)
            && (0.0..=1.0).contains(&key.opacity))
        {
            return Err(TimelineProblem::Value);
        }
        if key.opacity < 1.0 && !matches!(content, ItemContent::Source(_)) {
            return Err(TimelineProblem::NotASource);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
