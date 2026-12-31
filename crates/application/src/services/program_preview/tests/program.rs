//! A preview that follows a canvas's Program, the stinger drawn over a
//! Program change, and its fades and wipes drawn mixed (TASK.md 5.7a,
//! 5.7b; ADR-0141, ADR-0195).

use openrecord_domain::ids::SceneId;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas, Transition};
use openrecord_media_core::MediaClock;

use super::*;
use crate::ports::compositor::{
    BlendMode, PreviewTransition, PreviewTransitionRenderer, StingerMoment, StingerOverlay,
};
use crate::services::studio::StudioService;

/// Media time set by the test.
#[derive(Debug, Default)]
struct Clock(Mutex<i64>);

impl Clock {
    fn set_ms(&self, ms: i64) {
        *self.0.lock().unwrap() = ms * 1_000_000;
    }
}

impl MediaClock for Clock {
    fn now(&self) -> Timestamp {
        Timestamp::from_nanos(*self.0.lock().unwrap())
    }
}

/// A one-second stinger of 3 × 3 frames cutting at 500 ms; the frame is
/// as many pixels wide as tenths of a second have passed, plus one.
struct Stinger;

impl StingerOverlay for Stinger {
    fn moment(&self, start: Timestamp, now: Timestamp) -> Result<StingerMoment, CompositorError> {
        let elapsed = now.as_nanos().unwrap() - start.as_nanos().unwrap();
        let tenths = u32::try_from(elapsed / 100_000_000).unwrap();
        Ok(StingerMoment {
            overlay: (elapsed < 1_000_000_000).then(|| frame(tenths + 1, 3)),
            incoming: elapsed >= 500_000_000,
        })
    }
}

struct Studio {
    f: Fixture,
    second: SceneId,
    service: Arc<StudioService>,
    clock: Arc<Clock>,
    preview: ProgramPreviewService,
}

/// The fixture's scene with one colour, a second scene with three, a
/// studio over them and a preview of the PC canvas's Program.
fn studio(transition: Transition) -> Studio {
    let f = fixture();
    let color = SourceKindTag::Color.default_kind();
    f.scenes.add_source(f.scene, color.clone(), None).unwrap();
    let second = f.scenes.add_scene(Some("Second")).unwrap();
    for _ in 0..3 {
        f.scenes.add_source(second, color.clone(), None).unwrap();
    }
    let studio = Arc::new(StudioService::new(Arc::clone(&f.scenes)));
    studio.set_canvas_transition(CanvasTarget::Both, transition);
    let clock = Arc::new(Clock::default());
    let preview = ProgramPreviewService::new(
        Arc::clone(&f.scenes),
        PreviewPorts {
            capture: Some(Arc::clone(&f.capture) as Arc<dyn VideoCapturePort>),
            capture_unavailable: "No capture here.".into(),
            images: Arc::clone(&f.images) as Arc<dyn StillImageLoader>,
            renderer: Arc::clone(&f.renderer) as Arc<dyn PreviewRenderer>,
        },
        PreviewConfig {
            frame_rate: FrameRate { num: 200, den: 1 },
            ..PreviewConfig::DEFAULT
        },
    )
    .with_program(
        Arc::clone(&studio),
        StudioCanvas::Pc,
        Arc::clone(&clock) as Arc<dyn MediaClock>,
    );
    Studio {
        f,
        second,
        service: studio,
        clock,
        preview,
    }
}

/// Wait for a frame drawn from `scene` with `layers` layers, and return
/// the last of them.
fn drawn_from(s: &Studio, scene: SceneId, layers: usize) -> Scene {
    wait_for("the frame", || {
        s.preview
            .drawn()
            .is_some_and(|drawn| drawn.scene == Some(scene))
            && s.f
                .renderer
                .last()
                .is_some_and(|(drawn, ..)| drawn.layers.len() == layers)
    });
    s.f.renderer.last().unwrap().0
}

