//! The source tree saying what each source does (ADR-0197): the status
//! icon and its tooltip on a row, the item menu's status line and
//! Reconnect, and the rail following the preview, in GPUI's test window
//! over a fake preview (nothing on screen, nothing captured).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{px, size, Entity, Modifiers, TestAppContext, VisualTestContext, Window};
use openrecord_application::ports::program::{
    NotDrawn, PreviewFrame, PreviewStatus, ProgramPreview,
};
use openrecord_application::ports::source_status::{
    CaptureProtection, ContentProtectionProbe, NoContentProtectionProbe, SourceStatus,
};
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::source_status::SourceReconnects;
use openrecord_domain::canvas::{FrameRate, Size};
use openrecord_domain::ids::{SceneItemId, SourceId};
use openrecord_domain::source::{CaptureTarget, SourceKind, VideoModeChoice};

use super::menus::{Command, MenuKind, MenuLine};
use super::source_status::{TestWiring, STATUS_INTERVAL};
use super::ScenesRail;
use crate::locale::{choose, Language, LanguageChoice};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::tokens::motion;
use crate::views::production::selection::ItemOn;
use crate::views::production::ProductionView;

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);

/// A preview whose status and sizes the test sets.
#[derive(Default)]
struct FakePreview {
    not_drawn: Mutex<Vec<NotDrawn>>,
    sizes: Mutex<HashMap<SourceId, Size>>,
    other_formats: Mutex<HashMap<SourceId, VideoModeChoice>>,
}

impl FakePreview {
    fn set(&self, not_drawn: Vec<NotDrawn>, sized: &[SourceId]) {
        *self.not_drawn.lock().unwrap() = not_drawn;
        *self.sizes.lock().unwrap() = sized
            .iter()
            .map(|source| (*source, Size::new(640, 360)))
            .collect();
    }
}

impl ProgramPreview for FakePreview {
    fn status(&self) -> PreviewStatus {
        PreviewStatus::Running {
            not_drawn: self.not_drawn.lock().unwrap().clone(),
            problem: None,
        }
    }

    fn start(&self, _width: u32, _height: u32) {}

    fn stop(&self) {}

    fn latest(&self) -> Option<Arc<PreviewFrame>> {
        None
    }

    fn source_sizes(&self) -> Arc<HashMap<SourceId, Size>> {
        Arc::new(self.sizes.lock().unwrap().clone())
    }

    fn other_formats(&self) -> HashMap<SourceId, VideoModeChoice> {
        self.other_formats.lock().unwrap().clone()
    }
}

/// Every window is drawn black for capture.
struct DrawnBlack;

impl ContentProtectionProbe for DrawnBlack {
    fn window_protection(&self, _key: &str) -> CaptureProtection {
        CaptureProtection::DrawnBlack
    }
}

fn target(key: &str) -> CaptureTarget {
    CaptureTarget {
        key: key.to_owned(),
        label: "Private title".to_owned(),
    }
}

struct Opened {
    cx: VisualTestContext,
    rail: Entity<ScenesRail>,
    preview: Arc<FakePreview>,
    /// A window source and its item.
    window: (SourceId, SceneItemId),
    /// A display source and its item.
    display: (SourceId, SceneItemId),
}

impl Opened {
    fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.cx.executor().advance_clock(FRAME);
            self.cx.run_until_parked();
            self.cx.update(Window::simulate_next_frame);
            self.cx.run_until_parked();
        }
    }

    /// Let the rail read the statuses again, and draw.
    fn next_read(&mut self) {
        self.cx.executor().advance_clock(STATUS_INTERVAL);
        self.cx.run_until_parked();
        self.frames(2);
    }

    fn badge(&mut self, item: SceneItemId) -> Option<gpui::Bounds<gpui::Pixels>> {
        self.cx.debug_bounds(Box::leak(
            format!("source-status-{}", item.get()).into_boxed_str(),
        ))
    }

    fn menu(&mut self, item: SceneItemId) -> Vec<String> {
        self.rail.read_with(&self.cx, |rail, _| {
            rail.menu_lines(MenuKind::Item(ItemOn::pc(item)))
                .iter()
                // The name of the item, and its canvas.
                .skip(1)
                .take_while(|line| !matches!(line, MenuLine::Separator))
                .map(|line| match line {
                    MenuLine::Entry(entry) => match &entry.disabled {
                        Some(why) => format!("{} [{why}]", entry.label),
                        None => entry.label.clone(),
                    },
                    MenuLine::Caption(text) => format!("({text})"),
                    MenuLine::Section(title) => format!("# {title}"),
                    MenuLine::Separator => "---".to_owned(),
                })
                .collect()
        })
    }
}

