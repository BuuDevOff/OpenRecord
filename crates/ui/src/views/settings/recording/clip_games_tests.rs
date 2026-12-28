//! The parts of the Saved clips section about games, space and Open Record
//! without its window (`TASK.md` 18.3, 18.4d and 18.5), from the keyboard over in-memory ports.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use gpui::{Entity, Focusable, VisualTestContext};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::clip_book::{ClipBook, KnownProgram};
use openrecord_application::ports::clips::{ClipState, ClipStatus, ClipStorage, NoClips};
use openrecord_application::ports::preferences::{ClipCanvases, ClipPreferences, PreferencesStore};
use openrecord_application::ports::system_start::{SystemStart, SystemStartError};
use openrecord_application::stand_ins::InMemoryClipBook;

use super::clip_background::{IN_BACKGROUND, WITH_SYSTEM};
use super::clip_canvases::CANVASES;
use super::clip_disk::{DISK_REFUSED, ON_DISK};
use super::clip_games::{corrected, FORGET, GAME_FOLDERS, IS_GAME, WITH_GAMES};
use super::clip_space::{parse_limit, FIRST_LIMIT, LIMIT, LIMIT_SAVE};
use super::output_tests::{control, open_with, press, tab_to};
use crate::components::TextInput;
use crate::media::MediaServices;
use crate::native::background::fakes::{self, FakeArea, FakeStarts};
use crate::services::UiServices;
use crate::views::production::media_fakes::{FakeFiles, FakeLister, FakeReplay};
use crate::views::settings::SettingsView;

fn program(name: &str) -> KnownProgram {
    KnownProgram {
        program: format!("{name}.exe"),
        name: name.to_owned(),
        game: true,
        corrected: false,
    }
}

struct Page {
    cx: VisualTestContext,
    view: Entity<SettingsView>,
    preferences: Arc<InMemoryPreferencesStore>,
    book: Arc<InMemoryClipBook>,
}

fn open(knows_games: bool, programs: &[&str]) -> Page {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let book = Arc::new(InMemoryClipBook::default());
    for name in programs {
        book.remember(program(name)).unwrap();
    }
    let (cx, view) = open_with(UiServices {
        preferences: Arc::clone(&preferences) as _,
        media: MediaServices {
            replay: Some(FakeReplay::answering(Ok(PathBuf::from("clip.mkv")))),
            files: Some(FakeFiles::over(&FakeLister::with(Vec::new()))),
            book: Some(Arc::clone(&book) as _),
            knows_games,
            ..MediaServices::none()
        },
        ..UiServices::in_memory()
    });
    Page {
        cx,
        view,
        preferences,
        book,
    }
}

impl Page {
    fn flip(&mut self, kind: &str) {
        let target = control(&self.view, &self.cx, kind);
        tab_to(&mut self.cx, &target, kind);
        press(&mut self.cx, "space");
    }

    fn saved(&self) -> ClipPreferences {
        self.preferences.clip_preferences().unwrap()
    }

    fn drawn(&self, kind: &str) -> bool {
        self.view
            .read_with(&self.cx, |view, _| view.focus.existing(kind, 0).is_some())
    }

    /// Whether the text named `selector`, which takes no focus, is shown.
    fn told(&mut self, selector: &'static str) -> bool {
        self.cx.run_until_parked();
        self.cx.debug_bounds(selector).is_some()
    }

    /// Replace what `input` holds with `text`.
    fn retype(&mut self, input: &Entity<TextInput>, text: &str) {
        let handle = self.cx.update(|_, cx| input.read(cx).focus_handle(cx));
        tab_to(&mut self.cx, &handle, "the field");
        press(&mut self.cx, "end");
        for _ in 0..12 {
            press(&mut self.cx, "backspace");
        }
        if !text.is_empty() {
            self.cx.simulate_input(text);
        }
    }
}

#[test]
fn an_empty_name_leaves_the_one_a_program_had() {
    let known = program("Ori");
    assert_eq!(corrected(&known, "  ", false).name, "Ori");
    let named = corrected(&known, " Ori and the Blind Forest ", true);
    assert_eq!(named.name, "Ori and the Blind Forest");
    assert!(named.corrected && named.game);
    assert_eq!(corrected(&known, &"x".repeat(100), true).name.len(), 60);
}

