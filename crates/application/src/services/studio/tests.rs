//! Tests of the studio service: every command on both canvases, checked
//! against a real scene service.

use futures::executor::block_on;
use futures::FutureExt;
use openrecord_domain::studio::TransitionKind;

use super::*;

const PC: StudioCanvas = StudioCanvas::Pc;
const MOBILE: StudioCanvas = StudioCanvas::Mobile;
const TARGETS: [CanvasTarget; 3] = [
    CanvasTarget::Both,
    CanvasTarget::One(StudioCanvas::Pc),
    CanvasTarget::One(StudioCanvas::Mobile),
];

/// Three scenes; Live is the scene service's active scene.
struct Show {
    scenes: Arc<SceneService>,
    studio: StudioService,
    live: SceneId,
    next: SceneId,
    other: SceneId,
}

fn show() -> Show {
    let scenes = Arc::new(SceneService::in_memory());
    let live = scenes.add_scene(Some("Live")).unwrap();
    let next = scenes.add_scene(Some("Next")).unwrap();
    let other = scenes.add_scene(Some("Other")).unwrap();
    assert_eq!(scenes.active(), Some(live));
    let studio = StudioService::new(Arc::clone(&scenes));
    Show {
        scenes,
        studio,
        live,
        next,
        other,
    }
}

fn programs(studio: &StudioService) -> [Option<SceneId>; 2] {
    [studio.program(PC), studio.program(MOBILE)]
}

fn previews(studio: &StudioService) -> [Option<SceneId>; 2] {
    [studio.preview(PC), studio.preview(MOBILE)]
}

#[test]
fn both_canvases_start_on_the_active_scene_with_studio_mode_off() {
    let show = show();
    let studio = &show.studio;
    assert!(!studio.is_enabled());
    assert_eq!(programs(studio), [Some(show.live); 2]);
    assert_eq!(previews(studio), [None; 2]);
    assert_eq!(studio.transition_value(), Transition::DEFAULT);
    assert_eq!(studio.last_change(PC), None);
    assert_eq!(studio.revision(), 0);
    assert_eq!(studio.snapshot(), Studio::new(Some(show.live)));
}

#[test]
fn a_studio_over_no_scene_fills_when_a_scene_appears() {
    let scenes = Arc::new(SceneService::in_memory());
    let studio = StudioService::new(Arc::clone(&scenes));
    assert_eq!(programs(&studio), [None; 2]);
    let first = scenes.add_scene(None).unwrap();
    let changes = studio.reconcile();
    assert_eq!(changes.len(), 2);
    assert!(changes
        .iter()
        .all(|c| c.from.is_none() && c.to == Some(first) && c.transition == Transition::CUT));
    assert_eq!(programs(&studio), [Some(first); 2]);
}

#[test]
fn enter_and_leave_are_idempotent_and_leaving_keeps_both_programs() {
    let show = show();
    let studio = &show.studio;
    assert!(studio.enter());
    assert!(!studio.enter());
    assert_eq!(previews(studio), [Some(show.live); 2]);
    studio.set_preview(MOBILE.into(), show.next).unwrap();
    studio.transition(MOBILE.into()).unwrap();
    studio.set_preview(CanvasTarget::Both, show.other).unwrap();
    assert!(studio.leave());
    assert!(!studio.leave());
    assert_eq!(programs(studio), [Some(show.live), Some(show.next)]);
    assert_eq!(previews(studio), [None; 2]);
}

#[test]
fn set_preview_reaches_its_targets_and_never_the_program() {
    for target in TARGETS {
        let show = show();
        let studio = &show.studio;
        assert_eq!(
            studio.set_preview(target, show.next),
            Err(StudioError::NotInStudioMode)
        );
        studio.enter();
        assert_eq!(studio.set_preview(target, show.next), Ok(true));
        assert_eq!(studio.set_preview(target, show.next), Ok(false));
        for canvas in StudioCanvas::ALL {
            let preview = if target.includes(canvas) {
                show.next
            } else {
                show.live
            };
            assert_eq!(studio.preview(canvas), Some(preview), "{target:?}");
            assert_eq!(studio.program(canvas), Some(show.live), "{target:?}");
        }
    }
}

