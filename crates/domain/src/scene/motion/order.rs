//! In which order the layers of two poses are drawn on the way from one to
//! the other.
//!
//! One of the two orders is kept whole. A layer that is not in it is drawn
//! right over the one it is right over in its own pose, so what comes or
//! goes keeps its neighbor. A version that gives way to another stays next to
//! it.

use super::pairing::Pairs;
use super::Pose;

/// What to draw next. Each names layers by their place: the first pose's as
/// the source, the second's as the target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    /// A layer on its way to another.
    Move(usize, usize),
    /// A version of a source that gives way, beside the one that goes to
    /// the target.
    Follow(usize, usize),
    /// A layer of the second pose alone.
    Come(usize),
    /// A layer of the first pose alone.
    Go(usize),
}

/// The layers of `from` and the `count` ones of the second pose, back to
/// front, in the order of `from` when `as_from`, of the second otherwise.
pub(super) fn steps(from: &Pose, pairs: &Pairs, count: usize, as_from: bool) -> Vec<Step> {
    let sources: Vec<Step> = (0..from.list.layers.len())
        .map(|source| {
            if let Some(target) = pairs.target_of(source) {
                Step::Move(source, target)
            } else if let Some(target) = pairs.followed_by(source) {
                Step::Follow(source, target)
            } else {
                Step::Go(source)
            }
        })
        .collect();
    let targets: Vec<Step> = (0..count)
        .map(|target| {
            pairs
                .source_of(target)
                .map_or(Step::Come(target), |source| Step::Move(source, target))
        })
        .collect();
    if as_from {
        woven(sources, &targets)
    } else {
        woven(targets, &sources)
    }
}

/// `kept` in its order with those of `others` it lacks.
fn woven(mut kept: Vec<Step>, others: &[Step]) -> Vec<Step> {
    for (index, step) in others.iter().enumerate() {
        if let Step::Move(..) = step {
            continue;
        }
        let place = |kept: &[Step], of: &Step| kept.iter().position(|step| step == of);
        let under = match step {
            // The one it gives way to, when that one is over it.
            Step::Follow(_, target) => others[index + 1..]
                .iter()
                .find(|over| matches!(over, Step::Move(_, moved) if moved == target))
                .and_then(|over| place(&kept, over)),
            _ => None,
        };
        let at = under.unwrap_or_else(|| {
            let before = index.checked_sub(1).map(|before| &others[before]);
            before
                .and_then(|before| place(&kept, before))
                .map_or(0, |before| before + 1)
        });
        kept.insert(at, *step);
    }
    kept
}
