//! How the layers over all scenes come and go, and what is drawn of them
//! (ADR-0464).

use openrecord_domain::canvas::Size;
use openrecord_domain::scene::{
    render_list_with_effects, ItemContent, Scene as DomainScene, SceneItem,
};
use openrecord_domain::source::{Source, SourceKind, SourceKindTag};

use super::*;
use crate::ports::compositor::Rect;

const PC: StudioCanvas = StudioCanvas::Pc;
const STAGE: Size = StudioCanvas::Pc.stage();

fn id(raw: u64) -> SceneId {
    SceneId::from_raw(raw)
}

const fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// Scenes 1 to 4: one of a colour each, but 4 which shows a camera.
fn collection(layers: Vec<SceneLayer>) -> SceneCollection {
    let kinds = [
        SourceKindTag::Color,
        SourceKindTag::Color,
        SourceKindTag::Color,
        SourceKindTag::VideoDevice,
    ];
    let source = |at: u64| SourceId::from_raw(100 + at);
    let sources = (1..).zip(kinds).map(|(at, tag): (u64, _)| {
        let kind: SourceKind = tag.default_kind();
        Source::new(source(at), format!("Source {at}"), kind)
    });
    let scenes = (1..=4).map(|at| DomainScene {
        items: vec![SceneItem::new(
            openrecord_domain::ids::SceneItemId::from_raw(200 + at),
            ItemContent::Source(source(at)),
        )],
        ..DomainScene::new(id(at), format!("Scene {at}"))
    });
    let mut collection =
        SceneCollection::from_parts("Show".into(), sources.collect(), scenes.collect()).unwrap();
    collection.set_layers(layers).unwrap();
    collection
}

/// A fade of 200 ms, on or off.
fn fading(scene: u64, visible: bool) -> SceneLayer {
    SceneLayer {
        visible,
        duration_ms: 200,
        ..SceneLayer::new(id(scene))
    }
}

const UNDER: Option<Under> = Some(Under {
    scene: SceneId::from_raw(1),
    other: None,
    motion: None,
});

/// What lays the scenes of `collection` out, its sources of `size`.
fn lay(
    collection: &SceneCollection,
    size: Option<Size>,
) -> impl Fn(SceneId) -> Result<LaidOut, SceneError> + '_ {
    move |scene| render_list_with_effects(collection, scene, STAGE, &|_| size)
}

/// How far each layer has come at `at`, its sources being there.
fn levels(track: &mut OverTrack, collection: &SceneCollection, at: Duration) -> Vec<(u64, f64)> {
    let shown = track.follow((collection, 0), PC, UNDER, at);
    let sized = lay(collection, Some(Size::new(10, 10)));
    track.lay_out(shown.clone(), at, &sized);
    shown
        .iter()
        .map(|shown| (shown.scene.get(), (shown.level * 1e6).round() / 1e6))
        .collect()
}

#[test]
fn a_layer_comes_and_goes_over_its_own_time_and_turns_back_from_where_it_is() {
    let (on, off) = (
        collection(vec![fading(3, true)]),
        collection(vec![fading(3, false)]),
    );
    let mut track = OverTrack::new(LayerOutput::Stream);
    // Off when the view starts: nothing.
    assert_eq!(levels(&mut track, &off, ms(1_000)), []);
    assert!(!track.moving());
    // Switched on: from nothing, in 200 ms.
    assert_eq!(levels(&mut track, &on, ms(1_100)), [(3, 0.0)]);
    assert!(track.moving());
    assert_eq!(levels(&mut track, &on, ms(1_150)), [(3, 0.25)]);
    // Off again half way: back from there.
    assert_eq!(levels(&mut track, &on, ms(1_200)), [(3, 0.5)]);
    assert_eq!(levels(&mut track, &off, ms(1_200)), [(3, 0.5)]);
    assert_eq!(levels(&mut track, &off, ms(1_250)), [(3, 0.25)]);
    assert_eq!(levels(&mut track, &off, ms(1_300)), []);
    assert!(!track.moving());
    // On to its end: still, and nothing moves any more.
    levels(&mut track, &on, ms(2_000));
    assert_eq!(levels(&mut track, &on, ms(2_200)), [(3, 1.0)]);
    assert!(!track.moving());
}

