//! A program canvas with layers over its scenes (ADR-0464): over the scene
//! alone, both scenes of a fade, and a stinger; in studio mode; as the
//! recording and as the stream; and still while they are.

use openrecord_domain::scene::{
    Keyframe, LayerOutput, LayerTransitionKind, SceneLayer, Timeline, Vec2,
};

use super::mix_tests::{
    call_where, calls_of_frames, is_scene_of, open, rig_over, two_scenes, Call, Rig, Stinger,
};
use super::*;
use openrecord_domain::ids::SceneId;
use openrecord_domain::source::SourceKindTag;
use openrecord_domain::studio::{CanvasTarget, Motion, StudioCanvas, Transition};

/// Two scenes, of one colour and of three, under a layer of two that cuts.
fn layered(transition: Transition) -> (Rig, Arc<SceneService>, SceneId) {
    let (scenes, second) = two_scenes();
    let scenes = Arc::new(scenes);
    let logo = scenes.add_layer_scene("Logo").unwrap();
    let color = SourceKindTag::Color.default_kind();
    for _ in 0..2 {
        scenes.add_source(logo, color.clone(), None).unwrap();
    }
    let layer = SceneLayer {
        transition: LayerTransitionKind::Cut,
        ..SceneLayer::new(logo)
    };
    scenes.edit_layer(layer, None).unwrap();
    (rig_over(&scenes, second, transition, false), scenes, logo)
}

#[test]
fn a_still_scene_under_still_layers_is_composed_once() {
    let (rig, scenes, logo) = layered(Transition::CUT);
    let mut opened = open(&rig);
    call_where(&rig, |call| is_scene_of(call, 3));
    // A picture is composed anew once a second at least.
    let calls = calls_of_frames(&rig, &opened, 40);
    assert!(calls.len() <= 2, "{} composed", calls.len());

    // Off, then on: the scene alone, then with its layer.
    scenes.set_layer_visible(logo, false).unwrap();
    call_where(&rig, |call| is_scene_of(call, 1));
    scenes.set_layer_visible(logo, true).unwrap();
    call_where(&rig, |call| is_scene_of(call, 3));
    opened.session.stop().unwrap();
}

#[test]
fn a_fade_has_the_layers_over_both_scenes_or_over_the_one_they_go_with() {
    let (rig, scenes, logo) = layered(Transition::fade(1_000).unwrap());
    let mut opened = open(&rig);
    call_where(&rig, |call| is_scene_of(call, 3));
    rig.clock.set_ms(10);
    rig.studio
        .pick_scene(CanvasTarget::Both, rig.second)
        .unwrap();
    let mixed = |from_layers: usize, to_layers: usize| {
        call_where(&rig, |call| {
            matches!(call, Call::Mix { from, to, .. }
                if (from.layers.len(), to.layers.len()) == (from_layers, to_layers))
        })
    };
    let Call::Mix {
        from, to, sources, ..
    } = mixed(3, 5)
    else {
        unreachable!()
    };
    // The same two layers, last in both, of the same sources.
    assert_eq!(from.layers[1..], to.layers[3..]);
    assert_eq!(sources, 6);

    // Left out of the incoming scene, the layer goes with the other one.
    let left_out = SceneLayer {
        excluded: vec![rig.second],
        ..scenes.snapshot().layer(logo).unwrap().clone()
    };
    scenes.edit_layer(left_out, None).unwrap();
    mixed(3, 3);
    rig.clock.set_ms(1_010);
    call_where(&rig, |call| is_scene_of(call, 3));
    opened.session.stop().unwrap();
}

#[test]
fn a_stinger_passes_under_the_layers_of_both_scenes() {
    let (rig, ..) = layered(Transition::stinger(1_000, 500).unwrap());
    rig.program.set_stinger(Some(Arc::new(Stinger)));
    let mut opened = open(&rig);
    call_where(&rig, |call| is_scene_of(call, 3));
    rig.clock.set_ms(10);
    rig.studio
        .pick_scene(CanvasTarget::Both, rig.second)
        .unwrap();
    // The outgoing scene, the stinger, then both layers.
    let Call::Scene(scene) = call_where(&rig, |call| is_scene_of(call, 4)) else {
        unreachable!()
    };
    #[allow(clippy::cast_precision_loss)]
    let whole = (CANVAS_SIZE.0 as f32, CANVAS_SIZE.1 as f32);
    let stinger = scene.layers[1].rect;
    assert_eq!((stinger.width, stinger.height), whole);
    assert_eq!(
        scene
            .layers
            .iter()
            .filter(|l| l.source == scene.layers[1].source)
            .count(),
        1
    );
    opened.session.stop().unwrap();
}

const CANVAS_SIZE: (u32, u32) = {
    let canvas = crate::services::program_output::fakes::CANVAS;
    (canvas.width, canvas.height)
};