#[test]
fn a_stinger_plays_over_the_outgoing_then_the_incoming_program() {
    let s = studio(Transition::stinger(1_000, 500).unwrap());
    s.preview.set_stinger(Some(Arc::new(Stinger)));
    s.preview.start(192, 108);
    drawn_from(&s, s.f.scene, 1);

    s.clock.set_ms(10);
    s.service.pick_scene(CanvasTarget::Both, s.second).unwrap();
    // Before the cut point: the outgoing Program under the stinger frame,
    // which covers the whole canvas (1920 × 1080 drawn at 192 × 108).
    let scene = drawn_from(&s, s.f.scene, 2);
    let (_, sources, ..) = s.f.renderer.last().unwrap();
    let overlay = scene.layers[1];
    assert_eq!(overlay.source, sources - 1);
    assert!(close(overlay.rect.x, 0.0) && close(overlay.rect.y, 0.0));
    assert!(close(overlay.rect.width, 192.0) && close(overlay.rect.height, 108.0));
    assert_eq!(overlay.blend, BlendMode::Normal);

    // From the cut point on: the incoming Program under it.
    s.clock.set_ms(610);
    drawn_from(&s, s.second, 4);

    // Once it has played: the incoming Program alone, drawn again
    // without the stinger even though nothing else changed.
    s.clock.set_ms(1_010);
    drawn_from(&s, s.second, 3);
    s.preview.stop();
}

#[test]
fn a_fade_and_a_stinger_without_frames_show_as_a_cut() {
    for transition in [
        Transition::fade(1_000).unwrap(),
        Transition::stinger(1_000, 500).unwrap(),
    ] {
        let s = studio(transition);
        s.preview.start(192, 108);
        drawn_from(&s, s.f.scene, 1);
        s.clock.set_ms(10);
        s.service.pick_scene(CanvasTarget::Both, s.second).unwrap();
        drawn_from(&s, s.second, 3);
        // Not drawn on every tick of the transition: a tick is 5 ms, and
        // the drawing stops. One frame more may come first, when the
        // preview looked between the change of the scenes and the studio's.
        wait_for("the drawing to stop", || {
            let count = s.f.renderer.count();
            std::thread::sleep(Duration::from_millis(30));
            s.f.renderer.count() == count
        });
        s.preview.stop();
    }
}

#[test]
fn the_program_is_shown_and_not_the_active_scene_in_studio_mode() {
    let s = studio(Transition::CUT);
    s.preview.start(192, 108);
    drawn_from(&s, s.f.scene, 1);
    // In studio mode a picked scene goes to the Preview: the Program,
    // and so this preview, stays on the first scene.
    s.service.enter();
    s.f.scenes.set_active(s.second).unwrap();
    s.service.pick_scene(CanvasTarget::Both, s.second).unwrap();
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(s.preview.drawn().unwrap().scene, Some(s.f.scene));
    // The Transition sends it to the Program.
    s.service.transition(CanvasTarget::Both).unwrap();
    drawn_from(&s, s.second, 3);
    s.preview.stop();
}

/// What one transition frame was asked for: the layer counts of the
/// outgoing and incoming scenes, the transition, its start and now, the
/// canvas a wipe crosses, the source count and the preview size.
type Mixed = (
    usize,
    usize,
    Transition,
    Timestamp,
    Timestamp,
    (u32, u32),
    usize,
    (u32, u32),
);

/// Records the transition frames it is asked to draw; fails them all when
/// `fail` is set.
#[derive(Default)]
struct Mixer {
    frames: Mutex<Vec<Mixed>>,
    fail: bool,
    rests: AtomicUsize,
}

impl Mixer {
    fn count(&self) -> usize {
        self.frames.lock().unwrap().len()
    }

    fn last(&self) -> Option<Mixed> {
        self.frames.lock().unwrap().last().copied()
    }
}

impl PreviewTransitionRenderer for Mixer {
    fn render_transition(
        &self,
        frame: &PreviewTransition<'_>,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CompositorError> {
        self.frames.lock().unwrap().push((
            frame.from.layers.len(),
            frame.to.layers.len(),
            frame.transition,
            frame.start,
            frame.now,
            frame.canvas,
            sources.len(),
            (width, height),
        ));
        if self.fail {
            return Err(CompositorError::Unsupported("no mixing here".into()));
        }
        Ok(vec![0; (width * height * 4) as usize])
    }

    fn rest(&self) {
        self.rests.fetch_add(1, Ordering::SeqCst);
    }
}

/// The studio of `transition` with its preview drawing transitions with
/// `mixer`.
fn mixing(transition: Transition, mixer: &Arc<Mixer>) -> Studio {
    let mut s = studio(transition);
    s.preview = s
        .preview
        .with_transitions(Arc::clone(mixer) as Arc<dyn PreviewTransitionRenderer>);
    s
}

