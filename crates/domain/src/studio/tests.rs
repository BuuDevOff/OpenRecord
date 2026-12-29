//! Tests of the studio mode model: every command on each canvas and on
//! both.

use std::time::Duration;

use super::*;

const A: SceneId = SceneId::from_raw(1);
const B: SceneId = SceneId::from_raw(2);
const C: SceneId = SceneId::from_raw(3);

const PC: StudioCanvas = StudioCanvas::Pc;
const MOBILE: StudioCanvas = StudioCanvas::Mobile;

/// The targets the tests run each command with.
const TARGETS: [CanvasTarget; 3] = [
    CanvasTarget::Both,
    CanvasTarget::One(StudioCanvas::Pc),
    CanvasTarget::One(StudioCanvas::Mobile),
];

fn studio_on(program: SceneId) -> Studio {
    let mut studio = Studio::new(Some(program));
    assert!(studio.enter());
    studio
}

fn change(
    canvas: StudioCanvas,
    from: Option<SceneId>,
    to: SceneId,
    t: Transition,
) -> ProgramChange {
    ProgramChange {
        canvas,
        from,
        to: Some(to),
        transition: t,
    }
}

#[test]
fn a_new_studio_is_off_with_both_canvases_on_the_same_program() {
    let studio = Studio::new(Some(A));
    assert!(!studio.is_enabled());
    for canvas in StudioCanvas::ALL {
        assert_eq!(studio.program(canvas), Some(A));
        assert_eq!(studio.preview(canvas), None);
    }
    assert_eq!(studio.transition_value(), Transition::DEFAULT);
    assert_eq!(Studio::default(), Studio::new(None));
}

#[test]
fn canvases_map_to_their_modes_and_targets_include_the_right_ones() {
    assert_eq!(PC.mode(), CanvasMode::Pc);
    assert_eq!(MOBILE.mode(), CanvasMode::Mobile);
    assert_eq!(PC.other(), MOBILE);
    assert_eq!(MOBILE.other(), PC);
    assert_eq!(CanvasTarget::default(), CanvasTarget::Both);
    assert_eq!(
        CanvasTarget::Both.canvases().collect::<Vec<_>>(),
        [PC, MOBILE]
    );
    assert_eq!(CanvasTarget::from(PC).canvases().collect::<Vec<_>>(), [PC]);
    assert_eq!(
        CanvasTarget::from(MOBILE).canvases().collect::<Vec<_>>(),
        [MOBILE]
    );
    assert_eq!(PC.to_string(), "PC canvas");
    assert_eq!(MOBILE.to_string(), "Mobile canvas");
}

#[test]
fn transitions_are_checked() {
    assert_eq!(Transition::default(), Transition::DEFAULT);
    assert_eq!(Transition::DEFAULT.kind(), TransitionKind::Fade);
    assert_eq!(Transition::DEFAULT.duration(), Duration::from_millis(300));
    // A cut ignores its duration.
    let cut = Transition::new(TransitionKind::Cut, 5_000).unwrap();
    assert_eq!(cut, Transition::CUT);
    assert_eq!(cut.duration_ms(), 0);
    assert_eq!(cut.duration(), Duration::ZERO);
    for kind in [TransitionKind::Fade, TransitionKind::Wipe] {
        for ms in [Transition::MIN_MS, 300, Transition::MAX_MS] {
            let t = Transition::new(kind, ms).unwrap();
            assert_eq!((t.kind(), t.duration_ms()), (kind, ms));
        }
        for ms in [0, Transition::MIN_MS - 1, Transition::MAX_MS + 1, u32::MAX] {
            assert_eq!(
                Transition::new(kind, ms),
                Err(StudioError::TransitionDuration(kind))
            );
        }
    }
    assert_eq!(Transition::fade(800).unwrap().kind(), TransitionKind::Fade);
    assert_eq!(Transition::wipe(800).unwrap().kind(), TransitionKind::Wipe);
    assert_eq!(
        Transition::wipe(1).unwrap_err().to_string(),
        "a wipe lasts between 50 and 20000 milliseconds"
    );
}

#[test]
fn errors_map_to_domain_errors_without_names() {
    assert_eq!(
        DomainError::from(StudioError::UnknownScene(SceneId::from_raw(9))),
        DomainError::NotFound("scene 9 does not exist".into())
    );
    assert!(matches!(
        DomainError::from(StudioError::NotInStudioMode),
        DomainError::InvalidStateTransition(_)
    ));
    assert!(matches!(
        DomainError::from(StudioError::InStudioMode),
        DomainError::InvalidStateTransition(_)
    ));
    assert!(matches!(
        DomainError::from(StudioError::TransitionDuration(TransitionKind::Fade)),
        DomainError::InvariantViolated(_)
    ));
}

