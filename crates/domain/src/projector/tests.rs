use super::*;
use crate::canvas::CanvasSet;

const PC: CanvasId = CanvasId::from_raw(1);
const MOBILE: CanvasId = CanvasId::from_raw(2);
const INTRO: SceneId = SceneId::from_raw(10);
const GONE: SceneId = SceneId::from_raw(99);

fn screen(key: &str, x: i32, primary: bool) -> Screen {
    Screen {
        key: ScreenKey::new(key),
        bounds: ScreenBounds {
            x,
            y: 0,
            width: 1920,
            height: 1080,
        },
        primary,
    }
}

fn screens() -> Vec<Screen> {
    vec![screen("a", 0, true), screen("b", 1920, false)]
}

fn scenes(scene: SceneId) -> bool {
    scene == INTRO
}

#[test]
fn a_projector_opens_on_a_connected_screen_for_an_enabled_canvas() {
    let mut projectors = Projectors::new();
    let set = CanvasSet::standard();
    let opened = projectors
        .open(
            ProjectorSource::Canvas(PC),
            &ScreenKey::new("b"),
            &screens(),
            &set,
            &scenes,
        )
        .unwrap();
    assert_eq!(opened.replaced, None);
    assert_eq!(opened.projector.source, ProjectorSource::Canvas(PC));
    assert_eq!(
        projectors.open_projectors(),
        std::slice::from_ref(&opened.projector)
    );
    assert_eq!(
        projectors.on_screen(&ScreenKey::new("b")),
        Some(&opened.projector)
    );
    assert_eq!(projectors.projected_canvases(), vec![PC]);
}

#[test]
fn refused_opens_change_nothing() {
    let mut projectors = Projectors::new();
    let mut set = CanvasSet::standard();
    set.set_enabled(MOBILE, false).unwrap();
    let b = ScreenKey::new("b");
    let cases = [
        (
            ProjectorSource::Canvas(PC),
            ScreenKey::new("unplugged"),
            ProjectorError::ScreenNotConnected,
        ),
        (
            ProjectorSource::Canvas(CanvasId::from_raw(7)),
            b.clone(),
            ProjectorError::UnknownCanvas,
        ),
        (
            ProjectorSource::Canvas(MOBILE),
            b.clone(),
            ProjectorError::CanvasDisabled,
        ),
        (
            ProjectorSource::Scene {
                scene: GONE,
                canvas: PC,
            },
            b.clone(),
            ProjectorError::UnknownScene,
        ),
    ];
    for (source, key, error) in cases {
        assert_eq!(
            projectors.open(source, &key, &screens(), &set, &scenes),
            Err(error)
        );
    }
    assert_eq!(projectors.open_projectors().len(), 0);
    // The refusals took no identifier: the first projector is number 1.
    let opened = projectors
        .open(ProjectorSource::Canvas(PC), &b, &screens(), &set, &scenes)
        .unwrap();
    assert_eq!(opened.projector.id, ProjectorId::from_raw(1));
}

#[test]
fn a_second_projector_on_a_screen_replaces_the_first() {
    let mut projectors = Projectors::new();
    let set = CanvasSet::standard();
    let b = ScreenKey::new("b");
    let first = projectors
        .open(ProjectorSource::Canvas(PC), &b, &screens(), &set, &scenes)
        .unwrap()
        .projector;
    let scene = ProjectorSource::Scene {
        scene: INTRO,
        canvas: MOBILE,
    };
    let second = projectors
        .open(scene, &b, &screens(), &set, &scenes)
        .unwrap();
    assert_eq!(second.replaced, Some(first.clone()));
    assert_ne!(second.projector.id, first.id);
    assert_eq!(projectors.open_projectors(), &[second.projector]);
    assert_eq!(projectors.projected_canvases(), vec![MOBILE]);
}

#[test]
fn projectors_on_two_screens_stay_open_together() {
    let mut projectors = Projectors::new();
    let set = CanvasSet::standard();
    for (key, canvas) in [("a", PC), ("b", PC)] {
        projectors
            .open(
                ProjectorSource::Canvas(canvas),
                &ScreenKey::new(key),
                &screens(),
                &set,
                &scenes,
            )
            .unwrap();
    }
    assert_eq!(projectors.open_projectors().len(), 2);
    // One canvas projected twice is drawn once.
    assert_eq!(projectors.projected_canvases(), vec![PC]);
}