#[test]
fn what_a_view_finds_when_it_starts_or_when_a_collection_opens_is_at_rest() {
    let on = collection(vec![fading(3, true)]);
    let mut track = OverTrack::new(LayerOutput::Stream);
    assert_eq!(levels(&mut track, &on, ms(5)), [(3, 1.0)]);
    let other = collection(vec![fading(2, true)]);
    let shown = track.follow((&other, 1), PC, UNDER, ms(6));
    assert_eq!(shown.len(), 1);
    assert!((shown[0].level - 1.0).abs() < f64::EPSILON);
    // In the same collection, one that was not there comes.
    let two = collection(vec![fading(2, true), fading(3, true)]);
    let shown = track.follow((&two, 1), PC, UNDER, ms(7));
    assert!(shown[1].level.abs() < f64::EPSILON);
}

#[test]
fn a_cut_shows_and_hides_at_once() {
    let cut = |visible| {
        collection(vec![SceneLayer {
            transition: LayerTransitionKind::Cut,
            ..fading(3, visible)
        }])
    };
    let mut track = OverTrack::new(LayerOutput::Stream);
    levels(&mut track, &cut(false), ms(0));
    assert_eq!(levels(&mut track, &cut(true), ms(10)), [(3, 1.0)]);
    assert!(!track.moving());
    assert_eq!(levels(&mut track, &cut(false), ms(20)), []);
}

#[test]
fn a_layer_waits_for_its_sources_but_not_for_ever() {
    let mut track = OverTrack::new(LayerOutput::Stream);
    let (on, off) = (
        collection(vec![fading(4, true)]),
        collection(vec![fading(4, false)]),
    );
    let mut level = |collection: &SceneCollection, at: u64, there: bool| {
        let shown = track.follow((collection, 0), PC, UNDER, ms(at));
        let level = shown.first().map(|shown| shown.level);
        let size = there.then_some(Size::new(10, 10));
        let laid = track.lay_out(shown, ms(at), &lay(collection, size));
        // Its camera is opened from the first frame on.
        if level.is_some() {
            assert_eq!(laid[0].list.sources().count(), 1);
        }
        level
    };
    level(&off, 0, false);
    assert_eq!(level(&on, 100, false), Some(0.0));
    assert_eq!(level(&on, 300, false), Some(0.0));
    // The camera's first picture: it fades in from there.
    assert_eq!(level(&on, 400, true), Some(0.0));
    assert_eq!(level(&on, 500, true), Some(0.5));
    level(&off, 600, true);
    level(&off, 900, true);
    // A camera that never comes holds it half a second.
    assert_eq!(level(&on, 1_000, false), Some(0.0));
    assert_eq!(level(&on, 1_500, false), Some(0.0));
    assert_eq!(level(&on, 1_600, false), Some(0.5));
}

#[test]
fn a_layer_shows_only_where_it_is_asked_to() {
    use LayerOutput::{Recording, Stream};
    let layer = SceneLayer {
        excluded: vec![id(2)],
        on_mobile: false,
        in_recording: false,
        ..SceneLayer::new(id(3))
    };
    let collection = collection(vec![layer]);
    let shown = |output, canvas, scene, other: Option<u64>| {
        let under = Under {
            scene: id(scene),
            other: other.map(id),
            motion: None,
        };
        OverTrack::new(output)
            .follow((&collection, 0), canvas, Some(under), ms(0))
            .first()
            .map(|shown| (shown.on_scene, shown.on_other))
    };
    assert_eq!(shown(Stream, PC, 1, None), Some((true, false)));
    assert_eq!(shown(Recording, PC, 1, None), None);
    assert_eq!(shown(Stream, StudioCanvas::Mobile, 1, None), None);
    assert_eq!(shown(Stream, PC, 2, None), None);
    // Not over its own scene.
    assert_eq!(shown(Stream, PC, 3, None), None);
    // From a scene it leaves out to one it does not, and the other way.
    assert_eq!(shown(Stream, PC, 1, Some(2)), Some((true, false)));
    assert_eq!(shown(Stream, PC, 2, Some(1)), Some((false, true)));
    assert_eq!(shown(Stream, PC, 1, Some(4)), Some((true, true)));
    let nothing = OverTrack::new(Stream).follow((&collection, 0), PC, None, ms(0));
    assert_eq!(nothing, []);
}

