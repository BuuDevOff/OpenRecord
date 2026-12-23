//! The panels' windows on GPUI's test platform (ADR-0040): the shell, or
//! the Production view alone, over in-memory services, every window drawn
//! into memory and nothing on screen. Panels leave and come back by
//! pointer and by keyboard; the workspace store of one run is given to the
//! next, as after a restart.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    px, size, AnyWindowHandle, DisplayId, Entity, Modifiers, TestAppContext, VisualTestContext,
    Window,
};
use openrecord_application::in_memory::InMemoryWorkspaceStore;
use openrecord_application::ports::chat::{
    ChatCapabilities, ChatConnection, ChatError, ChatEvent, ChatProvider, ChatSink, ChatStatus,
};
use openrecord_application::ports::panel_windows::{PanelKind, PanelWindow, PanelWindows};
use openrecord_application::ports::preferences::WindowPlacement;
use openrecord_application::ports::start_history::StartRecord;
use openrecord_application::ports::workspace::WorkspaceStore;
use openrecord_application::services::safe_mode::StartupMode;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::{Destination, Protocol};

use super::store::SAVE_DELAY;
use super::*;
use crate::locale::Locale;
use crate::test_keys::{key_down, press};
use crate::theme::{Appearance, ThemeKind, ThemeSettings};
use crate::views::production::sampling::SAMPLE_PERIOD;
use crate::views::production::TabView;
use crate::views::Shell;

mod canvas_menu;
mod small_window;

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);

/// Where each panel is drawn in the main window.
const DOCKED: [(PanelKind, &str); 6] = [
    (PanelKind::Scenes, "scenes-panel"),
    (PanelKind::Channels, "channels-panel"),
    (PanelKind::Mixer, "mixer-dock"),
    (PanelKind::Chat, "chat-drawer"),
    (PanelKind::Performance, "performance-drawer"),
    (PanelKind::Recordings, "library-drawer"),
];

/// The app's main window and its Production tab.
struct Rig {
    cx: VisualTestContext,
    view: Entity<ProductionView>,
    main: AnyWindowHandle,
}

/// The Production tab alone in a 1440 x 900 window over `services`.
fn open_with(services: UiServices) -> Rig {
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let view = window.root(&mut app).expect("the view");
    rig(&app, window.into(), view)
}

/// The whole shell, as the app opens it, over `services`.
fn open_shell(services: UiServices) -> Rig {
    let mut app = TestAppContext::single();
    app.set_global(services);
    let window = app.open_window(size(px(1440.0), px(900.0)), |window, cx| {
        Shell::new(ThemeSettings::default(), window, cx)
    });
    let shell = window.root(&mut app).expect("the shell");
    let view = shell.read_with(&app, |shell, _| shell.production().clone());
    rig(&app, window.into(), view)
}

fn rig(app: &TestAppContext, main: AnyWindowHandle, view: Entity<ProductionView>) -> Rig {
    let mut cx = VisualTestContext::from_window(main, app);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    frames(&mut cx, 20);
    Rig { cx, view, main }
}

fn over(store: &Arc<InMemoryWorkspaceStore>) -> UiServices {
    UiServices {
        workspace: Arc::clone(store) as Arc<dyn WorkspaceStore>,
        ..UiServices::in_memory()
    }
}

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let at = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("nothing tagged {selector} was drawn"))
        .center();
    cx.simulate_click(at, Modifiers::none());
    frames(cx, 3);
}

fn detach_selector(kind: PanelKind) -> &'static str {
    match kind {
        PanelKind::Scenes => "panel-detach-scenes",
        PanelKind::Channels => "panel-detach-channels",
        PanelKind::Mixer => "panel-detach-mixer",
        PanelKind::Chat => "panel-detach-chat",
        PanelKind::Performance => "panel-detach-performance",
        PanelKind::Recordings => "panel-detach-recordings",
    }
}