#[test]
fn unknown_scenes_are_refused_and_change_nothing() {
    let show = show();
    let studio = &show.studio;
    let unknown = SceneId::from_raw(999);
    let error = Err(StudioError::UnknownScene(unknown));
    assert_eq!(studio.set_program(CanvasTarget::Both, unknown), error);
    assert_eq!(studio.pick_scene(CanvasTarget::Both, unknown), error);
    studio.enter();
    let before = (studio.snapshot(), studio.revision());
    assert_eq!(
        studio.set_preview(CanvasTarget::Both, unknown),
        Err(StudioError::UnknownScene(unknown))
    );
    assert_eq!((studio.snapshot(), studio.revision()), before);
}

#[test]
fn set_program_goes_on_air_outside_studio_mode_only() {
    for target in TARGETS {
        let show = show();
        let studio = &show.studio;
        let changes = studio.set_program(target, show.next).unwrap();
        assert_eq!(changes.len(), target.canvases().count(), "{target:?}");
        for canvas in StudioCanvas::ALL {
            let program = if target.includes(canvas) {
                show.next
            } else {
                show.live
            };
            assert_eq!(studio.program(canvas), Some(program), "{target:?}");
        }
        studio.enter();
        let before = studio.snapshot();
        assert_eq!(
            studio.set_program(target, show.other),
            Err(StudioError::InStudioMode)
        );
        assert_eq!(studio.snapshot(), before);
    }
}

#[test]
fn pick_scene_follows_the_mode() {
    for target in TARGETS {
        let show = show();
        let studio = &show.studio;
        // Off: on air.
        let changes = studio.pick_scene(target, show.next).unwrap();
        assert_eq!(changes.len(), target.canvases().count());
        // On: the Preview only.
        studio.enter();
        let on_air = programs(studio);
        assert_eq!(studio.pick_scene(target, show.other), Ok(Vec::new()));
        assert_eq!(programs(studio), on_air);
        for canvas in StudioCanvas::ALL {
            if target.includes(canvas) {
                assert_eq!(studio.preview(canvas), Some(show.other), "{target:?}");
            }
        }
    }
}

#[test]
fn transition_sends_each_preview_on_air_with_the_current_transition() {
    let wipe = Transition::wipe(1_200).unwrap();
    for target in TARGETS {
        let show = show();
        let studio = &show.studio;
        assert_eq!(studio.transition(target), Err(StudioError::NotInStudioMode));
        studio.enter();
        assert!(studio.set_transition(wipe));
        studio.set_preview(PC.into(), show.next).unwrap();
        studio.set_preview(MOBILE.into(), show.other).unwrap();
        let changes = studio.transition(target).unwrap();
        assert_eq!(changes.len(), target.canvases().count(), "{target:?}");
        for change in &changes {
            assert_eq!(change.from, Some(show.live));
            assert_eq!(change.transition, wipe);
            assert_eq!(
                studio.last_change(change.canvas).map(|last| last.change),
                Some(*change)
            );
        }
        let expected = |canvas: StudioCanvas, scene: SceneId| {
            if target.includes(canvas) {
                scene
            } else {
                show.live
            }
        };
        assert_eq!(
            programs(studio),
            [
                Some(expected(PC, show.next)),
                Some(expected(MOBILE, show.other))
            ],
            "{target:?}"
        );
        // The Previews keep their scenes.
        assert_eq!(previews(studio), [Some(show.next), Some(show.other)]);
        // Nothing left to send.
        assert_eq!(studio.transition(target), Ok(Vec::new()));
    }
}

#[test]
fn swap_exchanges_preview_and_program() {
    for target in TARGETS {
        let show = show();
        let studio = &show.studio;
        assert_eq!(studio.swap(target), Err(StudioError::NotInStudioMode));
        studio.enter();
        studio.set_preview(CanvasTarget::Both, show.next).unwrap();
        let changes = studio.swap(target).unwrap();
        assert_eq!(changes.len(), target.canvases().count());
        for canvas in StudioCanvas::ALL {
            let (program, preview) = if target.includes(canvas) {
                (show.next, show.live)
            } else {
                (show.live, show.next)
            };
            assert_eq!(studio.program(canvas), Some(program), "{target:?}");
            assert_eq!(studio.preview(canvas), Some(preview), "{target:?}");
        }
    }
}

