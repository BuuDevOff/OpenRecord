//! A message of the app's chat and a test alert of its alert service
//! reach the picture of both previews, and every canvas the app composes
//! holds the services the views use (ADR-0331). Drawn on the CPU; no
//! chat is joined, and no window, capture, encoder or camera is opened.
//! What the canvases themselves draw is in
//! `recording/windows/widget_tests.rs`.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use openrecord_application::in_memory::InMemorySceneLibrary;
use openrecord_application::ports::program::{PreviewStatus, ProgramPreview, StillImageLoader};
use openrecord_application::ports::scenes::SceneCollectionLibrary;
use openrecord_application::services::program_preview::PreviewPorts;
use openrecord_application::services::scene::{SceneCollections, SceneService};
use openrecord_application::services::source_status::SourceReconnects;
use openrecord_capture::ImageFileLoader;
use openrecord_compositor::{CpuPreviewRenderer, SystemFontText};
use openrecord_domain::alert::AlertKindTag;
use openrecord_domain::canvas::Size;
use openrecord_domain::chat::{ChatAuthor, ChatMessage, Segment, UnixMillis};
use openrecord_domain::ids::SourceId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::source::{AlertWidget, ChatWidget, SourceKind};
use openrecord_media_core::{MediaClock, SystemMediaClock};
use openrecord_ui::UiServices;

use super::Widgets;
use crate::preview_media::PreviewMedia;
use crate::sound;

/// Which widget the scene of a test shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shown {
    /// A chat widget.
    Chat,
    /// An alert widget.
    Alert,
}

impl Shown {
    pub(crate) const BOTH: [Self; 2] = [Self::Chat, Self::Alert];
}

/// The platform the messages and test alerts of the tests name.
const PLATFORM: &str = "twitch";

/// Now, as chat messages and alerts are stamped.
fn now() -> UnixMillis {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("after 1970");
    UnixMillis::from_millis(i64::try_from(since.as_millis()).unwrap())
}

/// The services of the app with an active scene showing one widget of
/// `size`, white text of `font_px` on black, and its source.
pub(crate) fn showing(shown: Shown, size: Size, font_px: u32) -> (UiServices, SourceId) {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Widget")).unwrap();
    scenes.set_active(scene).unwrap();
    let kind = match shown {
        Shown::Chat => SourceKind::ChatWidget(ChatWidget {
            size,
            font_px,
            // A badge or a coloured name would light the picture too.
            badges: false,
            author_colors: false,
            ..ChatWidget::default()
        }),
        Shown::Alert => SourceKind::AlertWidget(AlertWidget {
            size,
            font_px,
            accent_rgba: 0,
            ..AlertWidget::default()
        }),
    };
    let (source, _) = scenes.add_source(scene, kind, None).unwrap();
    let mut services = UiServices::in_memory();
    services.scenes.service = scenes;
    (services, source)
}

/// What the user sees arrive: a message in the chat of `services`, or a
/// test alert queued from the alert widget's menu.
pub(crate) fn arrive(services: &UiServices, shown: Shown, source: SourceId) {
    let platform = PlatformId::new(PLATFORM);
    match shown {
        Shown::Chat => {
            services.chat.receive(ChatMessage::new(
                platform,
                now(),
                ChatAuthor::new("nova"),
                [Segment::Text("Hello from the chat".to_owned())],
            ));
        }
        Shown::Alert => services
            .alerts
            .test(source, AlertKindTag::Raid, platform, now())
            .expect("a widget being drawn takes a test alert"),
    }
}

