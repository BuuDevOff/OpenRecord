//! Text sources become frames through the text rasterizer (ADR-0139).

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::SourceId;
use openrecord_domain::source::{SourceKind, SourceKindTag, TextAlign, TextOutline};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, Timestamp, VideoFrame};

use super::{InputPorts, Inputs};
use crate::ports::program::StillImageLoader;
use crate::ports::text::{TextLayout, TextRasterizer};
use crate::services::scene::SceneService;

struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _: &Path) -> Result<VideoFrame, String> {
        Err("No images here.".into())
    }
}

/// Draws a frame as wide as the text has characters and as tall as its
/// font size, and remembers what it was asked; refuses an empty text.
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
        if layout.text.is_empty() {
            return Err("Nothing to draw.".into());
        }
        let width = u32::try_from(layout.text.chars().count()).unwrap();
        let height = layout.size_px;
        let data = vec![0xFF_u8; (width * height * 4) as usize];
        Ok(VideoFrame::Cpu {
            format: PixelFormat::Rgba8,
            width,
            height,
            stride: width * 4,
            data: Arc::from(data.into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(0),
        })
    }
}

fn inputs(text: Option<Arc<FakeText>>) -> Inputs {
    Inputs::new(InputPorts {
        capture: None,
        capture_unavailable: "No capture here.".into(),
        images: Arc::new(NoImages),
        frame_rate: FrameRate { num: 30, den: 1 },
    })
    .with_text(text.map(|fake| fake as Arc<dyn TextRasterizer>))
}

fn text_kind(text: &str, size_px: u32) -> SourceKind {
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
        _ => unreachable!("a text kind"),
    }
}

/// Poll until `done` holds, for at most two seconds.
fn poll_until(inputs: &mut Inputs, done: impl Fn(&Inputs) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done(inputs) {
        assert!(Instant::now() < deadline, "the helper thread answered");
        std::thread::sleep(Duration::from_millis(5));
        inputs.poll();
    }
}

fn problem(inputs: &Inputs, source: SourceId) -> Option<String> {
    inputs
        .problems()
        .find(|(id, _)| *id == source)
        .map(|(_, reason)| reason.to_owned())
}

#[test]
fn a_text_source_is_drawn_once_and_again_when_its_settings_change() {
    let service = SceneService::in_memory();
    let scene = service.add_scene(Some("Main")).unwrap();
    let (source, _) = service
        .add_source(scene, text_kind("Live", 40), Some("Title"))
        .unwrap();
    let fake = Arc::new(FakeText::default());
    let mut inputs = inputs(Some(Arc::clone(&fake)));
    let needed = HashSet::from([source]);
    inputs.reconcile(&service.snapshot(), &needed);
    poll_until(&mut inputs, |inputs| inputs.size_of(source).is_some());
    assert_eq!(inputs.size_of(source), Some(Size::new(4, 40)));
    let (frames, infos) = inputs.frames();
    assert_eq!(frames.len(), 1);
    assert!(!infos[&source].uniform);
    assert_eq!(problem(&inputs, source), None);

    // Unchanged settings: drawn once.
    inputs.reconcile(&service.snapshot(), &needed);
    inputs.poll();
    assert_eq!(fake.asked.lock().unwrap().len(), 1);

    // New text: drawn again, at its new size, with its alignment and
    // outline.
    let outline = TextOutline {
        width_px: 3,
        rgba: 0x0000_00FF,
    };
    let SourceKind::Text {
        text,
        size_px,
        rgba,
        ..
    } = text_kind("Live now", 50)
    else {
        unreachable!("a text kind");
    };
    let changed = SourceKind::Text {
        text,
        size_px,
        rgba,
        align: TextAlign::Center,
        outline: Some(outline),
    };
    service.set_source_kind(source, changed, None).unwrap();
    inputs.reconcile(&service.snapshot(), &needed);
    poll_until(&mut inputs, |inputs| {
        inputs.size_of(source) != Some(Size::new(4, 40))
    });
    assert_eq!(inputs.size_of(source), Some(Size::new(8, 50)));
    let asked = fake.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[1].text, "Live now");
    assert_eq!(asked[1].size_px, 50);
    assert_eq!(asked[0].align, TextAlign::Left);
    assert_eq!(asked[0].outline, None);
    assert_eq!(asked[1].align, TextAlign::Center);
    assert_eq!(asked[1].outline, Some(outline));
}

/// An edit of a text on air: its last picture is drawn until the new one
/// is ready, so no frame goes out without it. A text that cannot be drawn
/// any more leaves none, and neither does one of another collection that
/// has the same identifier.
#[test]
fn a_text_changed_keeps_its_last_picture_until_the_new_one_is_ready() {
    let service = SceneService::in_memory();
    let scene = service.add_scene(Some("Main")).unwrap();
    let (source, _) = service
        .add_source(scene, text_kind("1", 40), Some("Score"))
        .unwrap();
    let mut inputs = inputs(Some(Arc::new(FakeText::default())));
    let needed = HashSet::from([source]);
    inputs.reconcile(&service.snapshot(), &needed);
    poll_until(&mut inputs, |inputs| inputs.size_of(source).is_some());

    // Nothing is polled between the edit and the frame drawn from it.
    let edit = |inputs: &mut Inputs, text: &str| {
        let kind = text_kind(text, 40);
        service.set_source_kind(source, kind, None).unwrap();
        inputs.reconcile(&service.snapshot(), &needed);
    };
    edit(&mut inputs, "10");
    assert_eq!(inputs.size_of(source), Some(Size::new(1, 40)));
    assert_eq!(inputs.frames().0.len(), 1);
    // Changed again before the second picture is taken.
    edit(&mut inputs, "100");
    assert_eq!(inputs.frames().0.len(), 1);
    poll_until(&mut inputs, |inputs| {
        inputs.size_of(source) == Some(Size::new(3, 40))
    });

    // Refused: not drawn, and the reason is said.
    edit(&mut inputs, "");
    poll_until(&mut inputs, |inputs| problem(inputs, source).is_some());
    assert_eq!(inputs.frames().0.len(), 0);

    edit(&mut inputs, "1000");
    poll_until(&mut inputs, |inputs| inputs.size_of(source).is_some());
    inputs.follow_collection(1);
    edit(&mut inputs, "2");
    assert_eq!(
        inputs.frames().0.len(),
        0,
        "the former collection's picture is not kept"
    );
}

#[test]
fn a_text_the_rasterizer_refuses_says_why() {
    let service = SceneService::in_memory();
    let scene = service.add_scene(Some("Main")).unwrap();
    let (source, _) = service
        .add_source(scene, text_kind("", 40), Some("Empty"))
        .unwrap();
    let mut inputs = inputs(Some(Arc::new(FakeText::default())));
    inputs.reconcile(&service.snapshot(), &HashSet::from([source]));
    poll_until(&mut inputs, |inputs| problem(inputs, source).is_some());
    assert_eq!(
        problem(&inputs, source).as_deref(),
        Some("Nothing to draw.")
    );
    assert_eq!(inputs.size_of(source), None);
}

#[test]
fn without_a_rasterizer_text_is_not_drawn() {
    let service = SceneService::in_memory();
    let scene = service.add_scene(Some("Main")).unwrap();
    let (source, _) = service
        .add_source(scene, text_kind("Live", 40), Some("Title"))
        .unwrap();
    let mut inputs = inputs(None);
    inputs.reconcile(&service.snapshot(), &HashSet::from([source]));
    inputs.poll();
    assert_eq!(
        problem(&inputs, source).as_deref(),
        Some("Text is not drawn yet.")
    );
}