#[test]
fn a_removed_scene_never_goes_on_air() {
    let show = show();
    let studio = &show.studio;
    studio.enter();
    studio.set_preview(CanvasTarget::Both, show.next).unwrap();
    show.scenes.remove_scene(show.next).unwrap();
    // The Preview was repaired to the active scene before the
    // Transition, which therefore had nothing to send.
    assert_eq!(studio.transition(CanvasTarget::Both), Ok(Vec::new()));
    assert_eq!(programs(studio), [Some(show.live); 2]);
    assert_eq!(previews(studio), [Some(show.live); 2]);
}

#[test]
fn removing_the_program_cuts_to_the_active_scene() {
    let show = show();
    let studio = &show.studio;
    studio.enter();
    studio.set_preview(MOBILE.into(), show.other).unwrap();
    studio.transition(MOBILE.into()).unwrap();
    show.scenes.remove_scene(show.other).unwrap();
    let changes = studio.reconcile();
    assert_eq!(
        changes,
        [ProgramChange {
            canvas: MOBILE,
            from: Some(show.other),
            to: Some(show.live),
            transition: Transition::CUT,
        }]
    );
    assert_eq!(
        studio.last_change(MOBILE),
        Some(LastChange {
            revision: studio.revision(),
            change: changes[0]
        })
    );
    assert_eq!(programs(studio), [Some(show.live); 2]);
    assert_eq!(studio.reconcile(), Vec::new());
}

/// A document of a collection named `name` holding `scenes`, numbered
/// from the first identifier like every new collection.
fn collection_document(name: &str, scenes: &[&str]) -> crate::ports::scenes::SceneDocument {
    let service = SceneService::in_memory();
    service.rename_collection(name).unwrap();
    for scene in scenes {
        service.add_scene(Some(scene)).unwrap();
    }
    service.document()
}

/// Identifiers are per collection (ADR-0129): after a switch, a Program
/// kept by its number would show whatever scene of the new collection
/// has that number. Every Program and Preview goes to the new active
/// scene with a cut, studio mode stays on, and the scenes picked after
/// the switch are kept.
#[test]
fn a_collection_switch_puts_the_new_active_scene_on_air_on_both_canvases() {
    use crate::in_memory::InMemorySceneLibrary;
    use crate::ports::scenes::SceneCollectionLibrary;
    use crate::services::scene::SceneCollections;

    let library = Arc::new(InMemorySceneLibrary::default());
    library
        .create(&collection_document("Gaming", &["Intro", "Game", "Outro"]))
        .unwrap();
    let talk = library
        .create(&collection_document("Talk", &["Desk", "Guest"]))
        .unwrap();
    let collections = SceneCollections::open(library).unwrap().collections;
    let scenes = Arc::clone(collections.service());
    let ids = |names: &[&str]| -> Vec<SceneId> {
        let snapshot = scenes.snapshot();
        names
            .iter()
            .map(|name| {
                snapshot
                    .scenes()
                    .iter()
                    .find(|scene| scene.name == *name)
                    .map(|scene| scene.id)
                    .unwrap()
            })
            .collect()
    };
    let [_, game, outro] = ids(&["Intro", "Game", "Outro"])[..] else {
        unreachable!()
    };
    let studio = StudioService::new(Arc::clone(&scenes));
    studio.enter();
    studio.set_preview(CanvasTarget::Both, game).unwrap();
    studio.transition(CanvasTarget::Both).unwrap();
    studio.set_preview(CanvasTarget::Both, outro).unwrap();
    assert_eq!(programs(&studio), [Some(game); 2]);

    collections.switch(&talk).unwrap();
    let [desk, guest] = ids(&["Desk", "Guest"])[..] else {
        unreachable!()
    };
    // Guest has Game's number: without the repair, Guest would go on air.
    assert_eq!(guest, game);
    assert_eq!(scenes.active(), Some(desk));
    // Before any repair, `{scene}` already names the new active scene.
    assert_eq!(SceneOnAir::scene_on_air(&studio).as_deref(), Some("Desk"));
    let changes = studio.reconcile();
    assert_eq!(
        changes,
        StudioCanvas::ALL.map(|canvas| ProgramChange {
            canvas,
            from: Some(game),
            to: Some(desk),
            transition: Transition::CUT,
        })
    );
    assert!(studio.is_enabled());
    assert_eq!(programs(&studio), [Some(desk); 2]);
    assert_eq!(previews(&studio), [Some(desk); 2]);

    // Repaired once: a scene picked in the new collection stays on air.
    studio.set_preview(CanvasTarget::Both, guest).unwrap();
    studio.transition(CanvasTarget::Both).unwrap();
    assert_eq!(studio.reconcile(), Vec::new());
    assert_eq!(programs(&studio), [Some(guest); 2]);
}