fn content_selector(kind: PanelKind) -> &'static str {
    match kind {
        PanelKind::Scenes => "panel-content-scenes",
        PanelKind::Channels => "panel-content-channels",
        PanelKind::Mixer => "panel-content-mixer",
        PanelKind::Chat => "panel-content-chat",
        PanelKind::Performance => "panel-content-performance",
        PanelKind::Recordings => "panel-content-recordings",
    }
}

impl Rig {
    /// Press the button of `kind`'s window that brings the panel back.
    fn bring_back(&mut self, kind: PanelKind) {
        let mut panel = self.panel(kind);
        let at = panel.debug_bounds("panel-return").expect("drawn").center();
        panel.simulate_click(at, Modifiers::none());
        frames(&mut self.cx, 3);
    }

    fn drawer(&mut self, kind: PanelKind) {
        if let Some(drawer) = drawer_of(kind) {
            self.view
                .update(&mut self.cx, |view, cx| view.toggle_drawer(drawer, cx));
            frames(&mut self.cx, 3);
        }
    }

    fn out(&self) -> Vec<PanelKind> {
        self.view.read_with(&self.cx, |view, _| {
            view.panels.out.keys().copied().collect()
        })
    }

    fn kept(&self) -> PanelWindows {
        self.view
            .read_with(&self.cx, |view, _| view.panels.kept.windows().clone())
    }

    /// The window `kind` is in.
    fn window(&self, kind: PanelKind) -> WindowHandle<PanelView> {
        self.view
            .read_with(&self.cx, |view, _| match view.panels.out.get(&kind) {
                Some(Slot::Open(window)) => *window,
                other => panic!("{kind:?} has no window: {other:?}"),
            })
    }

    /// The window `kind` is in, to draw and press in.
    fn panel(&self, kind: PanelKind) -> VisualTestContext {
        let mut cx = VisualTestContext::from_window(self.window(kind).into(), &self.cx);
        frames(&mut cx, 3);
        cx
    }

    /// Let the delayed saves run.
    fn rest(&mut self) {
        self.cx.executor().advance_clock(SAVE_DELAY * 2);
        self.cx.run_until_parked();
    }
}

fn place(x: i32) -> WindowPlacement {
    WindowPlacement {
        x,
        y: 60,
        width: 420,
        height: 500,
        maximized: false,
        display: None,
    }
}

/// A store in which `kinds` were out of the main window when it closed.
fn left_out(kinds: &[PanelKind]) -> Arc<InMemoryWorkspaceStore> {
    let windows = kinds
        .iter()
        .map(|panel| PanelWindow {
            panel: *panel,
            open: true,
            placement: place(100),
        })
        .collect();
    let store = Arc::new(InMemoryWorkspaceStore::default());
    store
        .save_panel_windows(&PanelWindows::new(windows).expect("valid windows"))
        .expect("kept in memory");
    store
}

#[test]
fn every_panel_leaves_on_a_click_and_comes_back_when_its_window_closes() {
    for (kind, docked) in DOCKED {
        let mut rig = open_with(UiServices::in_memory());
        rig.drawer(kind);
        assert!(rig.cx.debug_bounds(docked).is_some(), "{kind:?} is docked");
        let stage = rig.cx.debug_bounds("stage-host").expect("the preview");

        click(&mut rig.cx, detach_selector(kind));
        assert_eq!(rig.cx.windows().len(), 2, "{kind:?} has one window");
        assert!(
            rig.cx.debug_bounds(docked).is_none(),
            "{kind:?} is drawn in one window only"
        );
        let mut panel = rig.panel(kind);
        let content = panel
            .debug_bounds(content_selector(kind))
            .unwrap_or_else(|| panic!("{kind:?} is not drawn in its window"));
        assert!(
            f32::from(content.size.width) > 200.0,
            "{kind:?}: {content:?}"
        );
        assert!(
            f32::from(content.size.height) > 200.0,
            "{kind:?}: {content:?}"
        );
        assert!(
            panel.debug_bounds(detach_selector(kind)).is_none(),
            "{kind:?} is out already"
        );
        if matches!(
            kind,
            PanelKind::Scenes | PanelKind::Channels | PanelKind::Mixer
        ) {
            let wider = rig.cx.debug_bounds("stage-host").expect("the preview");
            assert!(
                f32::from(wider.size.width) * f32::from(wider.size.height)
                    > f32::from(stage.size.width) * f32::from(stage.size.height) + 1.0,
                "{kind:?} leaves its room to the preview"
            );
        }

        // The user closes the window.
        panel.update(|window, _| window.remove_window());
        frames(&mut rig.cx, 3);
        assert_eq!(rig.cx.windows().len(), 1, "{kind:?}");
        assert_eq!(rig.out(), []);
        assert!(rig.cx.debug_bounds(docked).is_some(), "{kind:?} is back");
    }
}

