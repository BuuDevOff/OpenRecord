//! The pairs of scenes that have a transition of their own (ADR-0463).
//!
//! Scene identifiers are per collection (ADR-0129), so the pairs are kept
//! for each collection, by its key: opening another one uses its own, and
//! coming back finds the former ones again. The pairs of a removed scene
//! stay until they are written, so that undoing the removal keeps them.

use openrecord_domain::ids::SceneId;
use openrecord_domain::studio::{
    CanvasTarget, PairTransition, PairTransitions, StudioCanvas, StudioError, Transition,
};

use super::StudioService;
use crate::ports::scenes::CollectionKey;

/// The pairs of one collection, as they are kept between runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionPairs {
    /// The collection.
    pub collection: CollectionKey,
    /// Its pairs, one at least.
    pub pairs: PairTransitions,
}

/// The pairs of every collection.
#[derive(Debug, Default)]
pub(super) struct KnownPairs {
    /// Those of the open collection.
    open: PairTransitions,
    /// Its key; `None` while the scenes are not kept.
    key: Option<CollectionKey>,
    others: Vec<CollectionPairs>,
}

impl KnownPairs {
    /// None, the collection `key` being open.
    pub(super) fn new(key: Option<CollectionKey>) -> Self {
        Self {
            key,
            ..Self::default()
        }
    }

    /// Those of the open collection.
    pub(super) const fn open(&self) -> &PairTransitions {
        &self.open
    }

    /// Another collection, `key`, is open.
    pub(super) fn switch(&mut self, key: Option<CollectionKey>) {
        let pairs = std::mem::take(&mut self.open);
        if let Some(collection) = self.key.take().filter(|_| !pairs.is_empty()) {
            self.others.push(CollectionPairs { collection, pairs });
        }
        let known = key.as_ref().and_then(|key| {
            let mut others = self.others.iter();
            others.position(|other| other.collection == *key)
        });
        if let Some(known) = known {
            self.open = self.others.swap_remove(known).pairs;
        }
        self.key = key;
    }

    /// Take `kept` in place of all.
    fn put_back(&mut self, kept: &[CollectionPairs]) {
        let key = self.key.take();
        *self = Self {
            others: kept.to_vec(),
            ..Self::default()
        };
        self.switch(key);
    }

    /// All of them, by collection, those of the open one without the scenes
    /// that do not `exist`.
    fn kept(&self, exist: impl Fn(SceneId) -> bool) -> Vec<CollectionPairs> {
        let pairs = self.open.of_scenes(exist);
        let key = self.key.clone().filter(|_| !pairs.is_empty());
        let open = key.map(|collection| CollectionPairs { collection, pairs });
        let mut all: Vec<CollectionPairs> = self.others.iter().cloned().chain(open).collect();
        all.sort_by(|one, other| one.collection.cmp(&other.collection));
        all
    }
}

impl StudioService {
    /// The pairs of scenes of the open collection that have a transition of
    /// their own.
    #[must_use]
    pub fn pair_transitions(&self) -> PairTransitions {
        self.on_open_pairs(|pairs| pairs.open.clone())
    }

    /// The transition from `from` to `to` on `canvas`, if they have their
    /// own.
    #[must_use]
    pub fn pair_transition(
        &self,
        canvas: StudioCanvas,
        from: SceneId,
        to: SceneId,
    ) -> Option<Transition> {
        self.on_open_pairs(|pairs| pairs.open.get(canvas, from, to))
    }

    /// Show `to` after `from` with `transition` on the `target` canvases,
    /// or with those of the canvases again for `None`. Returns whether it
    /// changed. Refused for a scene not in the collection, a stinger, more
    /// pairs than [`PairTransitions::MAX`], and more in all the collections
    /// than [`PairTransitions::MAX_IN_ALL`].
    pub fn set_pair_transition(
        &self,
        target: CanvasTarget,
        (from, to): (SceneId, SceneId),
        transition: Option<Transition>,
    ) -> Result<bool, StudioError> {
        let scenes = self.scenes.snapshot();
        if let Some(gone) = [from, to]
            .into_iter()
            .find(|scene| scenes.scene(*scene).is_none())
        {
            return Err(StudioError::UnknownScene(gone));
        }
        let changed = self.on_open_pairs(|known| {
            let mut pairs = known.open.clone();
            let mut changed = false;
            for canvas in target.canvases() {
                changed |= match transition {
                    Some(transition) => pairs.set(PairTransition {
                        canvas,
                        from,
                        to,
                        transition,
                    })?,
                    None => pairs.remove(canvas, from, to),
                };
            }
            // No more than are kept between runs: those over it would be
            // gone at the next start.
            let count = |pairs: &PairTransitions| pairs.iter().count();
            let others: usize = known.others.iter().map(|other| count(&other.pairs)).sum();
            let more = count(&pairs) > count(&known.open);
            if more && others + count(&pairs) > PairTransitions::MAX_IN_ALL {
                return Err(StudioError::TooManyPairsInAll);
            }
            // Both canvases, or neither when one is refused.
            known.open = pairs;
            Ok(changed)
        })?;
        if changed {
            self.changed();
        }
        Ok(changed)
    }

    /// Every pair to keep between runs, by collection.
    pub(super) fn kept_pairs(&self) -> Vec<CollectionPairs> {
        let scenes = self.scenes.snapshot();
        self.on_open_pairs(|pairs| pairs.kept(|scene| scenes.scene(scene).is_some()))
    }

    /// Take back the pairs of the last run.
    pub(super) fn put_back_pairs(&self, kept: &[CollectionPairs]) {
        self.on_open_pairs(|pairs| pairs.put_back(kept));
        self.changed();
    }

    /// Forget the pairs of the collections that no longer `exist`.
    pub fn forget_pairs(&self, exist: impl Fn(&CollectionKey) -> bool) {
        let forgotten = self.on_open_pairs(|pairs| {
            let before = pairs.others.len();
            pairs.others.retain(|other| exist(&other.collection));
            pairs.others.len() != before
        });
        if forgotten {
            self.changed();
        }
    }

    /// `run` on the pairs, once they are those of the collection open now.
    fn on_open_pairs<T>(&self, run: impl FnOnce(&mut KnownPairs) -> T) -> T {
        if self.opened() != self.scenes.opened() {
            self.reconcile();
        }
        run(&mut self.state().pairs)
    }
}

#[cfg(test)]
mod tests;