/// `{scene}` names the PC Program, which recordings compose: in studio
/// mode the Preview is not on air, and outside it the Program follows the
/// scenes picked. A removed Program reads as the active scene before any
/// repair, and reading changes nothing.
#[test]
fn the_scene_on_air_is_the_pc_program() {
    let show = show();
    let studio = &show.studio;
    let name = |studio: &StudioService| SceneOnAir::scene_on_air(studio);
    assert_eq!(name(studio).as_deref(), Some("Live"));
    studio.set_program(MOBILE.into(), show.other).unwrap();
    assert_eq!(name(studio).as_deref(), Some("Live"));
    studio.pick_scene(PC.into(), show.next).unwrap();
    assert_eq!(name(studio).as_deref(), Some("Next"));

    studio.enter();
    studio.pick_scene(CanvasTarget::Both, show.other).unwrap();
    assert_eq!(name(studio).as_deref(), Some("Next"));
    studio.transition(CanvasTarget::Both).unwrap();
    assert_eq!(name(studio).as_deref(), Some("Other"));

    show.scenes.remove_scene(show.other).unwrap();
    let before = (studio.snapshot(), studio.revision());
    assert_eq!(name(studio).as_deref(), Some("Live"));
    assert_eq!((studio.snapshot(), studio.revision()), before);

    let empty = StudioService::new(Arc::new(SceneService::in_memory()));
    assert_eq!(name(&empty), None);
}

/// Each canvas has a Program of its own: the file of the Mobile canvas is
/// named after the Mobile one.
#[test]
fn the_scene_on_air_on_each_canvas_is_that_canvas_s_program() {
    let show = show();
    let studio = &show.studio;
    let on = |mode| SceneOnAir::scene_on_air_on(studio, mode);
    studio.set_program(MOBILE.into(), show.other).unwrap();
    assert_eq!(on(CanvasMode::Pc).as_deref(), Some("Live"));
    assert_eq!(on(CanvasMode::Mobile).as_deref(), Some("Other"));
}

#[test]
fn a_refused_command_keeps_the_state_and_its_repair_for_later() {
    let show = show();
    let studio = &show.studio;
    studio.set_program(MOBILE.into(), show.next).unwrap();
    show.scenes.remove_scene(show.next).unwrap();
    let before = (studio.snapshot(), studio.revision());
    // Off: a Transition is refused, and the repair is not applied.
    assert_eq!(
        studio.transition(CanvasTarget::Both),
        Err(StudioError::NotInStudioMode)
    );
    assert_eq!((studio.snapshot(), studio.revision()), before);
    // The next command applies it.
    assert!(studio.enter());
    assert_eq!(programs(studio), [Some(show.live); 2]);
}

#[test]
fn set_transition_is_checked_by_the_domain_and_reported_once() {
    let show = show();
    let studio = &show.studio;
    let fade = Transition::new(TransitionKind::Fade, 2_000).unwrap();
    let revision = studio.revision();
    assert!(studio.set_transition(fade));
    assert!(!studio.set_transition(fade));
    assert_eq!(studio.revision(), revision + 1);
    assert_eq!(studio.transition_value(), fade);
    let changes = studio.set_program(CanvasTarget::Both, show.next).unwrap();
    assert!(changes.iter().all(|c| c.transition == fade));
}