#[test]
fn set_transition_reports_a_change() {
    let mut studio = Studio::new(Some(A));
    let wipe = Transition::wipe(1_000).unwrap();
    assert!(studio.set_transition(wipe));
    assert!(!studio.set_transition(wipe));
    assert_eq!(studio.transition_value(), wipe);
}

#[test]
fn entering_copies_each_program_into_its_preview_and_is_idempotent() {
    let mut studio = Studio::new(Some(A));
    studio.set_program(MOBILE.into(), B).unwrap();
    assert!(studio.enter());
    assert!(studio.is_enabled());
    assert_eq!(studio.canvas(PC).preview(), Some(A));
    assert_eq!(studio.canvas(MOBILE).preview(), Some(B));
    assert_eq!(studio.canvas(PC).program(), Some(A));
    assert_eq!(studio.canvas(MOBILE).program(), Some(B));
    // A second enter changes nothing, even a Preview picked since.
    studio.set_preview(PC.into(), C).unwrap();
    let before = studio;
    assert!(!studio.enter());
    assert_eq!(studio, before);
}

#[test]
fn leaving_keeps_every_program_and_drops_the_previews() {
    let mut studio = studio_on(A);
    studio.set_preview(MOBILE.into(), B).unwrap();
    studio.transition(MOBILE.into()).unwrap();
    studio.set_preview(CanvasTarget::Both, C).unwrap();
    assert!(studio.leave());
    assert!(!studio.is_enabled());
    // The two canvases had different Programs; both stay on air.
    assert_eq!(studio.program(PC), Some(A));
    assert_eq!(studio.program(MOBILE), Some(B));
    assert_eq!(studio.preview(PC), None);
    assert_eq!(studio.preview(MOBILE), None);
    let before = studio;
    assert!(!studio.leave());
    assert_eq!(studio, before);
}

#[test]
fn set_preview_acts_on_its_targets_only() {
    for target in TARGETS {
        let mut studio = studio_on(A);
        assert_eq!(studio.set_preview(target, B), Ok(true));
        assert_eq!(studio.set_preview(target, B), Ok(false));
        for canvas in StudioCanvas::ALL {
            let expected = if target.includes(canvas) { B } else { A };
            assert_eq!(studio.preview(canvas), Some(expected), "{target:?}");
            // The Program is never touched by the Preview.
            assert_eq!(studio.program(canvas), Some(A), "{target:?}");
        }
    }
}

#[test]
fn set_preview_is_refused_outside_studio_mode() {
    for target in TARGETS {
        let mut studio = Studio::new(Some(A));
        let before = studio;
        assert_eq!(
            studio.set_preview(target, B),
            Err(StudioError::NotInStudioMode)
        );
        assert_eq!(studio, before);
    }
}

#[test]
fn set_program_goes_on_air_outside_studio_mode() {
    for target in TARGETS {
        let mut studio = Studio::new(Some(A));
        let changes = studio.set_program(target, B).unwrap();
        let expected: Vec<_> = target
            .canvases()
            .map(|canvas| change(canvas, Some(A), B, Transition::DEFAULT))
            .collect();
        assert_eq!(changes, expected, "{target:?}");
        for canvas in StudioCanvas::ALL {
            let program = if target.includes(canvas) { B } else { A };
            assert_eq!(studio.program(canvas), Some(program), "{target:?}");
            assert_eq!(studio.preview(canvas), None);
        }
        // The same scene again changes nothing.
        assert_eq!(studio.set_program(target, B), Ok(Vec::new()));
    }
}

#[test]
fn set_program_fills_an_empty_program() {
    let mut studio = Studio::new(None);
    let changes = studio.set_program(CanvasTarget::Both, A).unwrap();
    assert_eq!(
        changes,
        [
            ProgramChange {
                canvas: PC,
                from: None,
                to: Some(A),
                transition: Transition::DEFAULT
            },
            ProgramChange {
                canvas: MOBILE,
                from: None,
                to: Some(A),
                transition: Transition::DEFAULT
            },
        ]
    );
}

