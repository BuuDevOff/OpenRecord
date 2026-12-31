use super::*;
use crate::scene::{render_list, ColorCorrection, SourceFilter};
use crate::source::{Source, SourceKindTag};

const STAGE: Size = Size::new(1920, 1080);

fn source(id: u64, name: &str) -> Source {
    Source::new(
        SourceId::from_raw(id),
        name,
        SourceKindTag::Color.default_kind(),
    )
}

fn placed(id: u64, content: ItemContent) -> SceneItem {
    SceneItem::new(SceneItemId::from_raw(id), content)
}

fn of_source(id: u64, source: u64) -> SceneItem {
    placed(id, ItemContent::Source(SourceId::from_raw(source)))
}

/// Scene 10 holds the camera, hidden, moved and filtered, and a group of the
/// game and of scene 20, which shows the logo.
fn collection() -> SceneCollection {
    let mut camera = of_source(11, 1);
    camera.visible = false;
    camera.opacity = 0.25;
    camera.transform.position = Vec2::new(500.0, 400.0);
    camera.filters = vec![SourceFilter::ColorCorrection(ColorCorrection::default())];
    camera.timeline = Some(crate::scene::Timeline::new());
    let mut group = placed(
        12,
        ItemContent::Group(vec![
            of_source(13, 2),
            placed(14, ItemContent::Scene(SceneId::from_raw(20))),
        ]),
    );
    group.transform.position = Vec2::new(40.0, 30.0);
    let mut main = Scene::new(SceneId::from_raw(10), "Main");
    main.items = vec![camera, group];
    let mut logo = Scene::new(SceneId::from_raw(20), "Logo");
    logo.items = vec![of_source(21, 3)];
    SceneCollection::from_parts(
        "Mine".to_owned(),
        vec![source(1, "Camera"), source(2, "Game"), source(3, "Logo")],
        vec![main, logo],
    )
    .expect("a valid collection")
}

const CAMERA: SourceTarget = SourceTarget::FilteredSource {
    scene: SceneId::from_raw(10),
    item: SceneItemId::from_raw(11),
};
const GROUP: SourceTarget = SourceTarget::Group {
    scene: SceneId::from_raw(10),
    item: SceneItemId::from_raw(12),
};

/// The sources drawn of `target`, by identifier.
fn drawn(target: SourceTarget) -> Vec<u64> {
    let (scene, alone) = target.picture(&collection(), STAGE).expect("it is there");
    let list = render_list(&alone, scene, STAGE, &|_| Some(Size::new(640, 480))).expect("laid out");
    list.sources().map(SourceId::get).collect()
}

#[test]
fn a_source_is_shown_whole_and_alone_whatever_its_scene_does_with_it() {
    let (scene, alone) = CAMERA.picture(&collection(), STAGE).expect("it is there");
    let [item] = alone.scene(scene).expect("its scene").items.as_slice() else {
        panic!("one item");
    };
    assert!(item.visible);
    assert!((item.opacity - 1.0).abs() < f32::EPSILON);
    assert_eq!(item.filters.len(), 1);
    assert!(item.timeline.is_none(), "it does not move as in its scene");
    // 640 × 480 in 1920 × 1080: as high as the stage, in its middle.
    let matrix = item.transform.matrix((640.0, 480.0));
    let corner = matrix.apply(crate::scene::PointF { x: 0.0, y: 0.0 });
    let end = matrix.apply(crate::scene::PointF { x: 640.0, y: 480.0 });
    assert_eq!(
        (corner.x, corner.y, end.x, end.y),
        (240.0, 0.0, 1680.0, 1080.0)
    );
    assert_eq!(drawn(CAMERA), [1]);
}

#[test]
fn a_source_keeps_its_identifier_and_settings() {
    let kept = collection();
    let (_, alone) = CAMERA.picture(&kept, STAGE).expect("it is there");
    assert_eq!(alone.sources(), kept.sources());
}

#[test]
fn a_source_without_filters_has_none() {
    let target = SourceTarget::Source(SourceId::from_raw(1));
    let (scene, alone) = target.picture(&collection(), STAGE).expect("it is there");
    let item = &alone.scene(scene).expect("its scene").items[0];
    assert_eq!(item.filters, []);
    assert_eq!(drawn(target), [1]);
}

#[test]
fn a_group_keeps_its_place_its_members_and_the_scenes_they_nest() {
    let (scene, alone) = GROUP.picture(&collection(), STAGE).expect("it is there");
    let item = &alone.scene(scene).expect("its scene").items[0];
    assert_eq!(item.transform.position, Vec2::new(40.0, 30.0));
    assert_eq!(drawn(GROUP), [2, 3]);
}

#[test]
fn a_scene_is_shown_as_it_is() {
    let target = SourceTarget::Scene(SceneId::from_raw(20));
    let (scene, alone) = target.picture(&collection(), STAGE).expect("it is there");
    assert_eq!((scene.get(), alone), (20, collection()));
}

#[test]
fn what_is_gone_has_no_picture_and_no_name() {
    let kept = collection();
    let gone = [
        SourceTarget::Source(SourceId::from_raw(9)),
        SourceTarget::Scene(SceneId::from_raw(9)),
        // A source is not a group, nor a group a source.
        SourceTarget::Group {
            scene: SceneId::from_raw(10),
            item: SceneItemId::from_raw(11),
        },
        SourceTarget::FilteredSource {
            scene: SceneId::from_raw(10),
            item: SceneItemId::from_raw(12),
        },
    ];
    for target in gone {
        assert!(target.picture(&kept, STAGE).is_none(), "{target:?}");
        assert_eq!(target.name_in(&kept), None, "{target:?}");
    }
    assert_eq!(CAMERA.name_in(&kept), Some("Camera"));
}

#[test]
fn an_encoder_is_asked_only_for_what_it_may_make() {
    let good = SourceVideo::default();
    assert!(good.is_valid());
    let bad = [
        SourceVideo {
            size: Size::new(1921, 1080),
            ..good
        },
        SourceVideo {
            frame_rate: FrameRate { num: 0, den: 1 },
            ..good
        },
        SourceVideo {
            rate: SourceRate::Kbps(10),
            ..good
        },
        SourceVideo {
            encoder: EncoderPlace::Processor,
            codec: StreamCodec::Hevc,
            ..good
        },
    ];
    for video in bad {
        assert!(!video.is_valid(), "{video:?}");
    }
}
