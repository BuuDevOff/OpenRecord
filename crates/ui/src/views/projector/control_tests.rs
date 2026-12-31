//! Projectors opened by the user from the shell's menus (ADR-0334), on
//! GPUI's test platform (ADR-0040): the shell over in-memory services and
//! feeds that count their calls. Every window is drawn into memory and
//! nothing is on screen.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{
    px, size, AnyWindowHandle, DisplayId, Modifiers, MouseButton, TestAppContext,
    VisualTestContext, Window,
};
use openrecord_application::in_memory::UnavailableProgramPreview;
use openrecord_application::ports::capture::{DesktopRect, DisplayPictures, PlacedDisplay};
use openrecord_application::ports::program::{PreviewFrame, ProgramPreview};
use openrecord_application::ports::projector::{ProjectorFeeds, ProjectorWindow};
use openrecord_application::ports::start_history::StartRecord;
use openrecord_application::services::safe_mode::StartupMode;
use openrecord_application::services::studio::StudioService;
use openrecord_domain::canvas::{CanvasMode, CanvasSet, CanvasSetup, Size};
use openrecord_domain::ids::{CanvasId, SceneId};
use openrecord_domain::projector::ProjectorSource;
use openrecord_domain::source::CaptureTarget;

use super::control::{self, WATCH_PERIOD};
use super::{window_opened, ProjectorHost};
use crate::locale::{text, Key, Language};
use crate::native::notifications::said;
use crate::services::UiServices;
use crate::test_keys::{key_down, press};
use crate::theme::ThemeSettings;
use crate::views::Shell;

const PC: CanvasId = CanvasId::from_raw(1);
const MOBILE: CanvasId = CanvasId::from_raw(2);
/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);

/// Feeds that keep what they were asked for and draw nothing.
#[derive(Default)]
struct Feeds(Mutex<Vec<ProjectorWindow>>);

impl ProjectorFeeds for Feeds {
    fn feed(&self, window: &ProjectorWindow) -> Arc<dyn ProgramPreview> {
        self.0.lock().unwrap().push(window.clone());
        Arc::new(UnavailableProgramPreview::new("No picture in this test."))
    }
}

struct Rig {
    cx: VisualTestContext,
    main: AnyWindowHandle,
    services: UiServices,
    feeds: Arc<Feeds>,
    /// The scenes there are.
    scenes: [SceneId; 2],
}

/// Services with two scenes, and `feeds` for the projectors.
fn services(feeds: &Arc<Feeds>) -> (UiServices, [SceneId; 2]) {
    let services = UiServices {
        projector_feeds: Some(Arc::clone(feeds) as Arc<dyn ProjectorFeeds>),
        ..UiServices::in_memory()
    };
    let scenes = ["Main", "Break"].map(|name| {
        services
            .scenes
            .service
            .add_scene(Some(name))
            .expect("a scene")
    });
    services
        .scenes
        .service
        .set_active(scenes[0])
        .expect("the active scene");
    (services, scenes)
}

fn rig() -> Rig {
    let feeds = Arc::new(Feeds::default());
    let (services, scenes) = services(&feeds);
    open_shell(services, feeds, scenes)
}