#[test]
fn each_canvas_takes_its_own_transition_and_reports_it_once() {
    let show = show();
    let studio = &show.studio;
    let stinger = Transition::stinger(1_000, 400).unwrap();
    let revision = studio.revision();
    assert!(studio.set_canvas_transition(CanvasTarget::One(MOBILE), stinger));
    assert!(!studio.set_canvas_transition(CanvasTarget::One(MOBILE), stinger));
    assert_eq!(studio.revision(), revision + 1);
    assert_eq!(studio.transition_for(PC), Transition::DEFAULT);
    assert_eq!(studio.transition_for(MOBILE), stinger);
    let changes = studio.set_program(CanvasTarget::Both, show.next).unwrap();
    let by_canvas: Vec<_> = changes.iter().map(|c| (c.canvas, c.transition)).collect();
    assert_eq!(by_canvas, [(PC, Transition::DEFAULT), (MOBILE, stinger)]);
    assert_eq!(
        studio.last_change(MOBILE).unwrap().change.transition,
        stinger
    );
}

#[test]
fn subscribers_wake_once_per_burst_and_not_for_no_op_commands() {
    let show = show();
    let studio = &show.studio;
    let mut subscription = studio.subscribe();
    assert_eq!(subscription.changed().now_or_never(), None);
    // Changes nothing: no wake, no revision.
    assert!(!studio.leave());
    assert_eq!(
        studio.set_program(CanvasTarget::Both, show.live),
        Ok(Vec::new())
    );
    assert_eq!(subscription.changed().now_or_never(), None);
    assert_eq!(studio.revision(), 0);
    studio.enter();
    studio.set_preview(CanvasTarget::Both, show.next).unwrap();
    studio.transition(CanvasTarget::Both).unwrap();
    assert_eq!(
        block_on(subscription.changed()),
        Some(StudioEvent { revision: 3 })
    );
    assert_eq!(subscription.changed().now_or_never(), None);
}

#[test]
fn a_subscription_ends_with_its_service() {
    let show = show();
    let mut subscription = show.studio.subscribe();
    drop(show.studio);
    assert_eq!(block_on(subscription.changed()), None);
}

#[test]
fn the_last_change_is_stamped_with_the_revision_that_made_it() {
    let show = show();
    let studio = &show.studio;
    studio.enter();
    studio.set_preview(PC.into(), show.next).unwrap();
    studio.transition(PC.into()).unwrap();
    let first = studio.last_change(PC).unwrap();
    assert_eq!(first.revision, studio.revision());
    assert_eq!(studio.last_change(MOBILE), None);
    // A Preview pick and a new transition value raise the revision, not
    // the stamp.
    studio.set_preview(PC.into(), show.live).unwrap();
    studio.set_transition(Transition::CUT);
    assert!(studio.revision() > first.revision);
    assert_eq!(studio.last_change(PC).unwrap().revision, first.revision);
    // Back and forth: the same change as the first gets a new stamp.
    studio.transition(PC.into()).unwrap();
    studio.set_transition(first.change.transition);
    studio.set_preview(PC.into(), show.next).unwrap();
    studio.transition(PC.into()).unwrap();
    let again = studio.last_change(PC).unwrap();
    assert_eq!(again.change, first.change);
    assert!(again.revision > first.revision);
}

#[test]
fn the_names_of_the_scenes_follow_every_change_of_them() {
    use crate::ports::scene_names::SceneNames;

    let show = show();
    let studio = &show.studio;
    let now = SceneNames::now(studio);
    assert_eq!(now.active.as_deref(), Some("Live"));
    assert_eq!(now.names, ["Live", "Next", "Other"]);
    let before = SceneNames::revision(studio);
    studio.enter();
    studio.set_preview(PC.into(), show.next).unwrap();
    studio.transition(PC.into()).unwrap();
    assert_ne!(SceneNames::revision(studio), before);
    assert_eq!(SceneNames::now(studio).active.as_deref(), Some("Next"));
    let before = SceneNames::revision(studio);
    show.scenes.rename_scene(show.next, "Break").unwrap();
    assert_ne!(SceneNames::revision(studio), before);
    assert_eq!(SceneNames::now(studio).active.as_deref(), Some("Break"));
}