/// Wait, generously for a loaded machine, for `done`.
pub(crate) fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(Instant::now() < deadline, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Whether this system has a font to draw with. Windows always has.
fn has_fonts() -> bool {
    let fonts = SystemFontText::new().has_fonts();
    assert!(fonts || !cfg!(windows), "Windows has system fonts");
    if !fonts {
        eprintln!("no system font: the widgets' text is not checked here");
    }
    fonts
}

/// Preview ports without capture, drawn on the CPU.
fn ports() -> PreviewPorts {
    PreviewPorts {
        capture: None,
        capture_unavailable: "No capture in this test.".to_owned(),
        images: Arc::new(ImageFileLoader::new()),
        renderer: Arc::new(CpuPreviewRenderer::new()),
    }
}

/// The app's two previews over `services`, as the composition root makes
/// them, drawn on the CPU: the stage and the studio's Program view.
fn previews(services: UiServices, media: &PreviewMedia) -> [(&'static str, UiServices); 2] {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let stage = crate::program_preview(Arc::clone(&services.scenes.service), ports(), media);
    let mut services = crate::with_studio(services, ports(), clock, media);
    services.preview = Arc::new(stage);
    let program = UiServices {
        preview: Arc::clone(&services.studio.program),
        ..services.clone()
    };
    [("the stage", services), ("the Program view", program)]
}

/// Whether white text shows in the last picture of `preview`.
fn lit(preview: &dyn ProgramPreview) -> bool {
    preview.latest().is_some_and(|frame| {
        frame
            .bgra
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[..3].iter().all(|&channel| channel >= 200))
    })
}

fn not_drawn(preview: &dyn ProgramPreview) -> Vec<String> {
    let PreviewStatus::Running { not_drawn, .. } = preview.status() else {
        return Vec::new();
    };
    not_drawn.into_iter().map(|entry| entry.reason).collect()
}

fn media(widgets: Option<Widgets>) -> PreviewMedia {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let media = PreviewMedia::new(&clock, Arc::new(SourceReconnects::new()));
    match widgets {
        Some(widgets) => media.with_widgets(widgets),
        None => media,
    }
}

#[test]
fn both_previews_draw_the_chat_and_the_test_alerts_of_the_views() {
    if !has_fonts() {
        return;
    }
    for shown in Shown::BOTH {
        let (services, source) = showing(shown, Size::new(1920, 1080), 120);
        let media = media(Some(Widgets::of(&services)));
        for (name, services) in previews(services, &media) {
            let preview = &*services.preview;
            preview.start(480, 270);
            wait_for(&format!("{name} draws the empty {shown:?} widget"), || {
                preview.source_sizes().contains_key(&source)
            });
            // The chat keeps its messages: only the first view starts dark.
            if name == "the stage" {
                assert!(!lit(preview), "{name}: nothing arrived for {shown:?} yet");
            }
            arrive(&services, shown, source);
            wait_for(&format!("{name} draws what arrived for {shown:?}"), || {
                lit(preview)
            });
            assert_eq!(not_drawn(preview), Vec::<String>::new(), "{name}");
            preview.stop();
            // The next view starts with no alert left over.
            services.alerts.clear(source);
        }
    }
}

/// The stage and the Program view follow a collection switch one after the
/// other: an alert under way in one collection is not drawn in the widget
/// that has its number in the other (ADR-0350).
#[test]
fn an_alert_does_not_follow_the_previews_into_another_collection() {
    if !has_fonts() {
        return;
    }
    let (mut services, source) = showing(Shown::Alert, Size::new(1920, 1080), 120);
    let scenes = &services.scenes.service;
    let SourceKind::AlertWidget(widget) = scenes.snapshot().source(source).unwrap().kind.clone()
    else {
        panic!("an alert widget");
    };
    let widget = AlertWidget {
        // The most a widget takes.
        shown_secs: 60,
        ..widget
    };
    scenes
        .set_source_kind(source, SourceKind::AlertWidget(widget), None)
        .unwrap();
    let mut document = scenes.document();
    let library = Arc::new(InMemorySceneLibrary::default());
    let first = library.create(&document).unwrap();
    document.collection.rename("Other").unwrap();
    let other = library.create(&document).unwrap();
    library.set_current(&first).unwrap();
    let collections = SceneCollections::open(library).unwrap().collections;
    services.scenes.service = Arc::clone(collections.service());
    let media = media(Some(Widgets::of(&services)));
    let views = previews(services.clone(), &media);
    for (name, view) in &views {
        view.preview.start(480, 270);
        wait_for(&format!("{name} draws the empty widget"), || {
            view.preview.source_sizes().contains_key(&source)
        });
    }
    // Three minutes of alerts: more than anything below waits for.
    for tag in [
        AlertKindTag::Raid,
        AlertKindTag::Cheer,
        AlertKindTag::Follow,
    ] {
        let platform = PlatformId::new(PLATFORM);
        services.alerts.test(source, tag, platform, now()).unwrap();
    }
    for (name, view) in &views {
        wait_for(&format!("{name} draws the alert"), || lit(&*view.preview));
    }
    collections.switch(&other).unwrap();
    for (name, view) in &views {
        wait_for(&format!("{name} draws the other widget"), || {
            !lit(&*view.preview) && view.preview.source_sizes().contains_key(&source)
        });
    }
    let shown = |opened| {
        let now = services.alerts.clock();
        services.alerts.shown((opened, source), now)
    };
    assert_eq!((shown(0), shown(1)), (None, None));
    for (_, view) in &views {
        view.preview.stop();
    }
}

#[test]
fn previews_given_no_widgets_say_so() {
    for (shown, reason) in [
        (
            Shown::Chat,
            "The chat widget is not drawn on the canvas yet.",
        ),
        (
            Shown::Alert,
            "The alert widget is not drawn on the canvas yet.",
        ),
    ] {
        let (services, _) = showing(shown, Size::new(1920, 1080), 120);
        let preview =
            crate::program_preview(Arc::clone(&services.scenes.service), ports(), &media(None));
        preview.start(192, 108);
        wait_for("the reason", || not_drawn(&preview) == [reason]);
        preview.stop();
    }
}

/// How many hold the chat and the alerts of `services`.
fn holders(services: &UiServices) -> (usize, usize) {
    (
        Arc::strong_count(&services.chat),
        Arc::strong_count(&services.alerts),
    )
}

#[test]
fn every_canvas_of_the_app_holds_the_chat_and_the_alerts_of_the_views() {
    let services = UiServices::in_memory();
    let bare = holders(&services);
    // The stage, the studio's Program view, the Mobile Program beside it,
    // the scene prepared for Mobile, and what the projectors' pictures are
    // made from (ADR-0291, ADR-0334).
    let services = crate::with_program_preview(services);
    let alone = holders(&services);
    assert_eq!(
        alone,
        (bare.0 + 5, bare.1 + 5),
        "the four previews and the projectors"
    );
    assert_eq!(services.preview.status(), PreviewStatus::Stopped);
    assert_eq!(services.studio.program.status(), PreviewStatus::Stopped);

    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let images: Arc<dyn StillImageLoader> = Arc::new(ImageFileLoader::new());
    let audio = Arc::new(sound::AppAudio::unavailable(
        sound::NoSound::NoDevices,
        sound::AudioEncoders::platform(),
    ));
    // The canvases are composed on Windows only so far.
    let held = if cfg!(windows) {
        (alone.0 + 1, alone.1 + 1)
    } else {
        alone
    };

    // Record, Go Live and the canvases beside them.
    let program = crate::program_and_canvases(&services, &clock, &audio, &images);
    assert_eq!(holders(&services), held, "the program");
    drop(program);
    assert_eq!(holders(&services), alone, "let go with the program");

    // The virtual camera.
    let camera = crate::fed_camera(&services, images, &clock);
    assert_eq!(holders(&services), held, "the camera");
    drop(camera);
    assert_eq!(holders(&services), alone, "let go with the camera");

    // A widget joins no chat by itself.
    assert_eq!(services.chat.channels(), []);
}