/// The shell over `services`, as the app opens it.
fn open_shell(services: UiServices, feeds: Arc<Feeds>, scenes: [SceneId; 2]) -> Rig {
    let mut app = TestAppContext::single();
    app.set_global(services.clone());
    let window = app.open_window(size(px(1440.0), px(900.0)), |window, cx| {
        Shell::new(ThemeSettings::default(), window, cx)
    });
    let cx = VisualTestContext::from_window(window.into(), &app);
    let mut rig = Rig {
        cx,
        main: window.into(),
        services,
        feeds,
        scenes,
    };
    rig.frames(20);
    rig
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

    fn click(&mut self, selector: &'static str) {
        let at = self
            .cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("nothing tagged {selector} was drawn"))
            .center();
        self.cx.simulate_click(at, Modifiers::none());
        self.frames(3);
    }

    /// Open the menu of the second scene with a right click.
    fn right_click_scene(&mut self) {
        let row: &'static str =
            Box::leak(format!("scene-row-{}", self.scenes[1].get()).into_boxed_str());
        let at = self.cx.debug_bounds(row).expect("the row").center();
        self.cx
            .simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        self.cx
            .simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
        self.frames(3);
    }

    /// Open `source` on the display it was given at start.
    fn open(&mut self, source: ProjectorSource) {
        self.cx.update(|_, cx| {
            let screen = ProjectorHost::screens(cx)[0].key.clone();
            control::toggle(source, &screen, cx);
        });
        self.frames(2);
    }

    /// Let the check of the open projectors come round.
    fn watch(&mut self) {
        self.cx.executor().advance_clock(WATCH_PERIOD);
        self.cx.run_until_parked();
        self.frames(1);
    }

    fn showing(&mut self) -> Vec<ProjectorSource> {
        self.cx.update(|_, cx| {
            ProjectorHost::projectors(cx)
                .iter()
                .map(|open| open.source)
                .collect()
        })
    }

    /// The window of the projector, the only other one.
    fn projector(&mut self) -> VisualTestContext {
        let main = self.main;
        let window = self
            .cx
            .cx
            .update(|cx| cx.windows().into_iter().find(|open| *open != main))
            .expect("the projector's window");
        VisualTestContext::from_window(window, &self.cx.cx)
    }

    fn windows(&mut self) -> usize {
        self.cx.cx.update(|cx| cx.windows().len())
    }

    fn said(&mut self) -> Vec<String> {
        self.cx.update(|_, cx| said(cx))
    }

    fn feeds(&self) -> Vec<ProjectorWindow> {
        self.feeds.0.lock().unwrap().clone()
    }
}

/// The English text of `key`.
fn english(key: Key) -> String {
    text(key, Language::English).to_owned()
}

#[test]
fn nothing_opens_or_is_watched_until_the_user_asks() {
    let feeds = Arc::new(Feeds::default());
    let (mut services, scenes) = services(&feeds);
    services.startup.mode = StartupMode::decide(true, StartRecord::default());
    for safe in [false, true] {
        let (services, feeds) = if safe {
            (services.clone(), Arc::clone(&feeds))
        } else {
            let feeds = Arc::new(Feeds::default());
            (self::services(&feeds).0, feeds)
        };
        let mut rig = open_shell(services, feeds, scenes);
        rig.watch();
        assert_eq!(rig.windows(), 1, "the main window alone");
        assert_eq!(rig.feeds(), []);
        assert!(!rig.cx.update(|_, cx| cx.global::<ProjectorHost>().watching));
    }
}

#[test]
fn the_stage_menu_shows_each_canvas_on_a_display_and_closes_it_again() {
    let mut rig = rig();
    // One display: the Preview, the PC Program, the Mobile Program.
    let expected = [
        (
            "projector-menu-item-0",
            ProjectorSource::Preview(PC),
            Size::new(1920, 1080),
            CanvasMode::Pc,
        ),
        (
            "projector-menu-item-1",
            ProjectorSource::Canvas(PC),
            Size::new(1920, 1080),
            CanvasMode::Pc,
        ),
        (
            "projector-menu-item-2",
            ProjectorSource::Canvas(MOBILE),
            Size::new(1080, 1920),
            CanvasMode::Mobile,
        ),
    ];
    for (entry, source, canvas, mode) in expected {
        rig.click("projector-button");
        rig.click(entry);
        // One projector per display: each replaces the one before.
        assert_eq!(rig.showing(), [source]);
        assert_eq!(rig.windows(), 2);
        let window = rig.feeds().last().cloned().expect("its feed");
        assert_eq!(
            (window.source, window.canvas, window.mode),
            (source, canvas, mode)
        );
        assert!(rig.cx.debug_bounds("projector-menu-item-0").is_none());
    }
    // The same entry again closes it.
    rig.click("projector-button");
    rig.click("projector-menu-item-2");
    assert_eq!(rig.showing(), []);
    assert_eq!(rig.windows(), 1);
    assert_eq!(rig.said(), Vec::<String>::new(), "the user closed it");
}

