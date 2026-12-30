//! The chat panel's pictures (ADR-0280) in a headless window: nothing
//! read while the switches are off, emote pictures and avatars read and
//! drawn once each is turned on, each on its own.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{size, Entity, ImageFormat, Modifiers, TestAppContext, VisualTestContext, Window};
use openrecord_application::ports::chat::{PictureFetchError, PictureFetcher};
use openrecord_application::services::chat::pictures::{PictureKind, PictureSettings};
use openrecord_application::services::chat::ChatService;
use openrecord_domain::chat::{ChatAuthor, ChatMessage, ImageRef, Segment, UnixMillis};
use openrecord_domain::platform::PlatformId;

use super::model::{row, ChatRow};
use super::pictures::wanted;
use super::{ChatPanel, POLL};
use crate::locale::Language;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::tokens::px;
use crate::views::production::actions::CHAT;
use crate::views::production::ProductionView;

/// A PNG of 2 by 2 violet pixels.
const PNG: [u8; 74] = [
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x02, 0x08, 0x06, 0x00, 0x00, 0x00, 0x72, 0xB6, 0x0D,
    0x24, 0x00, 0x00, 0x00, 0x11, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0x98, 0xE8, 0xFE, 0xFF,
    0x3F, 0x08, 0x33, 0xC0, 0x18, 0x00, 0x62, 0x26, 0x0B, 0x59, 0x03, 0x97, 0xA5, 0x2B, 0x00, 0x00,
    0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

const EMOTE: &str = "https://pictures.test/emote.png";
const AVATAR: &str = "https://pictures.test/avatar.png";

const FRAME: Duration = Duration::from_micros(16_667);

/// Answers every reference with [`PNG`] and lists what it was asked.
#[derive(Default)]
struct Fetcher {
    asked: Mutex<Vec<String>>,
}

impl PictureFetcher for Fetcher {
    fn fetch(&self, reference: &str, _: u64) -> Result<Vec<u8>, PictureFetchError> {
        self.asked.lock().unwrap().push(reference.to_owned());
        Ok(PNG.to_vec())
    }
}

fn image(reference: &str) -> ImageRef {
    ImageRef::new(reference).expect("valid")
}

fn message() -> ChatMessage {
    ChatMessage::new(
        PlatformId::new("twitch"),
        UnixMillis::from_millis(0),
        ChatAuthor::new("nova").with_avatar(image(AVATAR)),
        [
            Segment::Text("gg ".into()),
            Segment::Emote {
                code: "Kappa".into(),
                image: Some(image(EMOTE)),
            },
            Segment::Emote {
                code: "Kappa".into(),
                image: Some(image(EMOTE)),
            },
        ],
    )
}

fn rows() -> Vec<ChatRow> {
    let chat = ChatService::default();
    chat.receive(message());
    chat.view(10)
        .lines()
        .iter()
        .map(|line| row(line, Some(0), Language::English))
        .collect()
}

#[test]
fn only_the_kinds_turned_on_are_wanted_each_once() {
    let rows = rows();
    assert_eq!(wanted(&rows, PictureSettings::default()), []);
    assert_eq!(
        wanted(
            &rows,
            PictureSettings {
                emotes: true,
                avatars: false
            }
        ),
        [(PictureKind::Emote, image(EMOTE))]
    );
    assert_eq!(
        wanted(
            &rows,
            PictureSettings {
                emotes: true,
                avatars: true
            }
        ),
        [
            (PictureKind::Avatar, image(AVATAR)),
            (PictureKind::Emote, image(EMOTE))
        ]
    );
}

struct Rig {
    cx: VisualTestContext,
    view: Entity<ProductionView>,
    fetcher: Arc<Fetcher>,
}

fn open() -> Rig {
    let chat = Arc::new(ChatService::default());
    chat.receive(message());
    let fetcher = Arc::new(Fetcher::default());
    chat.read_pictures_through(fetcher.clone());
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        chat,
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let view = window.root(&mut app).expect("the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    frames(&mut cx, 3);
    cx.simulate_keystrokes(CHAT.keys);
    frames(&mut cx, 3);
    Rig { cx, view, fetcher }
}

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

fn panel(rig: &Rig) -> Entity<ChatPanel> {
    rig.view.read_with(&rig.cx, |view, _| view.chat.clone())
}

fn drawn(rig: &Rig) -> Vec<String> {
    let mut drawn: Vec<String> = panel(rig).read_with(&rig.cx, |panel, _| {
        panel.pictures().drawn().keys().cloned().collect()
    });
    drawn.sort();
    drawn
}

fn click(rig: &mut Rig, selector: &'static str) {
    let bounds = rig
        .cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"));
    rig.cx.simulate_click(bounds.center(), Modifiers::none());
    frames(&mut rig.cx, 2);
}

/// Let polls go by until `done` holds. The pictures are read on helper
/// threads, so this waits for real time too; the deadline is far past
/// what a loaded machine needs, and only a failure waits for it.
fn poll_until(rig: &mut Rig, what: &str, done: impl Fn(&Rig) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done(rig) {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
        rig.cx.executor().advance_clock(POLL);
        rig.cx.run_until_parked();
        frames(&mut rig.cx, 1);
    }
}

#[test]
fn pictures_are_read_and_drawn_only_once_turned_on() {
    let mut rig = open();
    for _ in 0..3 {
        rig.cx.executor().advance_clock(POLL);
        frames(&mut rig.cx, 2);
    }
    assert_eq!(*rig.fetcher.asked.lock().unwrap(), Vec::<String>::new());
    assert_eq!(drawn(&rig), Vec::<String>::new());
    assert!(rig.cx.debug_bounds("chat-pictures-note").is_none());
    click(&mut rig, "chat-options");
    assert!(rig.cx.debug_bounds("chat-pictures-note").is_some());

    click(&mut rig, "chat-pictures-emotes");
    poll_until(&mut rig, "the emote", |rig| drawn(rig) == [EMOTE]);
    assert_eq!(*rig.fetcher.asked.lock().unwrap(), [EMOTE]);
    let picture =
        panel(&rig).read_with(&rig.cx, |panel, _| panel.pictures().drawn()[EMOTE].clone());
    assert_eq!(picture.image.format, ImageFormat::Png);
    assert!((picture.aspect - 1.0).abs() < f32::EPSILON);
    // The bytes handed to GPUI decode with the decoder GPUI uses.
    let decoded =
        image::load_from_memory_with_format(&picture.image.bytes, image::ImageFormat::Png)
            .expect("a PNG");
    assert_eq!((decoded.width(), decoded.height()), (2, 2));
    // Both emotes of the row are drawn as the picture, not as their code.
    assert!(rig.cx.debug_bounds("chat-emote-0-1").is_some());
    assert!(rig.cx.debug_bounds("chat-emote-0-2").is_some());

    click(&mut rig, "chat-pictures-avatars");
    poll_until(&mut rig, "the avatar", |rig| drawn(rig).len() == 2);
    assert_eq!(drawn(&rig), [AVATAR, EMOTE]);
    assert_eq!(rig.fetcher.asked.lock().unwrap().len(), 2, "each read once");

    click(&mut rig, "chat-pictures-emotes");
    assert_eq!(drawn(&rig), [AVATAR], "emote codes come back");
    assert!(rig.cx.debug_bounds("chat-emote-0-1").is_none());
}

/// GPUI keeps a decoded picture until it is told to forget it: a chat of
/// many authors would otherwise fill the memory with every avatar seen.
#[test]
fn a_picture_no_row_has_is_forgotten_by_gpui() {
    let mut rig = open();
    let decoded = |rig: &Rig, image: &Arc<gpui::Image>| rig.cx.read(|cx| image.is_asset_cached(cx));
    let search = |rig: &mut Rig, words: &str| {
        let panel = panel(rig);
        let words = words.to_owned();
        rig.cx.update(|_, cx| {
            panel.update(cx, |panel, cx| {
                super::chat(cx).expect("a chat").set_text_filter(&words);
                panel.refresh(cx);
            });
        });
        frames(&mut rig.cx, 2);
    };
    click(&mut rig, "chat-options");
    click(&mut rig, "chat-pictures-emotes");
    click(&mut rig, "chat-pictures-avatars");
    poll_until(&mut rig, "both", |rig| drawn(rig).len() == 2);
    // The fetcher answers both with the same bytes: one image to GPUI.
    let image = panel(&rig).read_with(&rig.cx, |panel, _| {
        panel.pictures().drawn()[AVATAR].image.clone()
    });
    assert!(decoded(&rig, &image));

    click(&mut rig, "chat-pictures-emotes");
    assert!(decoded(&rig, &image), "the avatar still has it");

    // The row leaves the list, and comes back.
    search(&mut rig, "nobody said this");
    assert_eq!(drawn(&rig), Vec::<String>::new());
    assert!(!decoded(&rig, &image));
    search(&mut rig, "");
    assert_eq!(drawn(&rig), [AVATAR]);
    assert!(decoded(&rig, &image));

    // The panel goes.
    let Rig { mut cx, view, .. } = rig;
    drop(view);
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert!(!cx.read(|cx| image.is_asset_cached(cx)));
}