#[test]
fn the_window_button_brings_the_panel_back_and_keeps_its_place() {
    let store = Arc::new(InMemoryWorkspaceStore::default());
    let mut rig = open_with(over(&store));
    click(&mut rig.cx, "panel-detach-mixer");
    rig.panel(PanelKind::Mixer)
        .simulate_resize(size(px(700.0), px(260.0)));
    rig.rest();
    let kept = store.panel_windows().expect("read");
    let mixer = kept.of(PanelKind::Mixer).expect("kept with the layout");
    assert!(mixer.open);
    assert_eq!((mixer.placement.width, mixer.placement.height), (700, 260));

    rig.bring_back(PanelKind::Mixer);
    assert_eq!(rig.out(), []);
    rig.rest();
    let kept = store.panel_windows().expect("read");
    let docked = kept.of(PanelKind::Mixer).expect("its place is remembered");
    assert!(!docked.open);
    assert_eq!(docked.placement.width, 700);

    // Out again: the size it had.
    click(&mut rig.cx, "panel-detach-mixer");
    let again = rig
        .panel(PanelKind::Mixer)
        .update(|window, _| window.viewport_size());
    assert_eq!(again, size(px(700.0), px(260.0)));
}

#[test]
fn a_panel_opens_again_at_the_next_start_only_if_it_was_out() {
    let store = Arc::new(InMemoryWorkspaceStore::default());
    let mut rig = open_with(over(&store));
    click(&mut rig.cx, "panel-detach-scenes");
    click(&mut rig.cx, "panel-detach-mixer");
    rig.bring_back(PanelKind::Mixer);
    // The main window closes before any delayed save: every window goes,
    // and nothing is left to keep the app running.
    let main = rig.main;
    let Rig { cx, view, .. } = rig;
    drop(view);
    let app: &TestAppContext = &cx;
    app.update(|cx| main.update(cx, |_, window, _| window.remove_window()))
        .expect("the main window");
    app.run_until_parked();
    assert!(app.windows().is_empty(), "{:?}", app.windows());

    // The next test platform gives its display another identifier; here it
    // is the same display.
    let kept = store.panel_windows().expect("saved as the window closed");
    let same_display = kept
        .all()
        .iter()
        .map(|window| PanelWindow {
            placement: WindowPlacement {
                display: None,
                ..window.placement.clone()
            },
            ..window.clone()
        })
        .collect();
    store
        .save_panel_windows(&PanelWindows::new(same_display).expect("valid windows"))
        .expect("kept in memory");
    let mut rig = open_with(over(&store));
    assert_eq!(rig.out(), [PanelKind::Scenes]);
    assert_eq!(rig.cx.windows().len(), 2);
    let mut scenes = rig.panel(PanelKind::Scenes);
    assert!(scenes.debug_bounds("scenes-panel").is_some());
    assert!(
        rig.cx.update(|window, _| window.is_window_active()),
        "the main window keeps the front"
    );
}

#[test]
fn a_panel_returns_to_its_dock_when_its_display_goes_away() {
    let mut rig = open_with(UiServices::in_memory());
    click(&mut rig.cx, "panel-detach-mixer");
    assert_eq!(rig.out(), [PanelKind::Mixer]);
    // Another display comes and goes: the panel stays.
    rig.cx.simulate_display_added(DisplayId::new(7), None);
    rig.cx.simulate_display_removed(DisplayId::new(7));
    frames(&mut rig.cx, 2);
    assert_eq!(rig.out(), [PanelKind::Mixer]);

    rig.cx.simulate_display_removed(DisplayId::new(1));
    frames(&mut rig.cx, 2);
    assert_eq!(rig.out(), []);
    assert_eq!(rig.cx.windows().len(), 1);
    assert!(rig.cx.debug_bounds("mixer-dock").is_some());
    assert!(!rig.kept().of(PanelKind::Mixer).expect("remembered").open);
}

