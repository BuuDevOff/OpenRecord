//! Open Record without its window (`TASK.md` 18.5, ADR-0391): the icon's
//! menu, and what closing the main window does. In GPUI's test window
//! (nothing on screen) over a notification area in memory.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use gpui::{px, size, TestAppContext, VisualTestContext};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::clips::NoClips;
use openrecord_application::ports::notification_area::AreaCommand;
use openrecord_application::ports::preferences::{ClipPreferences, PreferencesStore};
use openrecord_application::ports::second_start::{SecondStart, SecondStartSender, SecondStarts};

use super::Shell;
use crate::media::MediaServices;
use crate::native::background::fakes::{services, FakeArea};
use crate::native::background::{begin, is_hidden};
use crate::services::UiServices;
use crate::theme::ThemeSettings;
use crate::views::production::media_fakes::FakeReplay;

struct Opened {
    cx: VisualTestContext,
    area: Arc<FakeArea>,
    preferences: Arc<InMemoryPreferencesStore>,
    replay: Arc<FakeReplay>,
    on_air: Arc<AtomicBool>,
    starts: SecondStartSender,
}

/// The main window, started `by_system` or by the user, with clips on and
/// kept without the window if `stays`.
fn open(stays: bool, by_system: bool) -> Opened {
    let area = FakeArea::new();
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    preferences.save_clipping(stays).unwrap();
    preferences
        .save_clip_preferences(&ClipPreferences {
            in_background: stays,
            ..ClipPreferences::default()
        })
        .unwrap();
    let replay = FakeReplay::answering(Ok(PathBuf::from("clip.mp4")));
    let on_air = Arc::new(AtomicBool::new(false));
    let (starts, second) = SecondStarts::channel();
    let mut ui = UiServices {
        preferences: Arc::clone(&preferences) as _,
        media: MediaServices {
            replay: Some(Arc::clone(&replay) as _),
            clips: Some(Arc::new(NoClips)),
            ..MediaServices::none()
        },
        ..UiServices::in_memory()
    };
    let mut background = services(&area, None);
    background.on_air = {
        let on_air = Arc::clone(&on_air);
        Arc::new(move || on_air.load(Ordering::SeqCst))
    };
    background.started_by_system = by_system;
    ui.startup.background = Some(background);
    ui.startup.second_starts = Some(Arc::new(second));
    let mut app = TestAppContext::single();
    app.set_global(ui);
    app.update(begin);
    let window = app.open_window(size(px(1440.0), px(900.0)), |window, cx| {
        Shell::new(ThemeSettings::default(), window, cx)
    });
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.deactivate_window();
    cx.run_until_parked();
    Opened {
        cx,
        area,
        preferences,
        replay,
        on_air,
        starts,
    }
}

impl Opened {
    fn choose(&mut self, command: AreaCommand) {
        self.area.user.post(command);
        self.cx.run_until_parked();
    }

    fn is_hidden(&mut self) -> bool {
        self.cx.update(|_, cx| is_hidden(cx))
    }

    fn is_active(&mut self) -> bool {
        self.cx.update(|window, _| window.is_window_active())
    }
}

#[test]
fn closing_the_window_ends_open_record_unless_clips_go_on_without_it() {
    let mut opened = open(false, false);
    assert!(opened.cx.simulate_close(), "off by default");

    let mut opened = open(true, false);
    assert!(!opened.cx.simulate_close(), "it hides");
    assert_eq!(opened.area.hidden(), [true]);
    assert!(opened.is_hidden());

    opened.choose(AreaCommand::Open);
    assert_eq!(opened.area.hidden(), [true, false]);
    assert!(!opened.is_hidden() && opened.is_active());

    opened.area.shown.store(false, Ordering::SeqCst);
    assert!(opened.cx.simulate_close(), "nothing would bring it back");
    opened.area.shown.store(true, Ordering::SeqCst);
    opened.preferences.save_clipping(false).unwrap();
    assert!(opened.cx.simulate_close(), "no clips to keep");
    assert_eq!(opened.area.hidden(), [true, false]);
}

#[test]
fn closing_asks_first_while_something_records_or_streams() {
    for stays in [false, true] {
        let mut opened = open(stays, false);
        opened.on_air.store(true, Ordering::SeqCst);
        assert!(!opened.cx.simulate_close(), "it asks");
        let (title, _) = opened.cx.pending_prompt().expect("a question");
        assert_eq!(title, "Close Open Record?");
        assert!(!opened.cx.simulate_close(), "still asking");
        opened.cx.simulate_prompt_answer("Keep running");
        opened.cx.run_until_parked();
        assert!(!opened.cx.has_pending_prompt(), "asked once");
        assert!(opened.area.hidden().is_empty(), "nothing hides on air");

        assert!(!opened.cx.simulate_close(), "it asks again");
        assert!(opened.cx.has_pending_prompt());
        opened.cx.simulate_prompt_answer("Keep running");
        opened.cx.run_until_parked();

        opened.on_air.store(false, Ordering::SeqCst);
        assert_eq!(opened.cx.simulate_close(), !stays, "as before off air");
        assert!(!opened.cx.has_pending_prompt());
    }
}

#[test]
fn quitting_from_the_icon_asks_in_front_while_something_records_or_streams() {
    let mut opened = open(true, false);
    assert!(!opened.cx.simulate_close(), "it hides");
    opened.on_air.store(true, Ordering::SeqCst);
    opened.choose(AreaCommand::Quit);
    assert!(opened.cx.has_pending_prompt());
    assert!(!opened.is_hidden() && opened.is_active());

    opened.cx.simulate_prompt_answer("End and close");
    opened.cx.run_until_parked();
    assert!(opened.cx.windows().is_empty(), "it closed");
}

#[test]
fn a_second_start_brings_the_hidden_window_back() {
    let mut opened = open(true, false);
    assert!(!opened.cx.simulate_close());
    opened.starts.post(SecondStart::new(false, || {}));
    opened.cx.run_until_parked();
    assert_eq!(opened.area.hidden(), [true, false]);
    assert!(opened.is_active());
}

#[test]
fn the_menu_saves_clips_and_keeps_them_ready() {
    let mut opened = open(false, false);
    let menu = opened.area.menu();
    assert_eq!(menu.save_clip, "Save a clip");
    assert_eq!(menu.clipping, Some(false));
    opened.choose(AreaCommand::SaveClip);
    assert_eq!(opened.replay.saves(), 1);
    opened.choose(AreaCommand::KeepClips(true));
    assert!(opened.preferences.clipping().unwrap());
    assert_eq!(opened.area.menu().clipping, Some(true));
    let menus = opened.area.menus.lock().unwrap();
    assert!(
        menus.windows(2).all(|pair| pair[0] != pair[1]),
        "said again only when it changes"
    );
}

#[test]
fn a_start_by_the_system_is_hidden_only_where_clips_go_on_without_the_window() {
    assert!(open(true, true).is_hidden());
    assert!(!open(false, true).is_hidden());
    assert!(!open(true, false).is_hidden(), "the user started it");
}

#[test]
fn a_hidden_start_without_an_icon_shows_the_window() {
    let mut opened = open(true, true);
    opened.area.shown.store(false, Ordering::SeqCst);
    opened.cx.executor().advance_clock(Duration::from_secs(61));
    opened.cx.run_until_parked();
    assert!(!opened.is_hidden() && opened.is_active());

    let mut opened = open(true, true);
    opened.cx.executor().advance_clock(Duration::from_secs(61));
    opened.cx.run_until_parked();
    assert!(opened.is_hidden(), "the icon is there");
}
