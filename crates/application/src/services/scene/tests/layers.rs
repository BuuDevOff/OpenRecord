//! The layers over all scenes (ADR-0464): added, ordered, switched and
//! edited, each as one undo step, and what becomes of them when scenes are
//! removed, copied and imported.

use openrecord_domain::scene::{LayerProblem, LayerTransitionKind, SceneLayer, MAX_LAYERS};

use super::*;

fn layers(service: &SceneService) -> Vec<SceneLayer> {
    service.snapshot().layers().to_vec()
}

fn order(service: &SceneService) -> Vec<SceneId> {
    layers(service).iter().map(|layer| layer.scene).collect()
}

#[test]
fn each_change_of_the_layers_is_one_step_that_undo_takes_back() {
    use EditLabel::{AddLayer, EditLayer, HideLayer, MoveLayer, RemoveLayer};
    let show = show();
    let service = &show.service;
    let start = service.document();
    service.add_layer(show.overlay).unwrap();
    service.add_layer(show.empty).unwrap();
    assert_eq!(order(service), [show.overlay, show.empty]);
    service.move_layer(show.empty, 0).unwrap();
    assert_eq!(order(service), [show.empty, show.overlay]);
    service.set_layer_visible(show.overlay, false).unwrap();
    let edited = SceneLayer {
        // The switch is not a setting: it stays as it is.
        visible: true,
        transition: LayerTransitionKind::SlideTop,
        duration_ms: 600,
        excluded: vec![show.main],
        in_recording: false,
        ..SceneLayer::new(show.overlay)
    };
    service.edit_layer(edited.clone(), None).unwrap();
    let kept = SceneLayer {
        visible: false,
        ..edited
    };
    assert_eq!(service.snapshot().layer(show.overlay), Some(&kept));
    service.remove_layer(show.empty).unwrap();
    assert!(service.snapshot().scene(show.empty).is_some());

    let labels: Vec<_> = std::iter::from_fn(|| service.undo().unwrap())
        .take(6)
        .collect();
    assert_eq!(
        labels,
        [
            RemoveLayer,
            EditLayer,
            HideLayer,
            MoveLayer,
            AddLayer,
            AddLayer
        ]
    );
    assert_eq!(service.document().collection, start.collection);
    for _ in 0..6 {
        service.redo().unwrap();
    }
    assert_eq!(layers(service), [kept]);
}

#[test]
fn a_new_layer_comes_with_a_scene_of_a_free_name_in_one_step() {
    let show = show();
    let service = &show.service;
    let before = service.document().collection;
    let first = service.add_layer_scene("Layer").unwrap();
    let second = service.add_layer_scene("Layer").unwrap();
    let snapshot = service.snapshot();
    assert_eq!(snapshot.scene(first).unwrap().name, "Layer");
    assert_eq!(snapshot.scene(second).unwrap().name, "Layer 2");
    assert_eq!(order(service), [first, second]);
    // What is on air stays there.
    assert_eq!(service.active(), Some(show.main));
    service.undo().unwrap();
    service.undo().unwrap();
    assert_eq!(service.document().collection, before);
}

#[test]
fn what_cannot_be_a_layer_is_refused_without_a_trace() {
    let show = show();
    let service = &show.service;
    service.add_layer(show.overlay).unwrap();
    let twice = SceneError::InvalidLayer(LayerProblem::Twice);
    refused(service, &twice, || service.add_layer(show.overlay));
    let gone = SceneError::UnknownScene(show.empty);
    refused(service, &gone, || service.remove_layer(show.empty));
    refused(service, &gone, || {
        service.set_layer_visible(show.empty, true)
    });
    refused(service, &SceneError::IndexOutOfRange, || {
        service.move_layer(show.overlay, 1)
    });
    for _ in 1..MAX_LAYERS {
        service.add_layer_scene("Layer").unwrap();
    }
    let full = SceneError::InvalidLayer(LayerProblem::TooMany);
    refused(service, &full, || service.add_layer(show.empty));
    refused(service, &full, || {
        service.add_layer_scene("One more").map(drop)
    });
}

#[test]
fn removing_a_scene_takes_its_layer_and_its_place_among_those_left_out() {
    let show = show();
    let service = &show.service;
    service.add_layer(show.overlay).unwrap();
    let over = SceneLayer {
        excluded: vec![show.empty],
        ..SceneLayer::new(show.main)
    };
    service.add_layer(show.main).unwrap();
    service.edit_layer(over, None).unwrap();
    let before = service.document().collection;
    service.remove_scene(show.empty).unwrap();
    assert_eq!(
        layers(service),
        [SceneLayer::new(show.overlay), SceneLayer::new(show.main)]
    );
    service.undo().unwrap();
    assert_eq!(service.document().collection, before);
    service.remove_scene(show.overlay).unwrap();
    assert_eq!(order(service), [show.main]);
    service.undo().unwrap();
    assert_eq!(service.document().collection, before);
}

#[test]
fn a_copy_of_a_scene_a_layer_leaves_out_is_left_out_too() {
    let show = show();
    let service = &show.service;
    service.add_layer(show.overlay).unwrap();
    let over = SceneLayer {
        excluded: vec![show.main],
        ..SceneLayer::new(show.overlay)
    };
    service.edit_layer(over, None).unwrap();
    let copy = service.duplicate_scene(show.main).unwrap();
    assert_eq!(layers(service)[0].excluded, [show.main, copy]);
    service.undo().unwrap();
    assert_eq!(layers(service)[0].excluded, [show.main]);
    // A copy of the layer's own scene is a scene like another.
    service.duplicate_scene(show.overlay).unwrap();
    assert_eq!(order(service), [show.overlay]);
}

#[test]
fn imported_layers_stay_over_the_scenes_they_came_with() {
    let brought = show();
    brought.service.add_layer(brought.overlay).unwrap();
    let over = SceneLayer {
        excluded: vec![brought.empty],
        ..SceneLayer::new(brought.overlay)
    };
    brought.service.edit_layer(over, None).unwrap();

    let here = show();
    here.service.add_layer(here.empty).unwrap();
    let old: Vec<SceneId> = [here.main, here.overlay, here.empty].into();
    let [main, overlay, empty] = here.service.import(&brought.service.document()).unwrap()[..]
    else {
        panic!("three scenes come");
    };
    let now = layers(&here.service);
    assert_eq!(now[0], SceneLayer::new(here.empty));
    assert_eq!(now[1].scene, overlay);
    assert_eq!(now[1].excluded, [vec![empty], old].concat());
    assert!(now[1].goes_over(main));
    here.service.undo().unwrap();
    assert_eq!(order(&here.service), [here.empty]);
}