#[test]
fn a_panel_whose_display_is_gone_at_start_stays_in_its_dock() {
    let store = left_out(&[PanelKind::Mixer]);
    let mut windows = PanelWindows::default();
    windows.place(
        PanelKind::Mixer,
        WindowPlacement {
            display: Some("a-display-unplugged-since".to_owned()),
            ..place(100)
        },
    );
    store.save_panel_windows(&windows).expect("kept");
    let mut rig = open_with(over(&store));
    assert_eq!(rig.out(), []);
    assert_eq!(rig.cx.windows().len(), 1);
    assert!(rig.cx.debug_bounds("mixer-dock").is_some());
    rig.rest();
    let kept = store.panel_windows().expect("read");
    assert!(!kept.of(PanelKind::Mixer).expect("remembered").open);
}

#[test]
fn safe_mode_keeps_every_panel_in_the_main_window() {
    let store = left_out(&[PanelKind::Mixer, PanelKind::Chat]);
    let mut services = over(&store);
    services.startup.mode = StartupMode::decide(true, StartRecord::default());
    let mut rig = open_with(services);
    assert_eq!(rig.cx.windows().len(), 1);
    assert!(rig.cx.debug_bounds("mixer-dock").is_some());
    for kind in PanelKind::ALL {
        assert!(
            rig.cx.debug_bounds(detach_selector(kind)).is_none(),
            "{kind:?} offers a window"
        );
        rig.view
            .update(&mut rig.cx, |view, cx| view.detach_panel(kind, cx));
    }
    frames(&mut rig.cx, 2);
    assert_eq!(rig.cx.windows().len(), 1);
    // What the normal start left is not touched.
    rig.rest();
    assert!(store.panel_windows().expect("read").all()[0].open);
}

#[test]
fn the_shortcuts_of_the_tab_work_in_a_panel_window() {
    let mut rig = open_with(UiServices::in_memory());
    rig.drawer(PanelKind::Chat);
    click(&mut rig.cx, "panel-detach-chat");
    let mut chat = rig.panel(PanelKind::Chat);
    assert!(chat.update(|window, _| window.is_window_active()));

    // Another panel's shortcut acts on the main window.
    press(&mut chat, "secondary-shift-p");
    frames(&mut rig.cx, 2);
    assert!(rig.cx.debug_bounds("performance-drawer").is_some());
    // Escape is the main window's: nothing closes.
    press(&mut chat, "escape");
    frames(&mut rig.cx, 2);
    assert!(rig.cx.debug_bounds("performance-drawer").is_some());
    assert_eq!(rig.out(), [PanelKind::Chat]);

    // From the main window, the chat's shortcut brings its window forward;
    // from its own window, it brings the chat back.
    rig.cx.update(|window, _| window.activate_window());
    frames(&mut rig.cx, 2);
    press(&mut rig.cx, "secondary-shift-c");
    frames(&mut rig.cx, 2);
    assert_eq!(rig.out(), [PanelKind::Chat]);
    assert!(chat.update(|window, _| window.is_window_active()));
    // The window is gone before the key comes up.
    key_down(&mut chat, "secondary-shift-c", false);
    frames(&mut rig.cx, 3);
    assert_eq!(rig.out(), []);
    assert!(rig.cx.debug_bounds("chat-drawer").is_some());
}