#[test]
fn studio_mode_switches_a_layer_at_once_and_keeps_its_edits_off_the_air() {
    let (rig, scenes, logo) = layered(Transition::CUT);
    rig.studio.enter();
    let mut opened = open(&rig);
    call_where(&rig, |call| is_scene_of(call, 3));
    // An edit of what the layer shows waits for a transition.
    let color = SourceKindTag::Color.default_kind();
    scenes.add_source(logo, color, None).unwrap();
    for call in calls_of_frames(&rig, &opened, 10) {
        assert!(is_scene_of(&call, 3), "{call:?}");
    }
    // Its switch does not.
    scenes.set_layer_visible(logo, false).unwrap();
    call_where(&rig, |call| is_scene_of(call, 1));
    scenes.set_layer_visible(logo, true).unwrap();
    call_where(&rig, |call| is_scene_of(call, 3));
    rig.studio.transition(CanvasTarget::Both).unwrap();
    call_where(&rig, |call| is_scene_of(call, 4));
    opened.session.stop().unwrap();
}

#[test]
fn the_recording_leaves_out_what_the_stream_alone_has() {
    let (mut rig, scenes, logo) = layered(Transition::CUT);
    let stream_only = SceneLayer {
        in_recording: false,
        ..scenes.snapshot().layer(logo).unwrap().clone()
    };
    scenes.edit_layer(stream_only, None).unwrap();
    let mut opened = open(&rig);
    call_where(&rig, |call| is_scene_of(call, 3));
    opened.session.stop().unwrap();

    rig.calls.lock().unwrap().clear();
    rig.canvas = rig.canvas.clone().with_layers_of(LayerOutput::Recording);
    let mut opened = open(&rig);
    call_where(&rig, |call| is_scene_of(call, 1));
    for call in calls_of_frames(&rig, &opened, 5) {
        assert!(is_scene_of(&call, 1), "{call:?}");
    }
    opened.session.stop().unwrap();
}

#[test]
fn a_motion_goes_under_a_layer_of_both_scenes_and_takes_one_of_a_single_scene() {
    let motion = Transition::motion(1_000, Motion::default()).unwrap();
    let (rig, scenes, logo) = layered(motion);
    let mut opened = open(&rig);
    let last_two = |scene: &Scene| scene.layers[scene.layers.len() - 2..].to_vec();
    let Call::Scene(rest) = call_where(&rig, |call| is_scene_of(call, 3)) else {
        unreachable!()
    };
    let logos = last_two(&rest);
    rig.clock.set_ms(10);
    rig.studio
        .pick_scene(CanvasTarget::Both, rig.second)
        .unwrap();
    // The first frame of the motion is stamped 10 ms.
    calls_of_frames(&rig, &opened, 5);
    rig.clock.set_ms(260);
    // A quarter of the way the sources move, one scene in all, and the layer does not.
    let same_place = |scene: &Scene| {
        let drawn = last_two(scene);
        let rects = drawn.iter().zip(&logos).all(|(a, b)| a.rect == b.rect);
        rects.then(|| drawn.iter().map(|layer| layer.opacity).collect::<Vec<_>>())
    };
    call_where(&rig, |call| {
        matches!(call, Call::Scene(scene)
            if scene.layers.len() > 3 && same_place(scene) == Some(vec![1.0, 1.0]))
    });
    // Left out of the incoming scene, it goes: a quarter is gone.
    let left_out = SceneLayer {
        excluded: vec![rig.second],
        ..scenes.snapshot().layer(logo).unwrap().clone()
    };
    scenes.edit_layer(left_out, None).unwrap();
    call_where(
        &rig,
        |call| matches!(call, Call::Scene(scene) if same_place(scene) == Some(vec![0.75, 0.75])),
    );
    rig.clock.set_ms(1_010);
    call_where(&rig, |call| is_scene_of(call, 3));
    opened.session.stop().unwrap();
}

#[test]
fn an_animation_asked_for_in_a_layer_plays_over_a_still_scene() {
    let (rig, scenes, logo) = layered(Transition::CUT);
    let color = SourceKindTag::Color.default_kind();
    let (_, item) = scenes.add_source(logo, color, None).unwrap();
    // Far away at the start, five seconds before the end.
    let line = Timeline {
        on_start: false,
        length_ms: 5_000,
        keys: vec![Keyframe {
            offset: Vec2::new(1_900.0, 0.0),
            ..Keyframe::at_rest(0)
        }],
        ..Timeline::new()
    };
    scenes
        .set_item_timeline_on(logo, StudioCanvas::Pc, item, Some(line))
        .unwrap();
    let mut opened = open(&rig);
    let at_rest = call_where(&rig, |call| is_scene_of(call, 4));
    // Not asked for, it stands still, and so does the picture.
    let calls = calls_of_frames(&rig, &opened, 40);
    assert!(calls.len() <= 2, "{} composed", calls.len());

    // Asked for, it plays on the clock of the scenes: the picture changes.
    scenes.play_item(logo, item, true).unwrap();
    let calls = calls_of_frames(&rig, &opened, 30);
    assert!(calls.len() >= 3, "{} composed", calls.len());
    let Some(Call::Scene(moving)) = calls.last() else {
        unreachable!()
    };
    let Call::Scene(at_rest) = at_rest else {
        unreachable!()
    };
    let pairs = moving.layers.iter().zip(&at_rest.layers);
    assert_eq!(pairs.filter(|(now, before)| now != before).count(), 1);
    opened.session.stop().unwrap();
}
