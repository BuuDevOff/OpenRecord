//! The inspector's status line (ADR-0197) in a headless window, over a
//! fake preview: the line follows the source, Reconnect shows only for a
//! lost source when the build can reconnect, and pressing it asks for the
//! source to be opened again. Nothing is captured.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{
    div, prelude::*, px, size, Context, Entity, Modifiers, TestAppContext, VisualTestContext,
    Window,
};
use openrecord_application::ports::program::{
    NotDrawn, PreviewFrame, PreviewStatus, ProgramPreview,
};
use openrecord_application::ports::source_status::NoContentProtectionProbe;
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::source_status::SourceReconnects;
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::source::{CaptureTarget, SourceKind};

use super::SourceInspector;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::scenes::source_status::{words, TestWiring, STATUS_INTERVAL};
use crate::views::production::selection::ItemOn;

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);

/// A running preview whose sizes and reasons the test sets.
#[derive(Default)]
struct FakePreview {
    running: Mutex<bool>,
    not_drawn: Mutex<Vec<NotDrawn>>,
    sizes: Mutex<HashMap<SourceId, Size>>,
}

impl ProgramPreview for FakePreview {
    fn status(&self) -> PreviewStatus {
        if *self.running.lock().unwrap() {
            PreviewStatus::Running {
                not_drawn: self.not_drawn.lock().unwrap().clone(),
                problem: None,
            }
        } else {
            PreviewStatus::Stopped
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
}

struct Host {
    inspector: Entity<SourceInspector>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div().size_full().p(px(20.0)).child(self.inspector.clone())
    }
}

struct Rig {
    cx: VisualTestContext,
    inspector: Entity<SourceInspector>,
    preview: Arc<FakePreview>,
    scene: SceneId,
    source: SourceId,
    item: SceneItemId,
}

impl Rig {
    fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.cx.executor().advance_clock(FRAME);
            self.cx.run_until_parked();
            self.cx.update(Window::simulate_next_frame);
            self.cx.run_until_parked();
        }
    }

    fn next_read(&mut self) {
        self.cx.executor().advance_clock(STATUS_INTERVAL);
        self.cx.run_until_parked();
        self.frames(2);
    }

    fn lost(&self) {
        *self.preview.running.lock().unwrap() = true;
        *self.preview.not_drawn.lock().unwrap() = vec![NotDrawn {
            source: self.source,
            reason: "The window was closed.".to_owned(),
        }];
        self.preview.sizes.lock().unwrap().clear();
    }

    fn drawn(&self) {
        *self.preview.running.lock().unwrap() = true;
        self.preview.not_drawn.lock().unwrap().clear();
        self.preview
            .sizes
            .lock()
            .unwrap()
            .insert(self.source, Size::new(640, 360));
    }

    fn shown(&mut self, selector: &'static str) -> bool {
        self.cx.debug_bounds(selector).is_some()
    }

    fn line(&self) -> Option<String> {
        self.inspector.read_with(&self.cx, |inspector, _| {
            inspector
                .status
                .as_ref()
                .map(|inspected| words(&inspected.status))
                .map(|words| words.line().to_string())
        })
    }
}

/// The inspector over a scene with one window source, open on it.
fn open(reconnects: Option<Arc<SourceReconnects>>) -> Rig {
    let mut app = TestAppContext::single();
    let service = Arc::new(SceneService::in_memory());
    let scene = service.add_scene(Some("Main")).expect("a scene");
    service.set_active(scene).expect("active");
    let (source, item) = service
        .add_source(
            scene,
            SourceKind::Window {
                target: Some(CaptureTarget {
                    key: "w:1".to_owned(),
                    label: "Private title".to_owned(),
                }),
                cursor: true,
            },
            Some("Browser"),
        )
        .expect("a source");
    let preview = Arc::new(FakePreview::default());
    let mut services = UiServices::in_memory();
    services.scenes.service = Arc::clone(&service);
    services.preview = Arc::clone(&preview) as Arc<dyn ProgramPreview>;
    app.set_global(services);
    app.set_global(TestWiring {
        reconnects,
        protection: Arc::new(NoContentProtectionProbe),
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(640.0), px(900.0)), |_, cx| Host {
        inspector: cx.new(SourceInspector::new),
    });
    let host = window
        .root(&mut app)
        .expect("the window's root is the host");
    let cx = VisualTestContext::from_window(window.into(), &app);
    let inspector = host.read_with(&cx, |host, _| host.inspector.clone());
    cx.run_until_parked();
    let mut rig = Rig {
        cx,
        inspector,
        preview,
        scene,
        source,
        item,
    };
    let (inspector, scene, item) = (rig.inspector.clone(), rig.scene, rig.item);
    rig.cx.update(|window, cx| {
        inspector.update(cx, |inspector, cx| {
            inspector.open(scene, ItemOn::pc(item), window, cx);
        });
    });
    rig.frames(3);
    rig
}

#[test]
fn the_line_follows_the_source_and_is_gone_while_nothing_is_known() {
    let mut rig = open(None);
    // The preview is stopped: nothing is said.
    assert!(!rig.shown("inspector-status"));
    rig.drawn();
    rig.next_read();
    assert!(rig.shown("inspector-status"));
    assert_eq!(rig.line().as_deref(), Some("Open: Its picture is drawn."));
    rig.lost();
    rig.next_read();
    assert_eq!(rig.line().as_deref(), Some("Lost: The window was closed."));
    // This build cannot reconnect: no button.
    assert!(!rig.shown("inspector-reconnect"));
    *rig.preview.running.lock().unwrap() = false;
    rig.next_read();
    assert!(!rig.shown("inspector-status"));
}

#[test]
fn reconnect_shows_for_a_lost_source_and_asks_for_it_again() {
    let reconnects = Arc::new(SourceReconnects::new());
    let mut seen = reconnects.cursor();
    let mut rig = open(Some(Arc::clone(&reconnects)));
    rig.drawn();
    rig.next_read();
    assert!(!rig.shown("inspector-reconnect"), "an open source");
    rig.lost();
    rig.next_read();
    let at = rig
        .cx
        .debug_bounds("inspector-reconnect")
        .expect("Reconnect is drawn")
        .center();
    rig.cx.simulate_click(at, Modifiers::none());
    rig.cx.run_until_parked();
    assert_eq!(seen.take(), [rig.source]);
    // Closing the inspector forgets the status.
    rig.inspector
        .update(&mut rig.cx, super::SourceInspector::close);
    assert_eq!(rig.line(), None);
}