#[test]
fn set_program_is_refused_in_studio_mode() {
    for target in TARGETS {
        let mut studio = studio_on(A);
        let before = studio;
        assert_eq!(
            studio.set_program(target, B),
            Err(StudioError::InStudioMode)
        );
        assert_eq!(studio, before);
    }
}

#[test]
fn pick_scene_goes_to_the_preview_in_studio_mode_and_on_air_otherwise() {
    for target in TARGETS {
        let mut studio = studio_on(A);
        assert_eq!(studio.pick_scene(target, B), Vec::new());
        for canvas in StudioCanvas::ALL {
            let preview = if target.includes(canvas) { B } else { A };
            assert_eq!(studio.preview(canvas), Some(preview));
            assert_eq!(studio.program(canvas), Some(A));
        }

        let mut studio = Studio::new(Some(A));
        let changes = studio.pick_scene(target, B);
        assert_eq!(changes.len(), target.canvases().count());
        for canvas in StudioCanvas::ALL {
            let program = if target.includes(canvas) { B } else { A };
            assert_eq!(studio.program(canvas), Some(program));
            assert_eq!(studio.preview(canvas), None);
        }
    }
}

#[test]
fn transition_sends_the_preview_on_air_and_keeps_it_in_the_preview() {
    let fade = Transition::fade(700).unwrap();
    for target in TARGETS {
        let mut studio = studio_on(A);
        studio.set_transition(fade);
        studio.set_preview(CanvasTarget::Both, B).unwrap();
        let changes = studio.transition(target).unwrap();
        let expected: Vec<_> = target
            .canvases()
            .map(|canvas| change(canvas, Some(A), B, fade))
            .collect();
        assert_eq!(changes, expected, "{target:?}");
        for canvas in StudioCanvas::ALL {
            let program = if target.includes(canvas) { B } else { A };
            assert_eq!(studio.program(canvas), Some(program), "{target:?}");
            assert_eq!(studio.preview(canvas), Some(B), "{target:?}");
        }
        // A second Transition has nothing left to send.
        assert_eq!(studio.transition(target), Ok(Vec::new()));
    }
}

#[test]
fn transition_by_default_switches_both_canvases_to_their_own_previews() {
    let mut studio = studio_on(A);
    studio.set_preview(PC.into(), B).unwrap();
    studio.set_preview(MOBILE.into(), C).unwrap();
    let wipe = Transition::wipe(1_500).unwrap();
    studio.set_transition(wipe);
    let changes = studio.transition(CanvasTarget::default()).unwrap();
    assert_eq!(
        changes,
        [
            change(PC, Some(A), B, wipe),
            change(MOBILE, Some(A), C, wipe)
        ]
    );
    assert_eq!(studio.program(PC), Some(B));
    assert_eq!(studio.program(MOBILE), Some(C));
}

#[test]
fn transition_skips_a_canvas_whose_preview_is_on_air() {
    let mut studio = studio_on(A);
    studio.set_preview(MOBILE.into(), B).unwrap();
    let changes = studio.transition(CanvasTarget::Both).unwrap();
    assert_eq!(changes, [change(MOBILE, Some(A), B, Transition::DEFAULT)]);
    assert_eq!(studio.program(PC), Some(A));
}

#[test]
fn transition_with_no_scene_changes_nothing() {
    let mut studio = Studio::new(None);
    studio.enter();
    let before = studio;
    assert_eq!(studio.transition(CanvasTarget::Both), Ok(Vec::new()));
    assert_eq!(studio.swap(CanvasTarget::Both), Ok(Vec::new()));
    assert_eq!(studio, before);
}

#[test]
fn transition_and_swap_are_refused_outside_studio_mode() {
    for target in TARGETS {
        let mut studio = Studio::new(Some(A));
        let before = studio;
        assert_eq!(studio.transition(target), Err(StudioError::NotInStudioMode));
        assert_eq!(studio.swap(target), Err(StudioError::NotInStudioMode));
        assert_eq!(studio, before);
    }
}