#[test]
fn a_fade_is_drawn_mixed_on_every_tick_then_the_incoming_program_alone() {
    let fade = Transition::fade(1_000).unwrap();
    let mixer = Arc::new(Mixer::default());
    let s = mixing(fade, &mixer);
    // Taller than the canvas: the canvas is drawn 192 × 108 at the top.
    s.preview.start(192, 150);
    drawn_from(&s, s.f.scene, 1);
    let plain = s.f.renderer.count();

    s.clock.set_ms(10);
    s.service.pick_scene(CanvasTarget::Both, s.second).unwrap();
    wait_for("a mixed frame", || mixer.count() > 0);
    let (from, to, transition, start, now, canvas, sources, size) = mixer.last().unwrap();
    assert_eq!((from, to), (1, 3), "the outgoing then the incoming Program");
    assert_eq!(transition, fade);
    assert_eq!(start, Timestamp::from_nanos(10_000_000));
    assert_eq!(now, start);
    assert_eq!(canvas, (192, 108));
    assert_eq!(sources, 4, "the sources of both scenes, once each");
    assert_eq!(size, (192, 150));
    wait_for("the incoming scene published", || {
        s.preview.drawn().unwrap().scene == Some(s.second)
    });
    // Every tick draws while it mixes, though nothing else changes, and
    // the frozen renderer draws none of it.
    let count = mixer.count();
    s.clock.set_ms(510);
    wait_for("more mixed frames", || mixer.count() >= count + 3);
    assert_eq!(mixer.last().unwrap().4, Timestamp::from_nanos(510_000_000));
    assert_eq!(s.f.renderer.count(), plain);
    assert_eq!(mixer.rests.load(Ordering::SeqCst), 0, "not while it mixes");

    // Once it ends: the incoming Program alone, drawn once.
    s.clock.set_ms(1_010);
    drawn_from(&s, s.second, 3);
    let count = mixer.count();
    let drawn = s.f.renderer.count();
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(mixer.count(), count);
    assert_eq!(s.f.renderer.count(), drawn);
    // What mixes let its canvases go, once.
    assert_eq!(mixer.rests.load(Ordering::SeqCst), 1);
    s.preview.stop();
}

#[test]
fn a_wipe_is_mixed_and_a_stinger_never_is() {
    let wipe = Transition::wipe(1_000).unwrap();
    let mixer = Arc::new(Mixer::default());
    let s = mixing(wipe, &mixer);
    s.preview.start(192, 108);
    drawn_from(&s, s.f.scene, 1);
    s.clock.set_ms(10);
    s.service.pick_scene(CanvasTarget::Both, s.second).unwrap();
    wait_for("a mixed frame", || mixer.count() > 0);
    assert_eq!(mixer.last().unwrap().2, wipe);
    s.preview.stop();

    // A stinger without frames stays a cut, drawn once.
    let mixer = Arc::new(Mixer::default());
    let s = mixing(Transition::stinger(1_000, 500).unwrap(), &mixer);
    s.preview.start(192, 108);
    drawn_from(&s, s.f.scene, 1);
    s.clock.set_ms(10);
    s.service.pick_scene(CanvasTarget::Both, s.second).unwrap();
    drawn_from(&s, s.second, 3);
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(mixer.count(), 0);
    s.preview.stop();
}

#[test]
fn a_transition_that_cannot_be_drawn_shows_as_a_cut_and_says_why() {
    let mixer = Arc::new(Mixer {
        fail: true,
        ..Mixer::default()
    });
    let s = mixing(Transition::fade(1_000).unwrap(), &mixer);
    s.preview.start(192, 108);
    drawn_from(&s, s.f.scene, 1);
    s.clock.set_ms(10);
    s.service.pick_scene(CanvasTarget::Both, s.second).unwrap();
    drawn_from(&s, s.second, 3);
    assert!(mixer.count() > 0);
    let PreviewStatus::Running { problem, .. } = s.preview.status() else {
        panic!("not running");
    };
    assert_eq!(
        problem.as_deref(),
        Some("The transition could not be drawn.")
    );
    // Once it ends, the problem goes with it.
    s.clock.set_ms(1_010);
    wait_for("no problem", || {
        matches!(
            s.preview.status(),
            PreviewStatus::Running { problem: None, .. }
        )
    });
    s.preview.stop();
}

