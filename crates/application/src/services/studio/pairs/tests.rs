//! Tests of the pairs of scenes over a real scene service and library.

use std::sync::Arc;

use super::*;
use crate::in_memory::InMemorySceneLibrary;
use crate::ports::scenes::CollectionKey;
use crate::services::scene::SceneCollections;
use crate::services::studio::saved::SavedStudio;

const PC: StudioCanvas = StudioCanvas::Pc;
const MOBILE: StudioCanvas = StudioCanvas::Mobile;

fn collections() -> (SceneCollections, Arc<StudioService>, [SceneId; 2]) {
    let library = Arc::new(InMemorySceneLibrary::default());
    let collections = SceneCollections::open(library).unwrap().collections;
    let scenes = Arc::clone(collections.service());
    let ids = ["One", "Two"].map(|name| scenes.add_scene(Some(name)).unwrap());
    scenes.set_active(ids[0]).unwrap();
    let studio = Arc::new(StudioService::new(scenes));
    (collections, studio, ids)
}

fn fade() -> Transition {
    Transition::fade(900).unwrap()
}

#[test]
fn a_pair_is_used_on_its_canvas_in_studio_mode_and_out_of_it() {
    let (_, studio, [one, two]) = collections();
    studio
        .set_pair_transition(CanvasTarget::One(MOBILE), (one, two), Some(fade()))
        .unwrap();
    studio.set_transition(Transition::CUT);
    let of = |changes: Vec<openrecord_domain::studio::ProgramChange>| {
        let kinds = changes.iter().map(|change| change.transition);
        kinds.collect::<Vec<_>>()
    };
    let changes = studio.pick_scene(CanvasTarget::Both, two).unwrap();
    assert_eq!(of(changes), [Transition::CUT, fade()]);
    assert_eq!(
        studio.last_change(MOBILE).unwrap().change.transition,
        fade()
    );
    studio.pick_scene(CanvasTarget::Both, one).unwrap();
    studio.enter();
    studio.set_preview(CanvasTarget::Both, two).unwrap();
    let changes = studio.swap(CanvasTarget::Both).unwrap();
    assert_eq!(of(changes), [Transition::CUT, fade()]);
}

#[test]
fn what_cannot_be_a_pair_is_refused_and_changes_nothing() {
    let (_, studio, [one, two]) = collections();
    let revision = studio.revision();
    let gone = SceneId::from_raw(99);
    assert_eq!(
        studio.set_pair_transition(CanvasTarget::Both, (one, gone), Some(fade())),
        Err(StudioError::UnknownScene(gone))
    );
    let stinger = Transition::stinger(800, 400).unwrap();
    assert_eq!(
        studio.set_pair_transition(CanvasTarget::Both, (one, two), Some(stinger)),
        Err(StudioError::PairStinger)
    );
    assert_eq!(
        studio.set_pair_transition(CanvasTarget::Both, (one, two), None),
        Ok(false)
    );
    assert_eq!(studio.revision(), revision);
}

#[test]
fn each_collection_has_its_own_pairs() {
    let (collections, studio, [one, two]) = collections();
    let first = collections.open_key();
    let both = CanvasTarget::Both;
    studio
        .set_pair_transition(both, (one, two), Some(fade()))
        .unwrap();
    // Another collection, whose scenes may have the same numbers.
    let second = collections.create(Some("Other")).unwrap();
    collections.switch(&second).unwrap();
    assert!(studio.pair_transitions().is_empty());
    assert_eq!(studio.pair_transition(PC, one, two), None);
    collections.switch(&first).unwrap();
    assert_eq!(studio.pair_transition(PC, one, two), Some(fade()));
    collections.switch(&second).unwrap();
    let kept = studio.saved(Some(second)).pairs;
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].collection, first);
    studio.forget_pairs(|key| *key != first);
    collections.switch(&first).unwrap();
    assert_eq!(studio.pair_transition(PC, one, two), None);
}

#[test]
fn the_pairs_come_back_after_a_restart_without_those_of_removed_scenes() {
    let (collections, studio, [one, two]) = collections();
    let scenes = collections.service();
    let three = scenes.add_scene(Some("Three")).unwrap();
    let both = CanvasTarget::Both;
    for to in [two, three] {
        studio
            .set_pair_transition(both, (one, to), Some(fade()))
            .unwrap();
    }
    scenes.remove_scene(three).unwrap();
    // Undoing the removal finds its pair again.
    assert_eq!(studio.pair_transition(PC, one, three), Some(fade()));
    let key = collections.open_key();
    let saved: SavedStudio = studio.saved(Some(key.clone()));
    assert_eq!(saved.pairs[0].pairs.iter().count(), 2);
    let again = StudioService::new(Arc::clone(scenes));
    again.restore(&saved, Some(&key));
    assert_eq!(again.pair_transition(MOBILE, one, two), Some(fade()));
    assert_eq!(again.pair_transition(PC, one, three), None);
    assert_eq!(again.saved(Some(key)), saved);
}

/// As many collections full of pairs as are kept between runs.
fn full() -> Vec<CollectionPairs> {
    let collections = PairTransitions::MAX_IN_ALL / PairTransitions::MAX;
    let pairs_of = |collection: usize| {
        let mut pairs = PairTransitions::default();
        for to in 0..PairTransitions::MAX {
            let pair = PairTransition {
                canvas: PC,
                from: SceneId::from_raw(1),
                to: SceneId::from_raw(2 + u64::try_from(to).unwrap()),
                transition: fade(),
            };
            pairs.set(pair).unwrap();
        }
        CollectionPairs {
            collection: CollectionKey::new(format!("{collection:032}")),
            pairs,
        }
    };
    (0..collections).map(pairs_of).collect()
}

#[test]
fn no_more_pairs_are_taken_than_are_kept_between_runs() {
    let (_, studio, [one, two]) = collections();
    studio.put_back_pairs(&full());
    let mobile = CanvasTarget::One(MOBILE);
    assert_eq!(
        studio.set_pair_transition(mobile, (one, two), Some(fade())),
        Err(StudioError::TooManyPairsInAll)
    );
    assert!(studio.pair_transitions().is_empty());
    // Removing one that is not there is no change, and no refusal.
    assert_eq!(
        studio.set_pair_transition(mobile, (one, two), None),
        Ok(false)
    );
    // A collection that goes makes room, for both canvases or for neither.
    let first = full().remove(0).collection;
    studio.forget_pairs(|key| *key != first);
    let both = CanvasTarget::Both;
    assert_eq!(
        studio.set_pair_transition(both, (one, two), Some(fade())),
        Ok(true)
    );
    let kept = studio.saved(None).pairs;
    let all: usize = kept.iter().map(|kept| kept.pairs.iter().count()).sum();
    assert_eq!(all, PairTransitions::MAX_IN_ALL - PairTransitions::MAX + 2);
}