#[test]
fn a_panel_leaves_and_comes_back_from_the_keyboard() {
    let mut rig = open_with(UiServices::in_memory());
    let button = rig
        .view
        .read_with(&rig.cx, |view, _| view.panels.button_view(PanelKind::Mixer));
    let mut reached = false;
    for _ in 0..80 {
        press(&mut rig.cx, "tab");
        frames(&mut rig.cx, 1);
        reached = rig
            .cx
            .update(|window, cx| button.read(cx).is_focused(window));
        if reached {
            break;
        }
    }
    assert!(reached, "Tab never reached the mixer's button");
    press(&mut rig.cx, "enter");
    frames(&mut rig.cx, 3);
    assert_eq!(rig.out(), [PanelKind::Mixer]);

    let mut mixer = rig.panel(PanelKind::Mixer);
    press(&mut mixer, "tab");
    frames(&mut mixer, 1);
    press(&mut mixer, "enter");
    frames(&mut rig.cx, 3);
    assert!(rig.out().is_empty(), "the first stop brings the panel back");
}

#[test]
fn a_panel_window_follows_the_theme_the_language_and_the_scale() {
    let mut rig = open_with(UiServices::in_memory());
    rig.cx
        .update(|_, cx| cx.set_global(Locale::from_system_tags(["en-US"])));
    click(&mut rig.cx, "panel-detach-channels");
    let mut channels = rig.panel(PanelKind::Channels);
    assert_eq!(
        channels.window_title().as_deref(),
        Some("Channels - Open Record")
    );
    let opaque = ThemeSettings {
        theme: ThemeKind::LightGlass,
        opaque: true,
        ..ThemeSettings::default()
    };
    let window = rig.window(PanelKind::Channels);
    let background = |cx: &TestAppContext| {
        window
            .read_with(cx, |view, _| view.background())
            .expect("the window")
    };
    assert_ne!(background(&rig.cx), opaque.background_appearance());
    rig.cx.update(|_, cx| {
        cx.set_global(Appearance { settings: opaque });
        cx.set_global(Locale::from_system_tags(["fr-FR"]));
        cx.refresh_windows();
    });
    frames(&mut channels, 2);
    assert_eq!(background(&rig.cx), opaque.background_appearance());
    assert_eq!(
        channels.window_title().as_deref(),
        Some("Chaînes - Open Record")
    );

    let height = |cx: &mut VisualTestContext| {
        f32::from(cx.debug_bounds("panel-return").expect("drawn").size.height)
    };
    let before = height(&mut channels);
    rig.cx.update(|_, cx| {
        crate::views::shell::display_settings::change(cx, |settings| settings.ui_scale = 125);
    });
    frames(&mut channels, 2);
    let after = height(&mut channels);
    assert!((after - before * 1.25).abs() < 0.6, "{before} to {after}");
}

#[test]
fn the_button_of_a_rail_that_is_out_brings_its_window_forward() {
    let mut rig = open_with(UiServices::in_memory());
    let layout = rig
        .view
        .read_with(&rig.cx, |view, _| view.workspace.layout());
    for (kind, button) in [
        (PanelKind::Scenes, "layout-left-rail"),
        (PanelKind::Channels, "layout-right-rail"),
    ] {
        click(&mut rig.cx, detach_selector(kind));
        rig.cx.update(|window, _| window.activate_window());
        frames(&mut rig.cx, 2);
        click(&mut rig.cx, button);
        assert!(rig.out().contains(&kind));
        let mut panel = rig.panel(kind);
        assert!(
            panel.update(|window, _| window.is_window_active()),
            "{kind:?}"
        );
        rig.cx.update(|window, _| window.activate_window());
        frames(&mut rig.cx, 2);
    }
    assert_eq!(
        rig.view
            .read_with(&rig.cx, |view, _| view.workspace.layout()),
        layout,
        "nothing is folded"
    );
    // With a drawer in it, the rail is there again and folds as before.
    rig.drawer(PanelKind::Performance);
    assert!(rig.cx.debug_bounds("performance-drawer").is_some());
    click(&mut rig.cx, "layout-right-rail");
    assert!(rig.cx.debug_bounds("performance-drawer").is_none());
}