/// Production over a scene showing a window and a display source, with
/// `wiring` handed to the statuses.
fn open(wiring: Option<TestWiring>) -> Opened {
    open_over(wiring, None)
}

/// [`open`], the services sending Reconnect to `reconnects`, as the app
/// wires them.
fn open_over(wiring: Option<TestWiring>, reconnects: Option<Arc<SourceReconnects>>) -> Opened {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let window = scenes
        .add_source(
            scene,
            SourceKind::Window {
                target: Some(target("w:1")),
                cursor: true,
            },
            Some("Browser"),
        )
        .unwrap();
    let display = scenes
        .add_source(
            scene,
            SourceKind::Display {
                target: Some(target("d:1")),
                cursor: true,
            },
            Some("Screen"),
        )
        .unwrap();
    let preview = Arc::new(FakePreview::default());
    let mut services = UiServices::in_memory();
    services.scenes.service = scenes;
    services.preview = Arc::clone(&preview) as Arc<dyn ProgramPreview>;
    services.source_reconnects = reconnects;
    let mut app = TestAppContext::single();
    app.set_global(services);
    if let Some(wiring) = wiring {
        app.set_global(wiring);
    }
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let opened = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let view = opened
        .root(&mut app)
        .expect("the window's root is the view");
    let cx = VisualTestContext::from_window(opened.into(), &app);
    cx.run_until_parked();
    let rail = view.read_with(&cx, |view, _| view.scenes.clone());
    let mut opened = Opened {
        cx,
        rail,
        preview,
        window,
        display,
    };
    opened.frames(2);
    opened
}

fn lost(source: SourceId) -> NotDrawn {
    NotDrawn {
        source,
        reason: "The window was closed.".to_owned(),
    }
}

#[test]
fn only_a_source_that_is_not_simply_open_shows_an_icon_with_its_status() {
    let mut f = open(None);
    let (window, window_item) = f.window;
    let (display, display_item) = f.display;
    f.preview.set(vec![lost(window)], &[display]);
    f.next_read();
    assert!(f.badge(display_item).is_none(), "an open display is quiet");
    let badge = f
        .badge(window_item)
        .expect("the lost window shows its icon");

    // Its tooltip says the status after the usual delay.
    f.cx.simulate_mouse_move(badge.center(), None, Modifiers::none());
    f.frames(1);
    f.cx.executor().advance_clock(motion::TOOLTIP_DELAY);
    f.cx.run_until_parked();
    f.frames(1);
    assert!(f.cx.debug_bounds("tooltip").is_some(), "the tooltip shows");

    let status = f.rail.read_with(&f.cx, |rail, _| {
        rail.item_status(ItemOn::pc(window_item))
            .map(|(_, status)| status.clone())
    });
    assert_eq!(
        status,
        Some(SourceStatus::Lost {
            reason: "The window was closed.".into()
        })
    );
}

#[test]
fn the_rail_follows_the_preview_about_once_a_second() {
    let mut f = open(None);
    let (window, window_item) = f.window;
    let (display, _) = f.display;
    f.preview.set(Vec::new(), &[window, display]);
    f.next_read();
    assert!(f.badge(window_item).is_none());

    // The window closes: nothing changes until the next read.
    f.preview.set(vec![lost(window)], &[display]);
    f.frames(2);
    assert!(f.badge(window_item).is_none(), "not before the next read");
    f.next_read();
    assert!(f.badge(window_item).is_some());

    // It is open again.
    f.preview.set(Vec::new(), &[window, display]);
    f.next_read();
    assert!(f.badge(window_item).is_none());
}