#[test]
fn a_limit_is_a_whole_number_of_gb() {
    assert_eq!(parse_limit(" 50 "), Some(50));
    assert_eq!(parse_limit("100000"), Some(100_000));
    for typed in ["", "0", "1.5", "-1", "100001", "99999999999"] {
        assert_eq!(parse_limit(typed), None, "{typed}");
    }
}

#[test]
fn games_start_clips_and_sort_them_only_when_asked() {
    let mut page = open(true, &[]);
    assert_eq!(page.saved(), ClipPreferences::default());
    page.flip(WITH_GAMES);
    page.flip(GAME_FOLDERS);
    let saved = page.saved();
    assert!(saved.with_games && saved.game_folders);
    assert!(
        page.preferences
            .background_hotkeys()
            .unwrap()
            .contains("production::SaveClip"),
        "the key works with the game in front"
    );
}

#[test]
fn the_user_names_sorts_and_forgets_the_programs_seen() {
    let mut page = open(true, &["Ori", "Tool"]);
    // The last seen comes first.
    page.flip(IS_GAME);
    let programs = page.book.programs();
    assert!(!programs[1].game && programs[1].corrected);
    assert!(programs[0].game && !programs[0].corrected);

    let field = |page: &Page, at: usize| {
        page.view.read_with(&page.cx, |view, _| {
            view.recording.games.name(at).expect("a name").clone()
        })
    };
    let ori = field(&page, 1);
    page.retype(&ori, "Ori 2");
    press(&mut page.cx, "enter");
    assert_eq!(page.book.programs()[0].name, "Ori 2");
    assert_eq!(field(&page, 1), ori, "the field keeps the focus");
    // An empty name is given back.
    page.retype(&ori, "");
    press(&mut page.cx, "enter");
    assert_eq!(page.book.programs()[0].name, "Ori 2");
    page.cx
        .update(|_, cx| assert_eq!(ori.read(cx).text(), "Ori 2"));

    page.flip(FORGET);
    let left = page.book.programs();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].program, "Ori.exe");
}

#[test]
fn a_system_that_knows_no_game_offers_nothing_about_them() {
    let page = open(false, &["Ori"]);
    assert!(!page.drawn(WITH_GAMES) && !page.drawn(IS_GAME));
    assert!(page.drawn(LIMIT));
}

#[test]
fn the_limit_is_off_until_asked_and_takes_what_is_typed() {
    let mut page = open(false, &[]);
    assert_eq!(page.saved().max_gib, None);
    page.flip(LIMIT);
    assert_eq!(page.saved().max_gib, Some(FIRST_LIMIT));
    let input = page.view.read_with(&page.cx, |view, _| {
        view.recording.limit.input().expect("the field").clone()
    });
    page.retype(&input, "0");
    press(&mut page.cx, "enter");
    assert_eq!(page.saved().max_gib, Some(FIRST_LIMIT), "refused");
    page.retype(&input, "120");
    page.flip(LIMIT_SAVE);
    assert_eq!(page.saved().max_gib, Some(120));
    page.flip(LIMIT);
    assert_eq!(page.saved().max_gib, None);
}

/// The page where Open Record may go on without its window, the start with
/// the system standing at `state`.
fn open_in_background(state: Result<SystemStart, SystemStartError>) -> (Page, Arc<FakeStarts>) {
    let starts = Arc::new(FakeStarts(Mutex::new(state)));
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let mut services = UiServices {
        preferences: Arc::clone(&preferences) as _,
        media: MediaServices {
            replay: Some(FakeReplay::answering(Ok(PathBuf::from("clip.mkv")))),
            clips: Some(Arc::new(NoClips)),
            ..MediaServices::none()
        },
        ..UiServices::in_memory()
    };
    services.startup.background =
        Some(fakes::services(&FakeArea::new(), Some(Arc::clone(&starts))));
    let (cx, view) = open_with(services);
    let page = Page {
        cx,
        view,
        preferences,
        book: Arc::new(InMemoryClipBook::default()),
    };
    (page, starts)
}

