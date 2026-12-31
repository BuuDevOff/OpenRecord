//! The motion of a transition and the transitions of pairs of scenes in the
//! studio state file (version 3, ADR-0463).
//!
//! ```json
//! { "kind": "motion", "duration_ms": 600, "motion": {
//!     "easing": "curve", "curve": [300, 1400, 600, 1000],
//!     "turn": "shortest", "enter": "slide_right", "leave": "fade",
//!     "delay_ms": 0 } }
//! ```
//!
//! The points of a curve are in thousandths. `curve` is there for that
//! easing only.

use openrecord_application::ports::scenes::CollectionKey;
use openrecord_application::services::studio::CollectionPairs;
use openrecord_domain::ids::SceneId;
use openrecord_domain::studio::{
    Bezier, Easing, Motion, PairTransition, PairTransitions, Passage, Side, StudioCanvas,
    Transition, Turn,
};
use serde::{Deserialize, Serialize};

use super::{stored_transition, transition_of, StoredTransition};

#[derive(Serialize, Deserialize)]
pub(super) struct StoredMotion {
    easing: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    curve: Option<[i16; 4]>,
    turn: String,
    enter: String,
    leave: String,
    #[serde(default)]
    delay_ms: u32,
}

const TURNS: [(Turn, &str); 3] = [
    (Turn::Shortest, "shortest"),
    (Turn::Clockwise, "clockwise"),
    (Turn::Counterclockwise, "counterclockwise"),
];

const PASSAGES: [(Passage, &str); 6] = [
    (Passage::Fade, "fade"),
    (Passage::Slide(Side::Left), "slide_left"),
    (Passage::Slide(Side::Right), "slide_right"),
    (Passage::Slide(Side::Top), "slide_top"),
    (Passage::Slide(Side::Bottom), "slide_bottom"),
    (Passage::Scale, "scale"),
];

const EASINGS: [(Easing, &str); 4] = [
    (Easing::Linear, "linear"),
    (Easing::In, "in"),
    (Easing::Out, "out"),
    (Easing::InOut, "in_out"),
];

/// The easing whose points are in `curve`.
const CURVE: &str = "curve";

fn named<T: Copy>(names: &[(T, &str)], name: &str) -> Option<T> {
    let mut names = names.iter();
    names.find(|(_, known)| *known == name).map(|(one, _)| *one)
}

fn name_of<T: PartialEq>(names: &[(T, &'static str)], of: &T) -> String {
    let mut names = names.iter();
    let found = names.find(|(one, _)| one == of);
    found.map_or("", |(_, name)| name).to_owned()
}

pub(super) fn stored_motion(motion: Motion) -> StoredMotion {
    let (easing, curve) = match motion.easing {
        Easing::Curve(curve) => (CURVE.to_owned(), Some(curve.points())),
        easing => (name_of(&EASINGS, &easing), None),
    };
    StoredMotion {
        easing,
        curve,
        turn: name_of(&TURNS, &motion.turn),
        enter: name_of(&PASSAGES, &motion.enter),
        leave: name_of(&PASSAGES, &motion.leave),
        delay_ms: motion.delay_ms,
    }
}

pub(super) fn motion_of(stored: &StoredMotion) -> Option<Motion> {
    let easing = if stored.easing == CURVE {
        Easing::Curve(Bezier::new(stored.curve?).ok()?)
    } else {
        named(&EASINGS, &stored.easing)?
    };
    Some(Motion {
        easing,
        turn: named(&TURNS, &stored.turn)?,
        enter: named(&PASSAGES, &stored.enter)?,
        leave: named(&PASSAGES, &stored.leave)?,
        delay_ms: stored.delay_ms,
    })
}

/// The transition of one pair of scenes of `collection`.
#[derive(Serialize, Deserialize)]
pub(super) struct StoredPair {
    collection: String,
    mobile: bool,
    from: u64,
    to: u64,
    transition: StoredTransition,
}

/// The most pairs written, all collections together: they fit in the
/// largest file read. The service takes no more, so nothing is cut here
/// unless more were put there by something else.
const MAX_STORED: usize = PairTransitions::MAX_IN_ALL;

pub(super) fn stored_pairs(all: &[CollectionPairs]) -> Vec<StoredPair> {
    let mut stored = Vec::new();
    for CollectionPairs { collection, pairs } in all {
        stored.extend(pairs.iter().map(|pair| StoredPair {
            collection: collection.as_str().to_owned(),
            mobile: pair.canvas == StudioCanvas::Mobile,
            from: pair.from.get(),
            to: pair.to.get(),
            transition: stored_transition(pair.transition),
        }));
    }
    if stored.len() > MAX_STORED {
        let lost = stored.len() - MAX_STORED;
        tracing::warn!(
            lost,
            "transitions of pairs of scenes are not kept: too many"
        );
        stored.truncate(MAX_STORED);
    }
    stored
}

/// The pairs of each collection, in the order of their keys; `None` when one
/// of them is not one.
pub(super) fn pairs_of(stored: &[StoredPair]) -> Option<Vec<CollectionPairs>> {
    let mut all: Vec<CollectionPairs> = Vec::new();
    for pair in stored {
        if pair.from == 0 || pair.to == 0 {
            return None;
        }
        let of = PairTransition {
            canvas: if pair.mobile {
                StudioCanvas::Mobile
            } else {
                StudioCanvas::Pc
            },
            from: SceneId::from_raw(pair.from),
            to: SceneId::from_raw(pair.to),
            transition: transition_of(&pair.transition)?,
        };
        let known = all
            .iter()
            .position(|one| one.collection.as_str() == pair.collection);
        let index = known.unwrap_or_else(|| {
            all.push(CollectionPairs {
                collection: CollectionKey::new(pair.collection.as_str()),
                pairs: PairTransitions::default(),
            });
            all.len() - 1
        });
        all[index].pairs.set(of).ok()?;
    }
    all.sort_by(|one, other| one.collection.cmp(&other.collection));
    Some(all)
}

/// `transition` as the file kept it, when it is a motion.
pub(super) fn transition_with(stored: &StoredTransition) -> Option<Transition> {
    let motion = motion_of(stored.motion.as_ref()?)?;
    Transition::motion(stored.duration_ms, motion).ok()
}