#[test]
fn a_waiting_source_and_a_protected_window_say_so() {
    let mut f = open(Some(TestWiring {
        reconnects: None,
        protection: Arc::new(DrawnBlack),
    }));
    let (window, window_item) = f.window;
    let (_, display_item) = f.display;
    // The window is drawn, the display has no picture yet.
    f.preview.set(Vec::new(), &[window]);
    f.next_read();
    assert!(f.badge(window_item).is_some());
    assert!(f.badge(display_item).is_some());
    assert_eq!(
        f.menu(window_item),
        ["(Protected: The window protects its content: the system draws it black in captures.)"]
    );
    assert_eq!(
        f.menu(display_item),
        ["(Waiting: Waiting for its first picture.)"]
    );
}

#[test]
fn a_camera_already_used_in_another_format_says_so_and_in_which() {
    let mut f = open(None);
    // The status is the same whatever the source: the preview names it.
    let (source, item) = f.window;
    let running = VideoModeChoice {
        width: 1280,
        height: 720,
        frame_rate: FrameRate::FPS_30,
    };
    f.preview.set(Vec::new(), &[source]);
    *f.preview.other_formats.lock().unwrap() = HashMap::from([(source, running)]);
    f.next_read();
    assert!(f.badge(item).is_some(), "the row shows it");
    // Its picture is drawn: nothing to reconnect.
    assert_eq!(
        f.menu(item),
        [
            "(Other format: Open Record already uses this device in 1280×720, 30 fps. \
          This source shows that picture meanwhile.)"
        ]
    );
    f.cx.update(|_, cx| choose(LanguageChoice::Fixed(Language::French), cx));
    let french = f.menu(item);
    f.cx.update(|_, cx| choose(LanguageChoice::Fixed(Language::English), cx));
    assert_eq!(
        french,
        [
            "(Autre format\u{a0}: Open Record utilise déjà ce périphérique en 1280×720, 30 fps. \
          En attendant, cette source montre cette image.)"
        ]
    );

    // The other source goes: the camera runs as this one asks.
    f.preview.other_formats.lock().unwrap().clear();
    f.next_read();
    assert!(f.badge(item).is_none());
}

#[test]
fn the_menu_of_a_lost_source_offers_reconnect_when_the_build_can() {
    let mut f = open(None);
    let (window, window_item) = f.window;
    let (display, display_item) = f.display;
    f.preview.set(vec![lost(window)], &[display]);
    f.next_read();
    assert_eq!(
        f.menu(window_item),
        [
            "(Lost: The window was closed.)",
            "Reconnect [Reconnecting is not available in this build]",
        ]
    );
    // An open source's menu starts with its settings, as before.
    let first = f.rail.read_with(&f.cx, |rail, _| {
        rail.menu_lines(MenuKind::Item(ItemOn::pc(display_item)))
            .get(1)
            .cloned()
    });
    assert!(!matches!(first, Some(MenuLine::Caption(_))), "{first:?}");

    let reconnects = Arc::new(SourceReconnects::new());
    let mut seen = reconnects.cursor();
    let hub = Arc::clone(&reconnects);
    let mut f = open(Some(TestWiring {
        reconnects: Some(hub),
        protection: Arc::new(NoContentProtectionProbe),
    }));
    let (window, window_item) = f.window;
    let (display, _) = f.display;
    f.preview.set(vec![lost(window)], &[display]);
    f.next_read();
    assert_eq!(
        f.menu(window_item),
        ["(Lost: The window was closed.)", "Reconnect"]
    );
    f.rail.update_in(&mut f.cx, |rail, window_, cx| {
        rail.run_command(Command::Reconnect(window), window_, cx);
    });
    assert_eq!(seen.take(), [window]);
}

#[test]
fn reconnect_goes_where_the_services_send_it() {
    let reconnects = Arc::new(SourceReconnects::new());
    let mut seen = reconnects.cursor();
    let mut f = open_over(None, Some(Arc::clone(&reconnects)));
    let (window, window_item) = f.window;
    let (display, _) = f.display;
    f.preview.set(vec![lost(window)], &[display]);
    f.next_read();
    assert_eq!(
        f.menu(window_item),
        ["(Lost: The window was closed.)", "Reconnect"]
    );
    f.rail.update_in(&mut f.cx, |rail, window_, cx| {
        rail.run_command(Command::Reconnect(window), window_, cx);
    });
    assert_eq!(seen.take(), [window]);
}
