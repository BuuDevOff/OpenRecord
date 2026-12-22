//! A preview that follows a canvas's Program, and the stinger drawn over
//! a Program change (TASK.md 5.7a, 5.7b; ADR-0141).

use openrecord_domain::ids::SceneId;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas, Transition};
use openrecord_media_core::MediaClock;

use super::*;
use crate::ports::compositor::{BlendMode, StingerMoment, StingerOverlay};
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
            capture: None,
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
        // Drawn once, not on every tick of the transition.
        let count = s.f.renderer.count();
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(s.f.renderer.count(), count);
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
