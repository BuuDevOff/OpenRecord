//! A preview of one scene, and one on another canvas, for the projectors
//! (ADR-0334); and of the scene prepared for a canvas of the studio
//! (ADR-0291).

use openrecord_domain::ids::SourceId;
use openrecord_domain::source::{ChatWidget, PortraitPlace};
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};
use openrecord_media_core::{MediaClock, SystemMediaClock};

use super::*;
use crate::ports::chat::{ChatWidgetRenderer, WidgetLine};
use crate::services::chat::ChatService;
use crate::services::studio::StudioService;

fn preview_of(f: &Fixture) -> ProgramPreviewService {
    preview_with(f, &f.renderer)
}

/// The same, drawn by a renderer of its own.
fn preview_with(f: &Fixture, renderer: &Arc<Renderer>) -> ProgramPreviewService {
    ProgramPreviewService::new(
        Arc::clone(&f.scenes),
        PreviewPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::clone(&f.images) as Arc<dyn StillImageLoader>,
            renderer: Arc::clone(renderer) as Arc<dyn PreviewRenderer>,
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

/// Adds a colour of `size` to the canvases of `target` alone.
fn add_colour(f: &Fixture, target: CanvasTarget, size: (u32, u32)) -> SourceId {
    let colour = SourceKind::Color {
        rgba: 0xffff_ffff,
        size: Size::new(size.0, size.1),
    };
    let added = f.scenes.add_source_to(f.scene, target, colour, None);
    added.unwrap().0
}

/// The x, y, width and height of each layer `renderer` drew last.
fn rects(renderer: &Renderer) -> Vec<[f32; 4]> {
    let Some((scene, ..)) = renderer.last() else {
        return Vec::new();
    };
    let rect = |layer: &Layer| {
        let rect = layer.rect;
        [rect.x, rect.y, rect.width, rect.height]
    };
    scene.layers.iter().map(rect).collect()
}

/// Each canvas draws its own items (ADR-0419): the stage's Mobile canvas
/// the Mobile ones, the PC canvas the others.
#[test]
fn each_canvas_draws_its_own_items() {
    let f = fixture();
    add_colour(&f, StudioCanvas::Pc.into(), (960, 540));
    add_colour(&f, StudioCanvas::Mobile.into(), (400, 400));
    let studio = Arc::new(StudioService::new(Arc::clone(&f.scenes)));
    let tall = Arc::new(Renderer::default());
    let mobile = preview_with(&f, &tall)
        .with_canvas(StudioCanvas::Mobile.stage())
        .with_prepared(studio, StudioCanvas::Mobile);
    let pc = preview_of(&f);
    mobile.start(108, 192);
    pc.start(192, 108);
    // As wide as the canvas and in its middle, where a new item starts.
    wait_for("the Mobile items", || {
        rects(&tall) == [[0.0, 42.0, 108.0, 108.0]]
    });
    wait_for("the PC items", || {
        rects(&f.renderer) == [[0.0, 0.0, 96.0, 54.0]]
    });
}

/// In studio mode the Mobile Program is drawn from its copy of the scenes:
/// an edit of the Mobile items stays in the Preview until the Transition.
#[test]
fn a_mobile_edit_stays_off_the_program_until_the_transition() {
    let f = fixture();
    add_colour(&f, StudioCanvas::Mobile.into(), (400, 400));
    let mobile = StudioCanvas::Mobile;
    let studio = Arc::new(StudioService::new(Arc::clone(&f.scenes)));
    studio.enter();
    let (prepared, on_air) = (Arc::new(Renderer::default()), Arc::new(Renderer::default()));
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let stage = preview_with(&f, &prepared)
        .with_canvas(mobile.stage())
        .with_prepared(Arc::clone(&studio), mobile);
    let program = preview_with(&f, &on_air)
        .with_canvas(mobile.stage())
        .with_program(Arc::clone(&studio), mobile, clock);
    stage.start(108, 192);
    program.start(108, 192);
    wait_for("both", || {
        rects(&prepared).len() == 1 && rects(&on_air).len() == 1
    });

    let item = f.scenes.snapshot().scene(f.scene).unwrap().items_on(mobile)[0].id;
    f.scenes.remove_items_on(f.scene, mobile, &[item]).unwrap();
    wait_for("the edit in the Preview", || rects(&prepared).is_empty());
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(rects(&on_air).len(), 1, "still on air");
    // The Program of the other canvas takes nothing with it.
    studio
        .transition(CanvasTarget::One(StudioCanvas::Pc))
        .unwrap();
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(rects(&on_air).len(), 1, "still on air");
    studio.transition(CanvasTarget::One(mobile)).unwrap();
    wait_for("the edit on air", || rects(&on_air).is_empty());
}

/// Keeps the size of each widget it draws.
#[derive(Default)]
struct ChatSizes(Mutex<Vec<Size>>);

impl ChatWidgetRenderer for ChatSizes {
    fn render(&self, widget: &ChatWidget, _lines: &[WidgetLine]) -> Result<VideoFrame, String> {
        self.0.lock().unwrap().push(widget.size);
        Ok(frame(4, 2))
    }
}

/// The app gives a preview the chat before its canvas: the widget is drawn
/// at the size it has on that canvas all the same.
#[test]
fn a_chat_widget_is_drawn_at_its_size_on_the_canvas_given_after_the_chat() {
    let f = fixture();
    let widget = ChatWidget {
        portrait: Some(PortraitPlace::Bottom),
        ..ChatWidget::default()
    };
    let tall = StudioCanvas::Mobile.stage();
    let (own, wide) = (widget.on_canvas(tall).size, widget.size);
    assert_ne!(own, wide);
    f.scenes
        .add_source(f.scene, SourceKind::ChatWidget(widget), None)
        .unwrap();
    let sizes = Arc::new(ChatSizes::default());
    let preview = preview_of(&f)
        .with_chat(Arc::new(ChatService::default()), Arc::clone(&sizes) as _)
        .with_canvas(tall);
    preview.start(108, 192);
    wait_for("the widget", || !sizes.0.lock().unwrap().is_empty());
    preview.stop();
    assert!(sizes.0.lock().unwrap().iter().all(|size| *size == own));
}