#[test]
fn the_window_and_the_start_with_the_system_change_only_when_asked() {
    let page = open(false, &[]);
    assert!(!page.drawn(IN_BACKGROUND) && !page.drawn(WITH_SYSTEM));

    let (mut page, starts) = open_in_background(Ok(SystemStart::Off));
    assert!(!page.saved().in_background);
    page.flip(IN_BACKGROUND);
    assert!(page.saved().in_background);
    assert_eq!(*starts.0.lock().unwrap(), Ok(SystemStart::Off));
    page.flip(WITH_SYSTEM);
    assert_eq!(*starts.0.lock().unwrap(), Ok(SystemStart::On));
    page.flip(WITH_SYSTEM);
    assert_eq!(*starts.0.lock().unwrap(), Ok(SystemStart::Off));
}

#[test]
fn a_start_the_user_refused_in_the_system_stays_off_and_a_failure_is_said() {
    let (mut page, starts) = open_in_background(Ok(SystemStart::Refused));
    page.flip(WITH_SYSTEM);
    assert_eq!(*starts.0.lock().unwrap(), Ok(SystemStart::Refused));
    let failed = |page: &Page| {
        page.view
            .read_with(&page.cx, |view, _| view.recording.start.failed())
    };
    assert!(!failed(&page));

    let (page, _starts) = open_in_background(Err(SystemStartError::Unavailable));
    assert!(failed(&page));
}

#[test]
fn the_canvases_of_a_clip_are_chosen_from_the_keyboard() {
    assert!(!open(false, &[]).drawn(CANVASES), "one canvas, no choice");

    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (cx, view) = open_with(UiServices {
        preferences: Arc::clone(&preferences) as _,
        media: MediaServices {
            replay: Some(FakeReplay::answering(Ok(PathBuf::from("clip.mkv")))),
            clips_mobile: true,
            ..MediaServices::none()
        },
        ..UiServices::in_memory()
    });
    let mut page = Page {
        cx,
        view,
        preferences,
        book: Arc::new(InMemoryClipBook::default()),
    };
    let target = control(&page.view, &page.cx, CANVASES);
    tab_to(&mut page.cx, &target, CANVASES);
    press(&mut page.cx, "right");
    assert_eq!(page.saved().canvases, ClipCanvases::Mobile);
    press(&mut page.cx, "right");
    assert_eq!(page.saved().canvases, ClipCanvases::Both);
}

/// Clips that run and wait where they are told to.
struct Waiting(ClipStorage);

impl ClipStatus for Waiting {
    fn state(&self) -> ClipState {
        ClipState::On
    }

    fn storage(&self) -> ClipStorage {
        self.0.clone()
    }
}

#[test]
fn long_clips_are_put_on_the_disk_from_the_keyboard_and_a_refusal_is_told() {
    assert!(!open(false, &[]).drawn(ON_DISK), "no clips are kept here");

    let refused = ClipStorage::Refused("The disk is full: clips stay in memory.".to_owned());
    for (storage, told) in [
        (ClipStorage::Disk { bytes: 1 << 31 }, false),
        (refused, true),
    ] {
        let preferences = Arc::new(InMemoryPreferencesStore::default());
        let (cx, view) = open_with(UiServices {
            preferences: Arc::clone(&preferences) as _,
            media: MediaServices {
                replay: Some(FakeReplay::answering(Ok(PathBuf::from("clip.mkv")))),
                clips: Some(Arc::new(Waiting(storage))),
                ..MediaServices::none()
            },
            ..UiServices::in_memory()
        });
        let mut page = Page {
            cx,
            view,
            preferences,
            book: Arc::new(InMemoryClipBook::default()),
        };
        assert!(!page.told(DISK_REFUSED), "in memory by choice");
        page.flip(ON_DISK);
        assert!(page.saved().on_disk);
        assert_eq!(page.told(DISK_REFUSED), told);
        page.flip(ON_DISK);
        assert!(!page.saved().on_disk);
        assert!(!page.told(DISK_REFUSED));
    }
}
