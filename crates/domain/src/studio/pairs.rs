//! Transitions of their own for two given scenes (ADR-0463).

use crate::ids::SceneId;

use super::{ProgramChange, StudioCanvas, StudioError, Transition, TransitionKind};

/// The transition of one canvas from one scene to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PairTransition {
    /// The canvas.
    pub canvas: StudioCanvas,
    /// The scene left.
    pub from: SceneId,
    /// The scene shown.
    pub to: SceneId,
    /// How, instead of the canvas's transition. Never a stinger, whose
    /// images are chosen for a canvas.
    pub transition: Transition,
}

impl PairTransition {
    fn is_for(&self, canvas: StudioCanvas, from: SceneId, to: SceneId) -> bool {
        (self.canvas, self.from, self.to) == (canvas, from, to)
    }
}

/// The transitions of the pairs of scenes of one collection, in the order
/// they were set.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PairTransitions {
    pairs: Vec<PairTransition>,
}

impl PairTransitions {
    /// The most pairs of one collection.
    pub const MAX: usize = 500;

    /// The most pairs of all the collections together: those that are kept
    /// between runs.
    pub const MAX_IN_ALL: usize = 5000;

    /// The transition of `canvas` from `from` to `to`, if it has its own.
    /// The way back is another pair.
    #[must_use]
    pub fn get(&self, canvas: StudioCanvas, from: SceneId, to: SceneId) -> Option<Transition> {
        let mut pairs = self.pairs.iter();
        let found = pairs.find(|pair| pair.is_for(canvas, from, to))?;
        Some(found.transition)
    }

    /// Give a pair its transition, in place of the one it had. Returns
    /// whether something changed.
    pub fn set(&mut self, pair: PairTransition) -> Result<bool, StudioError> {
        if pair.transition.kind() == TransitionKind::Stinger {
            return Err(StudioError::PairStinger);
        }
        let mut pairs = self.pairs.iter_mut();
        if let Some(kept) = pairs.find(|kept| kept.is_for(pair.canvas, pair.from, pair.to)) {
            let changed = *kept != pair;
            *kept = pair;
            return Ok(changed);
        }
        if self.pairs.len() >= Self::MAX {
            return Err(StudioError::TooManyPairs);
        }
        self.pairs.push(pair);
        Ok(true)
    }

    /// Let a pair use its canvas's transition again. Returns whether it had
    /// its own.
    pub fn remove(&mut self, canvas: StudioCanvas, from: SceneId, to: SceneId) -> bool {
        let before = self.pairs.len();
        self.pairs.retain(|pair| !pair.is_for(canvas, from, to));
        self.pairs.len() != before
    }

    /// Every pair, in the order they were set.
    pub fn iter(&self) -> impl Iterator<Item = &PairTransition> {
        self.pairs.iter()
    }

    /// Whether no pair has its own.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }

    /// Only the pairs whose scenes both `exist`.
    #[must_use]
    pub fn of_scenes(&self, exist: impl Fn(SceneId) -> bool) -> Self {
        let pairs = self.pairs.iter().copied();
        Self {
            pairs: pairs
                .filter(|pair| exist(pair.from) && exist(pair.to))
                .collect(),
        }
    }

    /// Show `change` with the transition of its two scenes, if they have
    /// one of their own on its canvas.
    pub fn choose(&self, change: &mut ProgramChange) {
        if let (Some(from), Some(to)) = (change.from, change.to) {
            if let Some(own) = self.get(change.canvas, from, to) {
                change.transition = own;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PC: StudioCanvas = StudioCanvas::Pc;

    fn pair(from: u64, to: u64, transition: Transition) -> PairTransition {
        PairTransition {
            canvas: PC,
            from: SceneId::from_raw(from),
            to: SceneId::from_raw(to),
            transition,
        }
    }

    #[test]
    fn a_pair_has_its_transition_one_way_and_on_one_canvas() {
        let mut pairs = PairTransitions::default();
        let fade = Transition::fade(900).unwrap();
        assert_eq!(pairs.set(pair(1, 2, Transition::CUT)), Ok(true));
        assert_eq!(pairs.set(pair(1, 2, fade)), Ok(true));
        assert_eq!(pairs.set(pair(1, 2, fade)), Ok(false));
        assert_eq!(pairs.iter().count(), 1);
        let (one, two) = (SceneId::from_raw(1), SceneId::from_raw(2));
        let mut change = ProgramChange {
            canvas: PC,
            from: Some(one),
            to: Some(two),
            transition: Transition::DEFAULT,
        };
        pairs.choose(&mut change);
        assert_eq!(change.transition, fade);
        for other in [
            ProgramChange {
                canvas: StudioCanvas::Mobile,
                transition: Transition::DEFAULT,
                ..change
            },
            ProgramChange {
                from: Some(two),
                to: Some(one),
                transition: Transition::DEFAULT,
                ..change
            },
            ProgramChange {
                from: None,
                transition: Transition::DEFAULT,
                ..change
            },
        ] {
            let mut chosen = other;
            pairs.choose(&mut chosen);
            assert_eq!(chosen, other);
        }
        assert!(pairs.of_scenes(|scene| scene != two).is_empty());
        assert!(pairs.remove(PC, one, two));
        assert!(!pairs.remove(PC, one, two));
    }

    #[test]
    fn a_stinger_and_a_pair_too_many_are_refused() {
        let mut pairs = PairTransitions::default();
        let stinger = Transition::stinger(800, 400).unwrap();
        assert_eq!(
            pairs.set(pair(1, 2, stinger)),
            Err(StudioError::PairStinger)
        );
        for to in 0..PairTransitions::MAX {
            let to = u64::try_from(to).unwrap() + 2;
            assert_eq!(pairs.set(pair(1, to, Transition::CUT)), Ok(true));
        }
        assert_eq!(
            pairs.set(pair(2, 1, Transition::CUT)),
            Err(StudioError::TooManyPairs)
        );
        // One that is there can still be changed.
        assert_eq!(pairs.set(pair(1, 2, Transition::DEFAULT)), Ok(true));
    }
}