#[test]
fn resetting_the_layout_brings_every_panel_back() {
    let mut rig = open_with(UiServices::in_memory());
    click(&mut rig.cx, "panel-detach-mixer");
    click(&mut rig.cx, "panel-detach-scenes");
    rig.drawer(PanelKind::Chat);
    click(&mut rig.cx, "panel-detach-chat");
    assert_eq!(rig.cx.windows().len(), 4);
    let view = rig.view.clone();
    rig.cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.run_layout_command(
                crate::views::production::workspace::MenuCommand::Reset,
                window,
                cx,
            );
        });
    });
    frames(&mut rig.cx, 3);
    assert_eq!(rig.out(), []);
    assert_eq!(rig.cx.windows().len(), 1);
}

#[test]
fn the_performance_window_samples_while_the_tab_is_hidden_and_stops_with_it() {
    let mut rig = open_with(UiServices::in_memory());
    rig.drawer(PanelKind::Performance);
    click(&mut rig.cx, "panel-detach-performance");
    let mut panel = rig.panel(PanelKind::Performance);
    let sampling = |rig: &Rig| {
        rig.view
            .read_with(&rig.cx, |view, _| view.gate.is_running())
    };
    // The main window is minimised, then another tab hides Production.
    rig.view.update(&mut rig.cx, ProductionView::hide);
    rig.cx
        .simulate_visibility_change(gpui::WindowVisibility::Hidden);
    for _ in 0..4 {
        rig.cx.executor().advance_clock(SAMPLE_PERIOD);
        rig.cx.run_until_parked();
        frames(&mut panel, 1);
        assert!(sampling(&rig));
    }
    // Back on the tab: it is read again though sampling never stopped.
    rig.cx
        .simulate_visibility_change(gpui::WindowVisibility::Visible);
    rig.cx.update(|window, _| window.refresh());
    frames(&mut rig.cx, 2);
    assert!(rig
        .view
        .read_with(&rig.cx, |view, _| view.tab == TabView::Seen));
    rig.cx
        .simulate_visibility_change(gpui::WindowVisibility::Hidden);
    // The panel's window is minimised too: nothing is sampled any more.
    panel.simulate_visibility_change(gpui::WindowVisibility::Hidden);
    rig.cx.executor().advance_clock(SAMPLE_PERIOD * 2);
    rig.cx.run_until_parked();
    assert!(!sampling(&rig));
}

/// A read-only Twitch provider that counts its joins.
#[derive(Default)]
struct Counting(AtomicUsize);

struct Joined;

impl ChatConnection for Joined {
    fn send(&mut self, _: &str) -> Result<(), ChatError> {
        Err(ChatError::ReadOnly)
    }
}

impl ChatProvider for Counting {
    fn platform(&self) -> PlatformId {
        PlatformId::new("twitch")
    }

    fn capabilities(&self) -> ChatCapabilities {
        ChatCapabilities::read_only()
    }

    fn join(&self, _: &str, sink: Arc<dyn ChatSink>) -> Result<Box<dyn ChatConnection>, ChatError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        sink.deliver(ChatEvent::Status(ChatStatus::Joined));
        Ok(Box::new(Joined))
    }
}

/// Services over `store` whose chat provider counts its joins, with one
/// enabled Twitch destination.
fn with_chat(store: &Arc<InMemoryWorkspaceStore>) -> (UiServices, Arc<Counting>) {
    let provider = Arc::new(Counting::default());
    let mut services = over(store);
    services.chat_providers = vec![Arc::clone(&provider) as Arc<dyn ChatProvider>];
    services
        .destinations
        .upsert(Destination {
            id: DestinationId::from_raw(1),
            platform: PlatformId::new("twitch"),
            channel: "nova".into(),
            protocol: Protocol::Rtmps,
            ingest_url: None,
            enabled: true,
        })
        .expect("added");
    (services, provider)
}

#[test]
fn a_chat_window_opened_with_the_app_joins_nothing_until_asked() {
    let (services, provider) = with_chat(&left_out(&[PanelKind::Chat]));
    let rig = open_with(services);
    assert_eq!(rig.out(), [PanelKind::Chat]);
    let mut chat = rig.panel(PanelKind::Chat);
    frames(&mut chat, 30);
    assert_eq!(provider.0.load(Ordering::SeqCst), 0, "no server at start");
    click(&mut chat, "panel-chat-join");
    assert_eq!(provider.0.load(Ordering::SeqCst), 1);
    assert!(chat.debug_bounds("panel-chat-join").is_none());
}

