//! Chat widget sources are drawn from Chat Global (ADR-0255): once as
//! they open, again on a new message, again once a message outlives the
//! widget's lifetime, and never while nothing changed.

use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use openrecord_domain::chat::{ChatAuthor, ChatMessage, Segment, UnixMillis};
use openrecord_domain::ids::SourceId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::source::{ChatWidget, SourceKind};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, Timestamp, VideoFrame};

use super::chat_widget::ChatPorts;
use super::{InputPorts, Inputs};
use crate::ports::chat::{ChatWidgetRenderer, WidgetLine};
use crate::ports::program::StillImageLoader;
use crate::services::chat::ChatService;
use crate::services::scene::SceneService;

const START: i64 = 1_797_923_130_000;

struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _: &Path) -> Result<VideoFrame, String> {
        Err("No images here.".into())
    }
}

/// Remembers the authors of each drawing, and draws a frame ten pixels
/// wide and one more per line; refuses once told to.
#[derive(Default)]
struct FakeRenderer {
    drawn: Mutex<Vec<Vec<String>>>,
    refuse: Mutex<bool>,
}

impl FakeRenderer {
    fn drawings(&self) -> Vec<Vec<String>> {
        self.drawn
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl ChatWidgetRenderer for FakeRenderer {
    fn render(&self, _: &ChatWidget, lines: &[WidgetLine]) -> Result<VideoFrame, String> {
        self.drawn
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(lines.iter().map(|line| line.author.clone()).collect());
        if *self.refuse.lock().unwrap_or_else(PoisonError::into_inner) {
            return Err("No font to draw the chat.".into());
        }
        let width = 10 + u32::try_from(lines.len()).unwrap();
        Ok(VideoFrame::Cpu {
            format: PixelFormat::Rgba8,
            width,
            height: 1,
            stride: width * 4,
            data: Arc::from(vec![0xFF_u8; (width * 4) as usize].into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(0),
        })
    }
}

struct Rig {
    chat: Arc<ChatService>,
    renderer: Arc<FakeRenderer>,
    wall: Arc<AtomicI64>,
    inputs: Inputs,
    source: SourceId,
}

fn rig(widget: ChatWidget, with_chat: bool) -> Rig {
    let service = SceneService::in_memory();
    let scene = service.add_scene(Some("Main")).unwrap();
    let (source, _) = service
        .add_source(scene, SourceKind::ChatWidget(widget), Some("Chat"))
        .unwrap();
    let chat = Arc::new(ChatService::default());
    let renderer = Arc::new(FakeRenderer::default());
    let wall = Arc::new(AtomicI64::new(START));
    let ports = ChatPorts {
        chat: Arc::clone(&chat),
        renderer: Arc::clone(&renderer) as Arc<dyn ChatWidgetRenderer>,
        wall: {
            let wall = Arc::clone(&wall);
            Arc::new(move || UnixMillis::from_millis(wall.load(Ordering::SeqCst)))
        },
    };
    let mut inputs = Inputs::new(InputPorts {
        capture: None,
        capture_unavailable: "No capture here.".into(),
        images: Arc::new(NoImages),
        frame_rate: FrameRate { num: 30, den: 1 },
    })
    .with_chat(with_chat.then_some(ports));
    inputs.reconcile(&service.snapshot(), &HashSet::from([source]));
    Rig {
        chat,
        renderer,
        wall,
        inputs,
        source,
    }
}

fn message(author: &str, at: i64) -> ChatMessage {
    ChatMessage::new(
        PlatformId::new("twitch"),
        UnixMillis::from_millis(at),
        ChatAuthor::new(author),
        [Segment::Text("hello".to_owned())],
    )
}

/// Poll until the widget shows the drawing of `lines` lines and
/// `count` drawings were asked, for at most five seconds.
fn shown(rig: &mut Rig, count: usize, lines: u32) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        rig.inputs.poll();
        if rig.renderer.drawings().len() == count && frame_width(rig) == Some(10 + lines) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "shown drawing {count}: {:?}",
            rig.renderer.drawings()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn frame_width(rig: &Rig) -> Option<u32> {
    let (frames, infos) = rig.inputs.frames();
    match &frames[infos.get(&rig.source)?.index] {
        VideoFrame::Cpu { width, .. } => Some(*width),
        VideoFrame::Gpu { .. } => panic!("a CPU frame"),
    }
}

#[test]
fn a_chat_widget_is_drawn_again_when_a_message_arrives_and_not_otherwise() {
    let mut rig = rig(ChatWidget::default(), true);
    shown(&mut rig, 1, 0);
    assert_eq!(rig.renderer.drawings(), [Vec::<String>::new()]);
    assert_eq!(rig.inputs.problems().count(), 0);

    // Nothing new: polls draw nothing.
    for _ in 0..5 {
        rig.inputs.poll();
    }
    assert_eq!(rig.renderer.drawings().len(), 1);

    rig.chat.receive(message("nova", START));
    shown(&mut rig, 2, 1);
    assert_eq!(rig.renderer.drawings()[1], ["nova"]);
    // Two messages at once while nothing is drawn: one drawing of both.
    rig.chat.receive(message("luna", START + 1));
    rig.chat.receive(message("sol", START + 2));
    shown(&mut rig, 3, 3);
    assert_eq!(rig.renderer.drawings()[2], ["nova", "luna", "sol"]);
}

#[test]
fn a_message_past_the_widget_lifetime_is_drawn_away() {
    let widget = ChatWidget {
        lifetime_secs: Some(5),
        ..ChatWidget::default()
    };
    let mut rig = rig(widget, true);
    rig.chat.receive(message("nova", START));
    shown(&mut rig, 1, 1);
    assert_eq!(rig.renderer.drawings(), [vec!["nova".to_owned()]]);

    // Before the lifetime ends: nothing to draw again.
    rig.wall.store(START + 4_000, Ordering::SeqCst);
    for _ in 0..5 {
        rig.inputs.poll();
    }
    assert_eq!(rig.renderer.drawings().len(), 1);

    rig.wall.store(START + 6_000, Ordering::SeqCst);
    shown(&mut rig, 2, 0);
    assert_eq!(rig.renderer.drawings()[1], Vec::<String>::new());
}

#[test]
fn a_drawing_the_renderer_refuses_says_why() {
    let mut rig = rig(ChatWidget::default(), true);
    *rig.renderer.refuse.lock().unwrap() = true;
    let deadline = Instant::now() + Duration::from_secs(5);
    while rig.inputs.problems().count() == 0 {
        assert!(Instant::now() < deadline, "the refusal arrived");
        std::thread::sleep(Duration::from_millis(5));
        rig.inputs.poll();
    }
    let problems: Vec<(SourceId, String)> = rig
        .inputs
        .problems()
        .map(|(id, reason)| (id, reason.to_owned()))
        .collect();
    assert_eq!(
        problems,
        [(rig.source, "No font to draw the chat.".to_owned())]
    );
}

#[test]
fn without_the_chat_a_chat_widget_is_not_drawn() {
    let mut rig = rig(ChatWidget::default(), false);
    rig.inputs.poll();
    let problems: Vec<String> = rig
        .inputs
        .problems()
        .map(|(_, reason)| reason.to_owned())
        .collect();
    assert_eq!(
        problems,
        ["The chat widget is not drawn on the canvas yet."]
    );
    assert_eq!(rig.renderer.drawings().len(), 0);
}