#[test]
fn the_menu_works_from_the_keyboard_and_moves_no_item() {
    let mut rig = rig();
    rig.click("projector-button");
    let revision = rig.services.scenes.service.revision();
    // The highlight stops at the last entry, the Mobile Program: with no
    // projector open there is nothing to close.
    for key in ["down", "down", "down", "down", "up", "enter"] {
        press(&mut rig.cx, key);
        rig.frames(1);
    }
    rig.frames(2);
    assert_eq!(rig.showing(), [ProjectorSource::Canvas(PC)]);
    assert_eq!(rig.services.scenes.service.revision(), revision);

    // Escape closes the menu only; the button has the focus and opens it.
    press(&mut rig.cx, "enter");
    rig.frames(2);
    assert!(rig.cx.debug_bounds("projector-menu-item-0").is_some());
    press(&mut rig.cx, "escape");
    rig.frames(2);
    assert!(rig.cx.debug_bounds("projector-menu-item-0").is_none());
    assert_eq!(rig.showing().len(), 1);
    // The last entry closes every projector.
    press(&mut rig.cx, "enter");
    rig.frames(2);
    press(&mut rig.cx, "end");
    press(&mut rig.cx, "space");
    rig.frames(2);
    assert_eq!(rig.showing(), []);
    assert_eq!(rig.windows(), 1);
}

#[test]
fn a_press_on_the_button_closes_the_menu_it_opened() {
    let mut rig = rig();
    rig.click("projector-button");
    assert!(rig.cx.debug_bounds("projector-menu-item-0").is_some());
    rig.click("projector-button");
    assert!(rig.cx.debug_bounds("projector-menu-item-0").is_none());
    rig.click("projector-button");
    assert!(rig.cx.debug_bounds("projector-menu-item-0").is_some());
}

#[test]
fn a_scene_menu_shows_its_scene_on_a_display() {
    let mut rig = rig();
    rig.right_click_scene();
    // After Rename, Duplicate, Move up, Move down, Show over all and Remove.
    rig.click("scene-rail-menu-item-6");
    let source = ProjectorSource::Scene {
        scene: rig.scenes[1],
        canvas: PC,
    };
    assert_eq!(rig.showing(), [source]);
    assert_eq!(rig.windows(), 2);

    // The scene is removed: the projector closes and says why.
    rig.services
        .scenes
        .service
        .remove_scene(rig.scenes[1])
        .expect("removed");
    rig.watch();
    assert_eq!(rig.showing(), []);
    assert_eq!(rig.windows(), 1);
    assert_eq!(rig.said(), [english(Key::ProjectorClosedScene)]);
    // Nothing is left to check.
    rig.watch();
    assert!(!rig.cx.update(|_, cx| cx.global::<ProjectorHost>().watching));
}

#[test]
fn a_projector_closes_with_a_word_when_its_display_is_unplugged() {
    let mut rig = rig();
    rig.cx.simulate_display_added(DisplayId::new(7), None);
    rig.click("projector-button");
    // The second display of the first section, the Preview.
    rig.click("projector-menu-item-1");
    assert_eq!(rig.showing(), [ProjectorSource::Preview(PC)]);
    rig.cx.simulate_display_removed(DisplayId::new(7));
    // At once, not at the next check.
    rig.cx.run_until_parked();
    assert_eq!(rig.showing(), []);
    assert_eq!(rig.windows(), 1);
    assert_eq!(rig.said(), [english(Key::ProjectorClosedDisplay)]);
}

#[test]
fn an_open_menu_follows_the_displays_that_come_and_go() {
    let mut rig = rig();
    let (first, second) = (DisplayId::new(1), DisplayId::new(7));
    rig.cx.simulate_display_added(second, None);
    rig.click("projector-button");
    // Two displays under the Preview and each Program.
    assert!(rig.cx.debug_bounds("projector-menu-item-5").is_some());
    let kept = rig
        .cx
        .update(|_, cx| ProjectorHost::screens(cx)[1].key.clone());
    rig.cx.simulate_display_removed(first);
    rig.frames(2);
    assert!(rig.cx.debug_bounds("projector-menu-item-3").is_none());
    // The first entry is the display that is left, and opens there.
    rig.click("projector-menu-item-0");
    let screens = rig.cx.update(|_, cx| {
        ProjectorHost::projectors(cx)
            .into_iter()
            .map(|open| open.screen)
            .collect::<Vec<_>>()
    });
    assert_eq!(screens, [kept]);
}

/// The picker's arrangement of the two displays of a test, which are both
/// 1920 × 1080 logical pixels: first the second one, at 200 %, then the
/// main one, at 150 %.
struct Arrangement;

impl DisplayPictures for Arrangement {
    fn arrangement(&self) -> Result<Vec<PlacedDisplay>, String> {
        let placed = |width, height, primary| PlacedDisplay {
            target: CaptureTarget {
                key: String::new(),
                label: String::new(),
            },
            bounds: DesktopRect::new(0, 0, width, height),
            pixel_size: Size::new(width, height),
            primary,
        };
        Ok(vec![placed(3840, 2160, false), placed(2880, 1620, true)])
    }