#[test]
fn closing_returns_the_projector_once() {
    let mut projectors = Projectors::new();
    let set = CanvasSet::standard();
    let id = projectors
        .open(
            ProjectorSource::Canvas(PC),
            &ScreenKey::new("a"),
            &screens(),
            &set,
            &scenes,
        )
        .unwrap()
        .projector
        .id;
    assert_eq!(projectors.close(id).map(|projector| projector.id), Some(id));
    assert_eq!(projectors.close(id), None);
    assert_eq!(projectors.projected_canvases().len(), 0);
}

#[test]
fn reconcile_closes_what_can_no_longer_be_shown() {
    let mut projectors = Projectors::new();
    let mut set = CanvasSet::standard();
    let extra = set
        .add("Square", set.get(PC).unwrap().settings(), true)
        .unwrap();
    let all = vec![
        screen("a", 0, true),
        screen("b", 1920, false),
        screen("c", 3840, false),
        screen("d", 5760, false),
    ];
    let open = |projectors: &mut Projectors, source, key: &str, set: &CanvasSet| {
        projectors
            .open(source, &ScreenKey::new(key), &all, set, &scenes)
            .unwrap()
            .projector
    };
    let kept = open(&mut projectors, ProjectorSource::Canvas(PC), "a", &set);
    let unplugged = open(&mut projectors, ProjectorSource::Canvas(PC), "b", &set);
    let disabled = open(&mut projectors, ProjectorSource::Canvas(MOBILE), "c", &set);
    let removed = open(
        &mut projectors,
        ProjectorSource::Scene {
            scene: INTRO,
            canvas: extra,
        },
        "d",
        &set,
    );

    // Nothing changed: nothing closes.
    assert_eq!(projectors.reconcile(&all, &set, &scenes).len(), 0);

    set.set_enabled(MOBILE, false).unwrap();
    set.remove(extra).unwrap();
    let left = vec![
        screen("a", 0, true),
        screen("c", 3840, false),
        all[3].clone(),
    ];
    let closed = projectors.reconcile(&left, &set, &scenes);
    assert_eq!(
        closed,
        vec![
            (unplugged, CloseReason::ScreenGone),
            (disabled, CloseReason::CanvasDisabled),
            (removed, CloseReason::CanvasGone),
        ]
    );
    assert_eq!(projectors.open_projectors(), &[kept]);
}

#[test]
fn reconcile_closes_a_scene_projector_whose_scene_was_removed() {
    let mut projectors = Projectors::new();
    let set = CanvasSet::standard();
    let scene = projectors
        .open(
            ProjectorSource::Scene {
                scene: INTRO,
                canvas: PC,
            },
            &ScreenKey::new("b"),
            &screens(),
            &set,
            &scenes,
        )
        .unwrap()
        .projector;
    let closed = projectors.reconcile(&screens(), &set, &|_| false);
    assert_eq!(closed, vec![(scene, CloseReason::SceneGone)]);
}

#[test]
fn identifiers_are_never_reused() {
    let mut projectors = Projectors::new();
    let set = CanvasSet::standard();
    let mut seen = Vec::new();
    for _ in 0..5 {
        let id = projectors
            .open(
                ProjectorSource::Canvas(PC),
                &ScreenKey::new("a"),
                &screens(),
                &set,
                &scenes,
            )
            .unwrap()
            .projector
            .id;
        assert!(!seen.contains(&id));
        seen.push(id);
        projectors.close(id);
    }
}

#[test]
fn screens_are_named_by_position_never_by_key() {
    let primary = screen("\\\\.\\DISPLAY1", 0, true);
    let other = screen("\\\\.\\DISPLAY2", 1920, false);
    assert_eq!(
        screen_label(0, &primary),
        "Display 1 (1920 × 1080, primary)"
    );
    assert_eq!(screen_label(1, &other), "Display 2 (1920 × 1080)");
    assert!(!format!("{primary:?}").contains("DISPLAY"));
}