#[test]
fn swap_exchanges_preview_and_program_and_a_second_swap_brings_it_back() {
    for target in TARGETS {
        let mut studio = studio_on(A);
        studio.set_preview(CanvasTarget::Both, B).unwrap();
        let changes = studio.swap(target).unwrap();
        let expected: Vec<_> = target
            .canvases()
            .map(|canvas| change(canvas, Some(A), B, Transition::DEFAULT))
            .collect();
        assert_eq!(changes, expected, "{target:?}");
        for canvas in StudioCanvas::ALL {
            let (program, preview) = if target.includes(canvas) {
                (B, A)
            } else {
                (A, B)
            };
            assert_eq!(studio.program(canvas), Some(program), "{target:?}");
            assert_eq!(studio.preview(canvas), Some(preview), "{target:?}");
        }
        let back = studio.swap(target).unwrap();
        assert_eq!(back.len(), target.canvases().count());
        for canvas in StudioCanvas::ALL {
            assert_eq!(studio.program(canvas), Some(A), "{target:?}");
            assert_eq!(studio.preview(canvas), Some(B), "{target:?}");
        }
    }
}

#[test]
fn swap_into_an_empty_program_keeps_the_preview() {
    let mut studio = Studio::new(None);
    studio.enter();
    studio.set_preview(PC.into(), A).unwrap();
    let changes = studio.swap(PC.into()).unwrap();
    assert_eq!(
        changes,
        [ProgramChange {
            canvas: PC,
            from: None,
            to: Some(A),
            transition: Transition::DEFAULT
        }]
    );
    assert_eq!(studio.program(PC), Some(A));
    assert_eq!(studio.preview(PC), Some(A));
    assert_eq!(studio.program(MOBILE), None);
}

#[test]
fn reconcile_repairs_removed_scenes_with_cuts() {
    let mut studio = studio_on(A);
    studio.set_preview(PC.into(), B).unwrap();
    studio.set_preview(MOBILE.into(), C).unwrap();
    studio.transition(MOBILE.into()).unwrap();
    // PC: Program A, Preview B. Mobile: Program C, Preview C.
    // C is removed; the fallback is B.
    let exists = |scene: SceneId| scene != C;
    let changes = studio.reconcile(exists, Some(B));
    assert_eq!(
        changes,
        [ProgramChange {
            canvas: MOBILE,
            from: Some(C),
            to: Some(B),
            transition: Transition::CUT
        }]
    );
    assert_eq!(studio.program(PC), Some(A));
    assert_eq!(studio.preview(PC), Some(B));
    assert_eq!(studio.program(MOBILE), Some(B));
    assert_eq!(studio.preview(MOBILE), Some(B));
    // Nothing left to repair.
    let before = studio;
    assert_eq!(studio.reconcile(exists, Some(B)), Vec::new());
    assert_eq!(studio, before);
}

#[test]
fn reconcile_repairs_a_preview_without_touching_the_program() {
    let mut studio = studio_on(A);
    studio.set_preview(PC.into(), B).unwrap();
    let changes = studio.reconcile(|scene| scene != B, Some(A));
    assert_eq!(changes, Vec::new());
    assert_eq!(studio.preview(PC), Some(A));
    assert_eq!(studio.program(PC), Some(A));
}

#[test]
fn reconcile_with_no_scene_left_empties_everything() {
    let mut studio = studio_on(A);
    let changes = studio.reconcile(|_| false, Some(A));
    assert_eq!(changes.len(), 2);
    assert!(changes
        .iter()
        .all(|c| c.to.is_none() && c.transition == Transition::CUT));
    for canvas in StudioCanvas::ALL {
        assert_eq!(studio.canvas(canvas), CanvasScenes::default());
    }
}

#[test]
fn reconcile_fills_empty_slots_from_the_fallback() {
    // Off: the Programs fill, the Previews stay empty.
    let mut studio = Studio::new(None);
    let changes = studio.reconcile(|_| true, Some(A));
    assert_eq!(changes.len(), 2);
    for canvas in StudioCanvas::ALL {
        assert_eq!(studio.program(canvas), Some(A));
        assert_eq!(studio.preview(canvas), None);
    }
    // On: both fill.
    let mut studio = Studio::new(None);
    studio.enter();
    studio.reconcile(|_| true, Some(A));
    for canvas in StudioCanvas::ALL {
        assert_eq!(studio.program(canvas), Some(A));
        assert_eq!(studio.preview(canvas), Some(A));
    }
}