#[test]
fn the_outgoing_scenes_capture_stays_open_while_it_is_mixed() {
    let mixer = Arc::new(Mixer::default());
    let s = mixing(Transition::fade(1_000).unwrap(), &mixer);
    let display = SourceKind::Display {
        target: Some(CaptureTarget {
            key: DISPLAY_KEY.into(),
            label: "Display one".into(),
        }),
        cursor: false,
    };
    s.f.scenes.add_source(s.f.scene, display, None).unwrap();
    s.preview.start(192, 108);
    wait_for("the capture", || s.f.capture.opened() == 1);
    s.f.capture.push(1920, 1080);
    drawn_from(&s, s.f.scene, 2);

    // Only the outgoing scene shows the display: mixing it keeps it open
    // and drawn.
    s.clock.set_ms(10);
    s.service.pick_scene(CanvasTarget::Both, s.second).unwrap();
    wait_for("mixed frames", || mixer.count() >= 3);
    let (from, to, ..) = mixer.last().unwrap();
    assert_eq!((from, to), (2, 3));
    assert!(!s.f.capture.stopped());

    // Once the fade ends, nothing shows it any more.
    s.clock.set_ms(1_010);
    wait_for("the capture to close", || s.f.capture.stopped());
    assert_eq!(s.f.capture.opened(), 1);
    s.preview.stop();
}

/// In studio mode the Program view draws the Program as it was taken:
/// an edit of the scene on air, made in the Preview, shows with the next
/// Transition only, though that Transition changes no scene (ADR-0273).
#[test]
fn an_edit_made_in_the_preview_shows_in_the_program_with_the_transition_only() {
    let s = studio(Transition::CUT);
    s.preview.start(192, 108);
    drawn_from(&s, s.f.scene, 1);
    s.service.enter();
    let color = SourceKindTag::Color.default_kind();
    s.f.scenes.add_source(s.f.scene, color, None).unwrap();
    let edited = s.f.scenes.revision();
    wait_for("the edit seen", || {
        s.preview
            .drawn()
            .is_some_and(|drawn| drawn.revision == edited)
    });
    assert_eq!(s.f.renderer.last().unwrap().0.layers.len(), 1);
    s.service.transition(CanvasTarget::Both).unwrap();
    drawn_from(&s, s.f.scene, 2);
    s.preview.stop();
}

#[test]
fn a_motion_is_drawn_on_every_tick_and_once_at_its_end() {
    let motion = openrecord_domain::studio::Motion::default();
    let s = studio(Transition::motion(1_000, motion).unwrap());
    s.preview.start(192, 108);
    drawn_from(&s, s.f.scene, 1);
    s.clock.set_ms(10);
    s.service.pick_scene(CanvasTarget::Both, s.second).unwrap();
    wait_for("the motion", || {
        s.preview.drawn().unwrap().scene == Some(s.second)
    });
    s.clock.set_ms(510);
    // The source of the first scene leaves while the three others come.
    let scene = drawn_from(&s, s.second, 4);
    assert!(scene.layers.iter().all(|layer| layer.opacity < 1.0));
    let drawn = s.f.renderer.count();
    wait_for("more frames", || s.f.renderer.count() >= drawn + 3);
    s.clock.set_ms(1_010);
    let scene = drawn_from(&s, s.second, 3);
    assert!(scene.layers.iter().all(|layer| close(layer.opacity, 1.0)));
    let drawn = s.f.renderer.count();
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(s.f.renderer.count(), drawn, "nothing moves any more");
    s.preview.stop();
}

#[test]
fn a_layer_is_in_both_pictures_of_a_fade_or_in_the_one_it_goes_with() {
    use openrecord_domain::scene::SceneLayer;
    let mixer = Arc::new(Mixer::default());
    let s = mixing(Transition::fade(1_000).unwrap(), &mixer);
    let logo = s.f.scenes.add_layer_scene("Logo").unwrap();
    let color = SourceKindTag::Color.default_kind();
    s.f.scenes.add_source(logo, color, None).unwrap();
    s.preview.start(192, 108);
    drawn_from(&s, s.f.scene, 2);

    s.clock.set_ms(10);
    s.service.pick_scene(CanvasTarget::Both, s.second).unwrap();
    let pictures = |from: usize, to: usize| {
        wait_for("the mixed frame", || {
            mixer
                .last()
                .is_some_and(|last| (last.0, last.1) == (from, to))
        });
    };
    // Over both scenes (ADR-0464): it stands still while they change.
    pictures(2, 4);
    // Left out of the incoming scene, it goes with the outgoing one.
    let left_out = SceneLayer {
        excluded: vec![s.second],
        ..s.f.scenes.snapshot().layer(logo).unwrap().clone()
    };
    s.f.scenes.edit_layer(left_out, None).unwrap();
    pictures(2, 3);
    s.preview.stop();
}
