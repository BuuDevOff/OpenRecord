//! Tests of the program tracks: what each canvas's outputs compose, frame
//! by frame on 60 fps timestamps, in studio mode on both canvases and out
//! of it.

use std::collections::HashSet;
use std::sync::Arc;

use openrecord_domain::studio::{CanvasTarget, StudioCanvas, Transition};
use openrecord_media_core::{FrameRate, Timestamp};

use super::*;
use crate::services::scene::SceneService;

const PC: StudioCanvas = StudioCanvas::Pc;
const MOBILE: StudioCanvas = StudioCanvas::Mobile;
const FPS: FrameRate = FrameRate::FPS_60;
/// Frames of the default 300 ms fade at 60 fps.
const FADE_FRAMES: i64 = 18;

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
    let studio = StudioService::new(Arc::clone(&scenes));
    Show {
        scenes,
        studio,
        live,
        next,
        other,
    }
}

/// The PC and Mobile tracks and the next frame index, as two canvas
/// loops at the same rate would hold them.
struct Loops {
    tracks: [ProgramTrack; 2],
    frame: i64,
}

impl Loops {
    fn new(studio: &StudioService) -> Self {
        Self {
            tracks: [
                ProgramTrack::new(PC, studio),
                ProgramTrack::new(MOBILE, studio),
            ],
            frame: 0,
        }
    }

    /// The next frame of both canvases, PC first.
    fn step(&mut self, studio: &StudioService) -> [ProgramFrame; 2] {
        let now = FPS.pts(self.frame);
        self.frame += 1;
        [
            self.tracks[0].frame(studio, now),
            self.tracks[1].frame(studio, now),
        ]
    }

    /// `count` frames of both canvases.
    fn run(&mut self, studio: &StudioService, count: i64) -> Vec<[ProgramFrame; 2]> {
        (0..count).map(|_| self.step(studio)).collect()
    }
}

#[test]
fn a_new_track_shows_the_program_and_an_empty_canvas_shows_nothing() {
    let show = show();
    let mut loops = Loops::new(&show.studio);
    assert_eq!(loops.tracks[0].canvas(), PC);
    assert_eq!(loops.tracks[1].canvas(), MOBILE);
    assert_eq!(
        loops.step(&show.studio),
        [ProgramFrame::Scene(show.live); 2]
    );

    let empty = StudioService::new(Arc::new(SceneService::in_memory()));
    let mut track = ProgramTrack::new(PC, &empty);
    assert_eq!(track.frame(&empty, FPS.pts(0)), ProgramFrame::Empty);
    assert_eq!(ProgramFrame::Empty.scenes(), Vec::<SceneId>::new());
}

#[test]
fn a_fade_draws_for_its_duration_in_media_time_then_shows_the_new_program() {
    let show = show();
    let studio = &show.studio;
    let mut loops = Loops::new(studio);
    loops.run(studio, 5);
    studio
        .set_program(CanvasTarget::Both, show.next)
        .expect("a scene switch outside studio mode");
    let start = FPS.pts(loops.frame);
    let frames = loops.run(studio, FADE_FRAMES + 2);
    for (index, pair) in frames.iter().enumerate() {
        for frame in pair {
            if i64::try_from(index).expect("a frame index") < FADE_FRAMES {
                assert_eq!(
                    *frame,
                    ProgramFrame::Transition {
                        from: show.live,
                        to: show.next,
                        transition: Transition::DEFAULT,
                        start,
                    },
                    "frame {index}"
                );
            } else {
                assert_eq!(*frame, ProgramFrame::Scene(show.next), "frame {index}");
            }
        }
    }
    assert!(!loops.tracks[0].is_transitioning());
}

#[test]
fn a_cut_shows_the_new_program_on_the_next_frame() {
    let show = show();
    let studio = &show.studio;
    assert!(studio.set_transition(Transition::CUT));
    let mut loops = Loops::new(studio);
    loops.run(studio, 3);
    studio.set_program(CanvasTarget::Both, show.other).unwrap();
    assert_eq!(loops.step(studio), [ProgramFrame::Scene(show.other); 2]);
    assert!(!loops.tracks[0].is_transitioning());
}

#[test]
fn a_change_made_before_the_track_is_not_replayed() {
    let show = show();
    let studio = &show.studio;
    studio.set_program(CanvasTarget::Both, show.next).unwrap();
    let mut loops = Loops::new(studio);
    assert_eq!(loops.step(studio), [ProgramFrame::Scene(show.next); 2]);
}