/// Its display unplugged is not the user asking for the chats, and neither
/// is closing the window.
#[test]
fn a_chat_that_waits_still_joins_nothing_back_in_its_dock() {
    for unplugged in [true, false] {
        let (services, provider) = with_chat(&left_out(&[PanelKind::Chat]));
        let mut rig = open_with(services);
        if unplugged {
            rig.cx.simulate_display_removed(DisplayId::new(1));
        } else {
            rig.panel(PanelKind::Chat)
                .update(|window, _| window.remove_window());
        }
        frames(&mut rig.cx, 30);
        assert_eq!(rig.out(), []);
        assert!(rig.cx.debug_bounds("chat-drawer").is_some());
        assert_eq!(provider.0.load(Ordering::SeqCst), 0, "{unplugged}");
        // The dock offers to join them, as the window did.
        click(&mut rig.cx, "panel-chat-join");
        assert_eq!(provider.0.load(Ordering::SeqCst), 1);
        assert!(rig.cx.debug_bounds("panel-chat-join").is_none());
    }
}

#[test]
fn opening_the_drawer_of_a_chat_that_waits_joins_it() {
    let (services, provider) = with_chat(&left_out(&[PanelKind::Chat]));
    let mut rig = open_with(services);
    rig.bring_back(PanelKind::Chat);
    // Hidden, then opened: the user's own act (ADR-0255).
    rig.drawer(PanelKind::Chat);
    assert_eq!(provider.0.load(Ordering::SeqCst), 0);
    rig.drawer(PanelKind::Chat);
    assert_eq!(provider.0.load(Ordering::SeqCst), 1);
    assert!(rig.cx.debug_bounds("panel-chat-join").is_none());
}

#[test]
fn a_waiting_chat_window_is_joined_from_the_keyboard() {
    let (services, provider) = with_chat(&left_out(&[PanelKind::Chat]));
    let rig = open_with(services);
    let mut chat = rig.panel(PanelKind::Chat);
    frames(&mut chat, 2);
    // The button that brings the panel back, then Join.
    for key in ["tab", "tab", "enter"] {
        press(&mut chat, key);
        frames(&mut chat, 1);
    }
    assert_eq!(rig.out(), [PanelKind::Chat]);
    assert_eq!(provider.0.load(Ordering::SeqCst), 1);
}

#[test]
fn a_pinned_chat_keeps_its_messages_through_its_window_and_comes_back_pinned() {
    let (services, provider) = with_chat(&Arc::new(InMemoryWorkspaceStore::default()));
    let mut rig = open_with(services);
    rig.drawer(PanelKind::Chat);
    click(&mut rig.cx, "chat-pin");
    assert_eq!(provider.0.load(Ordering::SeqCst), 1);
    click(&mut rig.cx, "panel-detach-chat");
    let shown = rig.view.read_with(&rig.cx, |view, _| view.chat.clone());
    let mut chat = rig.panel(PanelKind::Chat);
    assert!(chat.debug_bounds("panel-chat-join").is_none());
    assert_eq!(
        provider.0.load(Ordering::SeqCst),
        1,
        "the same chat, not joined again"
    );
    rig.bring_back(PanelKind::Chat);
    rig.view.read_with(&rig.cx, |view, _| {
        assert_eq!(view.chat, shown);
        assert!(view.surfaces.is_chat_pinned());
    });
}