    fn still(&self, _: &str, _: u32) -> Result<PreviewFrame, String> {
        Err("No picture in this test.".to_owned())
    }
}

#[test]
fn both_menus_name_the_displays_as_the_picker_of_the_sources_does() {
    for scene_menu in [false, true] {
        let feeds = Arc::new(Feeds::default());
        let (services, scenes) = services(&feeds);
        let services = UiServices {
            display_pictures: Arc::new(Arrangement),
            ..services
        };
        let mut rig = open_shell(services, feeds, scenes);
        rig.cx.simulate_display_added(DisplayId::new(7), None);
        let second = rig
            .cx
            .update(|_, cx| ProjectorHost::screens(cx)[1].key.clone());
        let labels = |rig: &mut Rig| {
            rig.cx.update(|_, cx| {
                control::screen_rows(ProjectorSource::Preview(PC), cx)
                    .into_iter()
                    .map(|row| row.label)
                    .collect::<Vec<_>>()
            })
        };
        // Nothing is asked about the displays before a menu opens.
        assert_eq!(
            labels(&mut rig),
            ["Display 1 (1920 × 1080)", "Display 2 (1920 × 1080)"]
        );
        let first_entry = if scene_menu {
            rig.right_click_scene();
            "scene-rail-menu-item-6"
        } else {
            rig.click("projector-button");
            "projector-menu-item-0"
        };
        assert_eq!(
            labels(&mut rig),
            ["Display 1 (3840 × 2160)", "Display 2 (2880 × 1620)"]
        );
        // The open menu lists them so: its first entry is the picker's
        // first display.
        rig.click(first_entry);
        let screen = rig
            .cx
            .update(|_, cx| ProjectorHost::projectors(cx)[0].screen.clone());
        assert_eq!(screen, second, "scene menu: {scene_menu}");
    }
}

#[test]
fn a_projector_window_that_cannot_open_says_so_and_is_forgotten() {
    let mut rig = rig();
    rig.cx.update(|_, cx| {
        let screen = ProjectorHost::screens(cx)[0].key.clone();
        control::toggle(ProjectorSource::Canvas(PC), &screen, cx);
        // What GPUI answers when the system refuses the window.
        let id = ProjectorHost::projectors(cx)[0].id;
        window_opened(id, &Err(std::io::Error::other("refused").into()), cx);
    });
    rig.watch();
    assert_eq!(rig.showing(), []);
    assert_eq!(rig.windows(), 1);
    assert_eq!(rig.said(), [english(Key::ProjectorNotOpened)]);
}

#[test]
fn a_projector_closed_by_the_system_is_forgotten_and_can_open_again() {
    let mut rig = rig();
    rig.open(ProjectorSource::Canvas(PC));
    let window = rig.cx.cx.update(|cx| {
        let main = rig.main;
        cx.windows().into_iter().find(|window| *window != main)
    });
    // Alt+F4, or Close in the taskbar.
    let mut projector = VisualTestContext::from_window(window.expect("the projector"), &rig.cx.cx);
    assert!(projector.simulate_close());
    projector.update(|window, _| window.remove_window());
    rig.frames(2);
    assert_eq!(rig.showing(), []);
    assert_eq!(rig.windows(), 1);
    assert_eq!(rig.said(), Vec::<String>::new(), "the user closed it");
    rig.open(ProjectorSource::Canvas(PC));
    assert_eq!(rig.showing(), [ProjectorSource::Canvas(PC)]);
    assert_eq!(rig.windows(), 2);
}

