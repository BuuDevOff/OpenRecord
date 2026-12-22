//! A preview of one scene, and one on another canvas, for the projectors
//! (ADR-0334).

use super::*;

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