/// One layer at (10, 20), cut on its left at 12.
fn drawn() -> Vec<Layer> {
    let mut layer = Layer::new(0, Rect::new(10.0, 20.0, 30.0, 40.0));
    layer.opacity = 0.5;
    assert!(layer.clip.push(ClipEdge {
        normal: [1.0, 0.0],
        offset: 12.0,
    }));
    vec![layer]
}

#[test]
fn a_fade_scales_the_opacity_and_a_slide_moves_the_layer_with_its_cuts() {
    use LayerTransitionKind::{Cut, Fade, SlideBottom, SlideLeft, SlideRight, SlideTop};
    let at = |kind, level| {
        let mut layers = drawn();
        placed(&mut layers, kind, level, (200.0, 100.0));
        let edge = layers[0].clip.edges()[0].offset;
        (layers[0].rect.x, layers[0].rect.y, layers[0].opacity, edge)
    };
    assert_eq!(at(Fade, 0.5), (10.0, 20.0, 0.25, 12.0));
    // Half way, half the canvas is left, on any edge.
    assert_eq!(at(SlideLeft, 0.5), (-90.0, 20.0, 0.5, -88.0));
    assert_eq!(at(SlideRight, 0.5), (110.0, 20.0, 0.5, 112.0));
    assert_eq!(at(SlideTop, 0.5), (10.0, -30.0, 0.5, 12.0));
    assert_eq!(at(SlideBottom, 0.5), (10.0, 70.0, 0.5, 12.0));
    for kind in [Cut, Fade, SlideLeft, SlideRight, SlideTop, SlideBottom] {
        assert_eq!(at(kind, 1.0), (10.0, 20.0, 0.5, 12.0));
    }
}

#[test]
fn chains_stay_with_their_layers_whichever_have_some() {
    let laid = |on_scene, on_other| LaidOver {
        shown: Shown {
            scene: id(3),
            kind: LayerTransitionKind::Cut,
            level: 1.0,
            share: 1.0,
            on_scene,
            on_other,
        },
        list: RenderList {
            canvas: STAGE,
            layers: Vec::new(),
            unsized_sources: Vec::new(),
            undrawn_sources: Vec::new(),
            truncated: false,
        },
        effects: Vec::new(),
    };
    let scene = || Scene {
        background: [0; 3],
        layers: drawn(),
    };
    let chain = vec![LayerFilter::Backdrop { crop: None }];
    let mut over = Over::default();
    over.push(&laid(true, true), scene(), Vec::new(), (1.0, 1.0));
    over.push(&laid(true, false), scene(), vec![chain.clone()], (1.0, 1.0));
    over.push(&laid(false, true), scene(), Vec::new(), (1.0, 1.0));
    assert_eq!(over.chains, [vec![], chain.clone(), vec![]]);

    let taken = |take| {
        let (mut under, mut chains) = (scene(), Vec::new());
        over.draw_over(take, &mut under, &mut chains);
        (under.layers.len(), chains)
    };
    assert_eq!(taken(Take::Scene), (3, vec![vec![], vec![], chain.clone()]));
    assert_eq!(taken(Take::Other), (3, vec![]));
    assert_eq!(taken(Take::SceneAlone), (2, vec![vec![], chain]));
    assert_eq!(taken(Take::Both), (2, vec![]));
}