#[test]
fn a_projector_follows_its_canvas_in_the_settings() {
    let mut rig = rig();
    rig.open(ProjectorSource::Canvas(PC));
    // The canvas gets another size: the window opens again for it.
    let mut set = CanvasSet::standard();
    set.set_size(PC, Size::new(1280, 720)).expect("a size");
    let keep = |rig: &Rig, set: &CanvasSet| {
        rig.services
            .preferences
            .save_canvas_set(Some(set))
            .expect("kept");
    };
    keep(&rig, &set);
    rig.watch();
    rig.frames(2);
    assert_eq!(rig.showing(), [ProjectorSource::Canvas(PC)]);
    assert_eq!(rig.windows(), 2);
    let sizes: Vec<Size> = rig.feeds().iter().map(|window| window.canvas).collect();
    assert_eq!(sizes, [Size::new(1920, 1080), Size::new(1280, 720)]);
    assert_eq!(rig.said(), Vec::<String>::new());
    // Once: the next checks leave it alone.
    rig.watch();
    rig.watch();
    assert_eq!(rig.feeds().len(), 2);

    // The canvas is turned off: the projector closes and says why, and
    // the menu starts with the canvas that is left.
    set.apply_setup(CanvasSetup::MobileOnly).expect("a setup");
    keep(&rig, &set);
    rig.watch();
    assert_eq!(rig.showing(), []);
    assert_eq!(rig.said(), [english(Key::ProjectorClosedCanvas)]);
    rig.click("projector-button");
    assert!(rig.cx.debug_bounds("projector-menu-item-1").is_some());
    assert!(rig.cx.debug_bounds("projector-menu-item-2").is_none());
    rig.click("projector-menu-item-1");
    assert_eq!(rig.showing(), [ProjectorSource::Canvas(MOBILE)]);
}

#[test]
fn the_shortcuts_of_the_tab_work_in_a_projector() {
    let feeds = Arc::new(Feeds::default());
    let (mut services, scenes) = services(&feeds);
    let studio = Arc::new(StudioService::new(Arc::clone(&services.scenes.service)));
    services.studio.service = Some(Arc::clone(&studio));
    let mut rig = open_shell(services, feeds, scenes);
    rig.open(ProjectorSource::Canvas(PC));
    let mut projector = rig.projector();
    assert!(!studio.is_enabled());
    press(&mut projector, "secondary-shift-s");
    assert!(studio.is_enabled(), "studio mode from the projector");
    press(&mut projector, "secondary-shift-s");
    assert!(!studio.is_enabled());
    // Escape still closes the projector, whatever else has it.
    key_down(&mut projector, "escape", false);
    projector.run_until_parked();
    assert_eq!(rig.showing(), []);
    assert_eq!(rig.windows(), 1);
}

#[test]
fn a_projector_opened_again_takes_the_keyboard_only_if_it_had_it() {
    let mut rig = rig();
    rig.open(ProjectorSource::Canvas(PC));
    let takes_focus = |rig: &mut Rig| {
        rig.cx
            .update(|_, cx| cx.global::<ProjectorHost>().takes_focus)
    };
    assert!(takes_focus(&mut rig), "the user opened it");
    let resize = |rig: &mut Rig, width, height| {
        let mut set = CanvasSet::standard();
        set.set_size(PC, Size::new(width, height)).expect("a size");
        rig.services
            .preferences
            .save_canvas_set(Some(&set))
            .expect("kept");
        let opened = rig.feeds().len();
        rig.watch();
        rig.frames(2);
        assert_eq!(rig.feeds().len(), opened + 1, "opened again");
    };
    // The user is in the main window, in Settings for instance.
    rig.cx.update(|window, _| window.activate_window());
    rig.frames(1);
    resize(&mut rig, 1280, 720);
    assert!(!takes_focus(&mut rig));
    // The keyboard is on the projector.
    rig.projector().update(|window, _| window.activate_window());
    rig.frames(1);
    resize(&mut rig, 2560, 1440);
    assert!(takes_focus(&mut rig));
}

#[test]
fn the_projectors_close_with_the_main_window() {
    let mut rig = rig();
    rig.open(ProjectorSource::Canvas(PC));
    assert_eq!(rig.windows(), 2);
    let main = rig.main;
    rig.cx.cx.update(|cx| {
        main.update(cx, |_, window, _| window.remove_window())
            .expect("the main window");
    });
    rig.cx.cx.run_until_parked();
    assert_eq!(rig.cx.cx.update(|cx| cx.windows().len()), 0);
}

#[test]
fn without_feeds_no_menu_offers_a_projector() {
    let feeds = Arc::new(Feeds::default());
    let (services, scenes) = services(&feeds);
    let services = UiServices {
        projector_feeds: None,
        ..services
    };
    let mut rig = open_shell(services, feeds, scenes);
    assert!(rig.cx.debug_bounds("projector-button").is_none());
    rig.right_click_scene();
    assert!(rig.cx.debug_bounds("scene-rail-menu-item-5").is_some());
    assert!(rig.cx.debug_bounds("scene-rail-menu-item-6").is_none());
}