#[test]
fn a_stinger_has_a_length_and_a_cut_point_within_it() {
    let stinger = Transition::stinger(1_000, 400).unwrap();
    assert_eq!(stinger.kind(), TransitionKind::Stinger);
    assert_eq!(stinger.duration(), Duration::from_secs(1));
    assert_eq!(stinger.cut_point_ms(), Some(400));
    assert_eq!(stinger.cut_point(), Some(Duration::from_millis(400)));
    assert_eq!(TransitionKind::Stinger.to_string(), "stinger");
    assert!(Transition::stinger(1_000, 0).is_ok());
    assert!(Transition::stinger(1_000, 1_000).is_ok());
    assert_eq!(
        Transition::stinger(1_000, 1_001),
        Err(StudioError::StingerCutPoint)
    );
    for ms in [0, Transition::MIN_MS - 1, Transition::MAX_MS + 1] {
        assert_eq!(
            Transition::stinger(ms, 0),
            Err(StudioError::TransitionDuration(TransitionKind::Stinger))
        );
    }
    // Made from its kind alone, a stinger cuts halfway.
    assert_eq!(
        Transition::new(TransitionKind::Stinger, 800).unwrap(),
        Transition::stinger(800, 400).unwrap()
    );
    // The other kinds have no cut point.
    for transition in [
        Transition::CUT,
        Transition::DEFAULT,
        Transition::wipe(900).unwrap(),
    ] {
        assert_eq!(transition.cut_point_ms(), None);
        assert_eq!(transition.cut_point(), None);
    }
    assert!(matches!(
        DomainError::from(StudioError::StingerCutPoint),
        DomainError::InvariantViolated(_)
    ));
    assert_eq!(
        StudioError::StingerCutPoint.to_string(),
        "a stinger's cut point is within its length"
    );
}

#[test]
fn each_canvas_changes_with_its_own_transition() {
    let stinger = Transition::stinger(1_200, 600).unwrap();
    let mut studio = Studio::new(Some(A));
    assert!(studio.set_canvas_transition(CanvasTarget::One(PC), stinger));
    assert!(!studio.set_canvas_transition(CanvasTarget::One(PC), stinger));
    assert_eq!(studio.transition_for(PC), stinger);
    assert_eq!(studio.transition_for(MOBILE), Transition::DEFAULT);
    assert_eq!(studio.transition_value(), stinger);
    // Outside studio mode, a pick goes on air with each canvas's own.
    assert_eq!(
        studio.set_program(CanvasTarget::Both, B).unwrap(),
        [
            change(PC, Some(A), B, stinger),
            change(MOBILE, Some(A), B, Transition::DEFAULT)
        ]
    );
    // In studio mode, a Transition and a Swap do the same.
    studio.enter();
    studio.set_preview(CanvasTarget::Both, C).unwrap();
    assert_eq!(
        studio.transition(CanvasTarget::Both).unwrap(),
        [
            change(PC, Some(B), C, stinger),
            change(MOBILE, Some(B), C, Transition::DEFAULT)
        ]
    );
    assert_eq!(
        studio.swap(CanvasTarget::One(MOBILE)).unwrap_or_default(),
        []
    );
    studio.set_preview(CanvasTarget::Both, A).unwrap();
    assert_eq!(
        studio.swap(CanvasTarget::Both).unwrap(),
        [
            change(PC, Some(C), A, stinger),
            change(MOBILE, Some(C), A, Transition::DEFAULT)
        ]
    );
    // Setting both canvases replaces each one's own.
    let wipe = Transition::wipe(700).unwrap();
    assert!(studio.set_transition(wipe));
    assert_eq!(studio.transition_for(PC), wipe);
    assert_eq!(studio.transition_for(MOBILE), wipe);
    assert!(!studio.set_transition(wipe));
}

#[test]
fn a_canvas_composes_the_program_of_the_studio_canvas_of_its_mode() {
    for canvas in StudioCanvas::ALL {
        assert_eq!(StudioCanvas::of_mode(canvas.mode()), canvas);
    }
    assert_eq!(StudioCanvas::of_mode(CanvasMode::Square), PC);
    assert_eq!(StudioCanvas::of_mode(CanvasMode::Custom), PC);
}

#[test]
fn the_shape_of_a_picture_chooses_its_stage() {
    use crate::canvas::Size;

    for ((width, height), canvas) in [
        ((1920, 1080), StudioCanvas::Pc),
        ((1000, 1000), StudioCanvas::Pc),
        ((1080, 1920), StudioCanvas::Mobile),
        ((1080, 1081), StudioCanvas::Mobile),
    ] {
        assert_eq!(StudioCanvas::of_shape(Size::new(width, height)), canvas);
    }
    for canvas in StudioCanvas::ALL {
        assert_eq!(StudioCanvas::of_shape(canvas.stage()), canvas);
    }
}