#[test]
fn a_motion_keeps_a_layer_of_both_scenes_and_fades_one_of_a_single_scene() {
    let layers = vec![
        fading(3, true),
        SceneLayer {
            excluded: vec![id(1)],
            ..fading(4, true)
        },
    ];
    let collection = collection(layers);
    // Half opaque: a motion scales what the layer has.
    let opacities = |scene: u64, other: u64, gone: f64| {
        let under = Under {
            scene: id(scene),
            other: Some(id(other)),
            motion: Some(gone),
        };
        let mut track = OverTrack::new(LayerOutput::Stream);
        let shown = track.follow((&collection, 0), PC, Some(under), ms(0));
        let sized = lay(&collection, Some(Size::new(10, 10)));
        let mut over = Over::default();
        for laid in &track.lay_out(shown, ms(0), &sized) {
            let scene = Scene {
                background: [0; 3],
                layers: drawn(),
            };
            over.push(laid, scene, Vec::new(), (1.0, 1.0));
        }
        let mut scene = Scene::default();
        over.draw_over(Take::Scene, &mut scene, &mut Vec::new());
        let drawn = scene.layers.iter().map(|layer| layer.opacity);
        drawn.collect::<Vec<f32>>()
    };
    // To the scene the second layer goes over, then from it.
    assert_eq!(opacities(2, 1, 0.0), [0.5]);
    assert_eq!(opacities(2, 1, 0.25), [0.5, 0.125]);
    assert_eq!(opacities(2, 1, 1.0), [0.5, 0.5]);
    assert_eq!(opacities(1, 2, 0.25), [0.5, 0.375]);
    assert_eq!(opacities(1, 2, 1.0), [0.5]);
}

#[test]
fn without_a_layer_nothing_is_kept_laid_out_or_drawn() {
    let collection = collection(Vec::new());
    let mut track = OverTrack::new(LayerOutput::Stream);
    let sized = lay(&collection, Some(Size::new(10, 10)));
    for frame in 0..3 {
        let shown = track.follow((&collection, 0), PC, UNDER, ms(frame * 16));
        // No memory is asked for: a frame without layers costs nothing.
        assert_eq!((shown.len(), shown.capacity()), (0, 0));
        let laid = track.lay_out(shown, ms(frame * 16), &sized);
        assert_eq!((laid.len(), laid.capacity()), (0, 0));
        assert_eq!(track.switches.capacity(), 0);
        assert!(!track.moving());
        let over = Over::default();
        assert!(over.is_empty());
        let (mut scene, mut chains) = (Scene::default(), Vec::new());
        over.draw_over(Take::Scene, &mut scene, &mut chains);
        over.draw_filtered_over(Take::Both, &mut scene);
        assert_eq!((scene.layers.capacity(), chains.capacity()), (0, 0));
    }
}

#[test]
fn a_layer_an_effect_hides_keeps_the_others_where_they_go_when_filters_fail() {
    use crate::ports::compositor::{EffectProgram, EffectRun};
    let laid = |on_scene, on_other| LaidOver {
        shown: Shown {
            scene: id(3),
            kind: LayerTransitionKind::Cut,
            level: 1.0,
            share: 1.0,
            on_scene,
            on_other,
        },
        list: RenderList {
            canvas: STAGE,
            layers: Vec::new(),
            unsized_sources: Vec::new(),
            undrawn_sources: Vec::new(),
            truncated: false,
        },
        effects: Vec::new(),
    };
    let scene = || Scene {
        background: [0; 3],
        layers: drawn(),
    };
    let program = EffectProgram {
        passes: Vec::new(),
        remembers: None,
        code: Vec::new(),
    };
    let run = EffectRun::new(std::sync::Arc::new(program), [[0.0; 4]; 16]);
    let hiding = LayerFilter::Effect(Box::new(EffectRun { hides: true, ..run }));
    let mut over = Over::default();
    over.push(&laid(true, false), scene(), vec![vec![hiding]], (1.0, 1.0));
    over.push(&laid(false, true), scene(), Vec::new(), (1.0, 1.0));
    let (drawn, chains) = over.take_drawn();
    assert_eq!((drawn.layers.len(), chains.len()), (2, 2));
    // The filters failed: the first layer was left out.
    let left = Scene {
        background: [0; 3],
        layers: drawn.layers[1..].to_vec(),
    };
    let over = over.filtered(left);
    let count = |take| {
        let mut under = Scene::default();
        over.draw_filtered_over(take, &mut under);
        under.layers.len()
    };
    assert_eq!((count(Take::Scene), count(Take::Other)), (0, 1));
}
