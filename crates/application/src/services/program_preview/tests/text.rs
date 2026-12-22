//! Text sources drawn in the preview through the text rasterizer
//! (ADR-0139).

use std::sync::PoisonError;

use openrecord_domain::source::SourceKind;

use super::*;
use crate::ports::text::{TextLayout, TextRasterizer};

/// Draws a frame as wide as the text has characters and as tall as its
/// font size, and counts what it was asked.
#[derive(Default)]
struct FakeText {
    asked: Mutex<Vec<TextLayout>>,
}

impl TextRasterizer for FakeText {
    fn rasterize(&self, layout: &TextLayout) -> Result<VideoFrame, String> {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(layout.clone());
        let width = u32::try_from(layout.text.chars().count()).unwrap();
        Ok(frame(width, layout.size_px))
    }
}

fn text(text: &str, size_px: u32) -> SourceKind {
    match SourceKindTag::Text.default_kind() {
        SourceKind::Text {
            rgba,
            align,
            outline,
            ..
        } => SourceKind::Text {
            text: text.to_owned(),
            size_px,
            rgba,
            align,
            outline,
        },
        other => panic!("not a text source: {other:?}"),
    }
}

#[test]
fn a_text_source_is_drawn_with_the_rasterizer_once_and_again_when_edited() {
    let f = fixture();
    let rasterizer = Arc::new(FakeText::default());
    let preview = f
        .preview
        .with_text(Arc::clone(&rasterizer) as Arc<dyn TextRasterizer>);
    let (source, _) = f
        .scenes
        .add_source(f.scene, text("Hello", 40), None)
        .unwrap();
    preview.start(1920, 1080);
    // The frame published, not only drawn: its sizes and the status follow
    // the renderer's answer.
    let size = Size::new(5, 40);
    wait_for("the text", || {
        preview.source_sizes().get(&source) == Some(&size)
    });
    let (scene, ..) = f.renderer.last().unwrap();
    assert_eq!(scene.layers.len(), 1);
    let rect = scene.layers[0].rect;
    assert!(
        close(rect.width, 5.0) && close(rect.height, 40.0),
        "{rect:?}"
    );
    assert_eq!(not_drawn(&preview), Vec::<String>::new());

    // A still text is drawn once; an edit draws it again.
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(rasterizer.asked.lock().unwrap().len(), 1);
    let before = f.renderer.count();
    f.scenes
        .set_source_kind(source, text("Hello, world", 40), None)
        .unwrap();
    wait_for("the edited text", || {
        f.renderer.last().is_some_and(|(scene, ..)| {
            scene
                .layers
                .first()
                .is_some_and(|layer| close(layer.rect.width, 12.0))
        })
    });
    // Until the new picture is ready the frames keep the former one: none
    // is drawn without the text.
    assert!(f.renderer.scenes.lock().unwrap()[before..]
        .iter()
        .all(|(scene, ..)| scene.layers.len() == 1));
    let asked = rasterizer.asked.lock().unwrap();
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[1].text, "Hello, world");
    drop(asked);
    preview.stop();
}

#[test]
fn text_set_on_a_running_preview_is_drawn_after_it_starts_again() {
    let f = fixture();
    f.scenes.add_source(f.scene, text("Hi", 10), None).unwrap();
    f.preview.start(192, 108);
    wait_for(
        "the reason",
        || matches!(f.preview.status(), PreviewStatus::Running { ref not_drawn, .. } if !not_drawn.is_empty()),
    );
    assert_eq!(not_drawn(&f.preview), ["Text is not drawn yet."]);
    // Setting it up stops the preview; the stage starts it again.
    let preview = f.preview.with_text(Arc::new(FakeText::default()));
    assert_eq!(preview.status(), PreviewStatus::Stopped);
    preview.start(192, 108);
    wait_for("the text", || {
        f.renderer
            .last()
            .is_some_and(|(scene, ..)| scene.layers.len() == 1)
    });
    assert_eq!(not_drawn(&preview), Vec::<String>::new());
    preview.stop();
}