#[test]
fn in_the_app_a_panel_window_reaches_settings_and_closes_with_the_main_window() {
    let mut rig = open_shell(UiServices::in_memory());
    click(&mut rig.cx, "panel-detach-channels");
    click(&mut rig.cx, "panel-detach-mixer");
    assert_eq!(rig.cx.windows().len(), 3);
    // The empty channel list's button opens Settings in the main window,
    // which comes to the front; the panels stay.
    let mut channels = rig.panel(PanelKind::Channels);
    channels.update(|window, _| window.activate_window());
    rig.view.update(&mut channels, |_, cx| {
        cx.emit(crate::views::production::ProductionEvent::OpenDestinationSettings);
    });
    frames(&mut rig.cx, 3);
    assert!(
        rig.cx.debug_bounds("stage-host").is_none(),
        "Settings is shown"
    );
    assert!(rig.cx.update(|window, _| window.is_window_active()));
    assert!(channels.debug_bounds("panel-content-channels").is_some());

    let main = rig.main;
    let Rig { cx, view, .. } = rig;
    drop(view);
    let app: &TestAppContext = &cx;
    app.update(|cx| main.update(cx, |_, window, _| window.remove_window()))
        .expect("the main window");
    app.run_until_parked();
    assert!(app.windows().is_empty(), "no panel keeps the app alive");
}

#[test]
fn the_pointer_light_does_not_stay_lit_in_the_scenes_window() {
    let mut rig = open_with(UiServices::in_memory());
    rig.cx.update(|_, cx| {
        cx.set_global(Appearance {
            settings: ThemeSettings {
                pointer_sheen: true,
                ..ThemeSettings::default()
            },
        });
        cx.refresh_windows();
    });
    frames(&mut rig.cx, 2);
    let button = detach_selector(PanelKind::Scenes);
    let at = rig.cx.debug_bounds(button).expect("drawn").center();
    rig.cx.simulate_mouse_move(at, None, Modifiers::none());
    frames(&mut rig.cx, 2);
    let lit = |rig: &Rig| {
        rig.view
            .read_with(&rig.cx, |view, cx| view.scenes.read(cx).is_lit(cx))
    };
    assert!(lit(&rig), "the light follows the pointer in the dock");
    click(&mut rig.cx, button);
    assert_eq!(rig.out(), [PanelKind::Scenes]);
    assert!(!lit(&rig));
}

/// GPUI tells a field that it lost the focus in the window it was opened
/// in only: a name typed as the panel moves is saved then.
#[test]
fn a_name_being_typed_is_saved_as_the_scenes_change_window() {
    let (mut rig, service) = canvas_menu::open_scene();
    for (name, leaves) in [("Leaving", true), ("Returning", false)] {
        let mut from = if leaves {
            rig.cx.clone()
        } else {
            rig.panel(PanelKind::Scenes)
        };
        click(&mut from, "scene-row-10");
        press(
            &mut from,
            crate::views::production::scenes::keys::RENAME_KEYS[0],
        );
        frames(&mut from, 2);
        from.simulate_input(name);
        if leaves {
            rig.view.update(&mut rig.cx, |view, cx| {
                view.detach_panel(PanelKind::Scenes, cx);
            });
        } else {
            from.update(|window, _| window.remove_window());
        }
        frames(&mut rig.cx, 3);
        assert_eq!(service.snapshot().scenes()[0].name, name);
    }
}

/// The mixer's window redraws up to 30 times a second: what is typed in
/// the main window must not send the focus there.
#[test]
fn naming_a_layout_keeps_the_keyboard_in_its_menu_while_a_panel_is_out() {
    let mut rig = open_with(UiServices::in_memory());
    click(&mut rig.cx, "panel-detach-mixer");
    let mut mixer = rig.panel(PanelKind::Mixer);
    rig.cx.update(|window, _| window.activate_window());
    rig.view.update(&mut rig.cx, |view, cx| {
        view.workspace.save_current();
        view.workspace_changed(cx);
    });
    frames(&mut rig.cx, 2);
    click(&mut rig.cx, "layout-menu-button");
    rig.cx.simulate_keystrokes("down down down f2");
    frames(&mut rig.cx, 2);
    rig.cx.simulate_input("Just chatting");
    mixer.update(|window, _| window.refresh());
    frames(&mut mixer, 1);
    rig.cx.simulate_keystrokes("enter");
    let view = rig.view.clone();
    let focused = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| view.read(cx).workspace.focus.menu.is_focused(window))
    };
    assert!(focused(&mut rig.cx));
    assert!(!focused(&mut mixer));
}
