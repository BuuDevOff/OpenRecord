//! A preview of one scene, and one on another canvas, for the projectors
//! (ADR-0334); and of the scene prepared for a canvas of the studio
//! (ADR-0291).

use openrecord_domain::studio::{CanvasTarget, StudioCanvas};

use super::*;
use crate::services::studio::StudioService;

fn preview_of(f: &Fixture) -> ProgramPreviewService {
    ProgramPreviewService::new(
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
}

/// The scene the newest frame shows.
fn shown(preview: &ProgramPreviewService) -> Option<SceneId> {
    preview.drawn().and_then(|drawn| drawn.scene)
}

#[test]
fn one_scene_is_shown_whichever_is_active_until_it_is_removed() {
    let f = fixture();
    let other = f.scenes.add_scene(Some("Other")).unwrap();
    let preview = preview_of(&f).with_scene(other);
    preview.start(192, 108);
    wait_for("the scene", || shown(&preview) == Some(other));
    // The active scene has nothing to do with it.
    assert_eq!(f.scenes.active(), Some(f.scene));
    f.scenes.remove_scene(other).unwrap();
    wait_for("an empty picture", || {
        preview.drawn().is_some_and(|drawn| drawn.scene.is_none())
    });
}

#[test]
fn a_canvas_of_another_shape_is_drawn_at_its_own_size() {
    let f = fixture();
    let vertical = Size::new(1080, 1920);
    let preview = preview_of(&f).with_canvas(vertical);
    // More than the canvas has: drawn at the canvas's size, and the
    // window scales it.
    preview.start(1215, 2160);
    wait_for("a frame", || preview.latest().is_some());
    let frame = preview.latest().unwrap();
    assert_eq!((frame.width, frame.height), (1080, 1920));
}

#[test]
fn the_scene_prepared_for_a_canvas_is_its_preview_in_studio_mode() {
    let f = fixture();
    let next = f.scenes.add_scene(Some("Next")).unwrap();
    let studio = Arc::new(StudioService::new(Arc::clone(&f.scenes)));
    let mobile = StudioCanvas::Mobile;
    let preview = preview_of(&f).with_prepared(Arc::clone(&studio), mobile);
    preview.start(54, 96);
    wait_for("the active scene", || shown(&preview) == Some(f.scene));
    // Studio mode: the Mobile canvas alone gets another scene ready.
    studio.enter();
    studio.pick_scene(CanvasTarget::One(mobile), next).unwrap();
    wait_for("the scene prepared", || shown(&preview) == Some(next));
    assert_eq!(studio.program(mobile), Some(f.scene), "still on air");
    // An edit of it shows as it is made, before any transition.
    let before = preview.drawn().unwrap().revision;
    f.scenes
        .add_source(next, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    wait_for("the edit", || {
        preview.drawn().is_some_and(|drawn| drawn.revision > before)
    });
    studio.leave();
    f.scenes.set_active(f.scene).unwrap();
    wait_for("the active scene again", || {
        shown(&preview) == Some(f.scene)
    });
    preview.stop();
}