/// TASK.md 5.7c: studio mode on both canvases, with a Preview other than
/// the Program on each, makes the outputs compose the Program only. The
/// outputs of a canvas compose at most two scenes on a frame, the
/// outgoing and the incoming Program during a transition, and never the
/// Preview while it waits: studio mode asks the outputs for no capture of
/// the Preview's sources and no encoder session of its own.
#[test]
fn studio_mode_on_both_canvases_never_feeds_the_preview_to_the_outputs() {
    let show = show();
    let studio = &show.studio;
    let mut loops = Loops::new(studio);
    assert!(studio.enter());
    studio
        .set_preview(CanvasTarget::Both, show.next)
        .expect("studio mode is on");
    studio
        .set_preview(CanvasTarget::One(MOBILE), show.other)
        .expect("studio mode is on");
    assert_eq!(studio.preview(PC), Some(show.next));
    assert_eq!(studio.preview(MOBILE), Some(show.other));

    // Preparing the Previews: the outputs show Live on both canvases.
    for pair in loops.run(studio, 120) {
        assert_eq!(pair, [ProgramFrame::Scene(show.live); 2]);
    }

    // Transition on both canvases: each fades to its own Preview.
    let changes = studio.transition(CanvasTarget::Both).unwrap();
    assert_eq!(changes.len(), 2);
    let frames = loops.run(studio, 60);
    let mut composed: [HashSet<SceneId>; 2] = [HashSet::new(), HashSet::new()];
    for pair in &frames {
        for (canvas, frame) in pair.iter().enumerate() {
            let scenes = frame.scenes();
            assert!(scenes.len() <= 2, "{frame:?}");
            composed[canvas].extend(scenes);
        }
    }
    assert_eq!(composed[0], HashSet::from([show.live, show.next]));
    assert_eq!(composed[1], HashSet::from([show.live, show.other]));
    let transitioning = frames
        .iter()
        .filter(|pair| matches!(pair[0], ProgramFrame::Transition { .. }))
        .count();
    assert_eq!(i64::try_from(transitioning).ok(), Some(FADE_FRAMES));
    assert_eq!(
        frames.last().copied(),
        Some([
            ProgramFrame::Scene(show.next),
            ProgramFrame::Scene(show.other)
        ])
    );

    // A new Preview waits off air: nothing on the outputs changes.
    studio
        .set_preview(CanvasTarget::Both, show.live)
        .expect("studio mode is on");
    for pair in loops.run(studio, 60) {
        assert_eq!(
            pair,
            [
                ProgramFrame::Scene(show.next),
                ProgramFrame::Scene(show.other)
            ]
        );
    }

    // Leaving studio mode keeps both Programs on air.
    assert!(studio.leave());
    assert_eq!(
        loops.step(studio),
        [
            ProgramFrame::Scene(show.next),
            ProgramFrame::Scene(show.other)
        ]
    );
}

#[test]
fn a_transition_on_one_canvas_leaves_the_other_on_air() {
    let show = show();
    let studio = &show.studio;
    let mut loops = Loops::new(studio);
    studio.enter();
    studio.set_preview(CanvasTarget::Both, show.next).unwrap();
    studio.transition(CanvasTarget::One(MOBILE)).unwrap();
    for pair in loops.run(studio, FADE_FRAMES + 5) {
        assert_eq!(pair[0], ProgramFrame::Scene(show.live));
    }
    assert!(!loops.tracks[0].is_transitioning());
    assert_eq!(
        loops.step(studio),
        [
            ProgramFrame::Scene(show.live),
            ProgramFrame::Scene(show.next)
        ]
    );
}

#[test]
fn a_change_during_a_transition_starts_from_the_scene_it_was_going_to() {
    let show = show();
    let studio = &show.studio;
    let mut loops = Loops::new(studio);
    studio.enter();
    studio.set_preview(CanvasTarget::Both, show.next).unwrap();
    studio.transition(CanvasTarget::Both).unwrap();
    loops.run(studio, 5);
    assert!(loops.tracks[0].is_transitioning());
    // Live goes back on air halfway, from Next.
    studio.set_preview(CanvasTarget::Both, show.live).unwrap();
    studio.transition(CanvasTarget::Both).unwrap();
    let start = FPS.pts(loops.frame);
    assert_eq!(
        loops.step(studio),
        [ProgramFrame::Transition {
            from: show.next,
            to: show.live,
            transition: Transition::DEFAULT,
            start,
        }; 2]
    );
    let frames = loops.run(studio, FADE_FRAMES);
    assert_eq!(
        frames.last().copied(),
        Some([ProgramFrame::Scene(show.live); 2])
    );
}

#[test]
fn several_changes_between_two_frames_draw_the_last_one() {
    let show = show();
    let studio = &show.studio;
    let mut loops = Loops::new(studio);
    loops.step(studio);
    studio.set_program(CanvasTarget::Both, show.next).unwrap();
    studio.set_program(CanvasTarget::Both, show.other).unwrap();
    let start = FPS.pts(loops.frame);
    assert_eq!(
        loops.step(studio)[0],
        ProgramFrame::Transition {
            from: show.next,
            to: show.other,
            transition: Transition::DEFAULT,
            start,
        }
    );
}

#[test]
fn a_removed_program_gives_way_to_the_active_scene_with_a_cut() {
    let show = show();
    let studio = &show.studio;
    studio.set_program(CanvasTarget::Both, show.next).unwrap();
    let mut loops = Loops::new(studio);
    loops.step(studio);
    show.scenes.remove_scene(show.next).unwrap();
    studio.reconcile();
    let active = show.scenes.active().expect("a scene is left");
    assert_eq!(loops.step(studio), [ProgramFrame::Scene(active); 2]);
}

#[test]
fn the_end_of_a_transition_holds_across_time_bases() {
    let fade = Transition::fade(500).unwrap();
    // 500 ms at 60 fps: complete from frame 30, as the compositor's
    // progress reaches 1 there (ADR-0079).
    assert!(!finished(fade, FPS.pts(0), FPS.pts(29)));
    assert!(finished(fade, FPS.pts(0), FPS.pts(30)));
    // A 90 kHz start and a nanosecond frame, 499.999999 ms and 500 ms on.
    let start = Timestamp::new(9_000, 90_000);
    assert!(!finished(fade, start, Timestamp::from_nanos(599_999_999)));
    assert!(finished(fade, start, Timestamp::from_nanos(600_000_000)));
    // A frame before the start never ends it; a zero time base does.
    assert!(!finished(fade, FPS.pts(10), FPS.pts(9)));
    assert!(finished(fade, Timestamp::new(0, 0), FPS.pts(1)));
    assert!(finished(Transition::CUT, FPS.pts(0), FPS.pts(0)));
    // 23.976 fps: 300 ms is 7.19 frames, so frame 8 ends it.
    let film = FrameRate::FILM;
    assert!(!finished(Transition::DEFAULT, film.pts(0), film.pts(7)));
    assert!(finished(Transition::DEFAULT, film.pts(0), film.pts(8)));
}
