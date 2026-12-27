//! The four sections in GPUI's headless window (ADR-0040), over the
//! application's own services with files and folders in memory: a choice
//! made on the page is the one the next repair, recording or sweep reads.
//! Nothing touches the disk.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use gpui::{px, size, Entity, Keystroke, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::ports::own_files::{FileTally, OwnFileKind, OwnFileStore, OwnFiles};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::recordings_folder::{FolderCheck, FolderProblem};
use openrecord_application::ports::volume_space::VolumeSpace;
use openrecord_application::services::copies_folder::CopiesFolderService;
use openrecord_application::services::own_files::OwnFilesService;
use openrecord_application::stand_ins::InMemoryVolumeSpace;

use super::own_files::{keep_question, Did, Question};
use super::reserve::SIZES;
use super::*;
use crate::locale::{LanguageChoice, Locale};
use crate::media::FolderOpener;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::upkeep::UpkeepServices;
use crate::views::settings::SettingsCategory;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Files of one kind by age in days, each of 2 KiB.
struct Files(OwnFileKind, Mutex<Vec<u32>>);

impl OwnFileStore for Files {
    fn kind(&self) -> OwnFileKind {
        self.0
    }

    fn older_than(&self, age: Duration, _: SystemTime) -> io::Result<FileTally> {
        let mut tally = FileTally::default();
        for days in self.1.lock().unwrap().iter() {
            if DAY * *days >= age {
                tally.add(2048);
            }
        }
        Ok(tally)
    }

    fn remove_older_than(&self, age: Duration, now: SystemTime) -> io::Result<FileTally> {
        let tally = self.older_than(age, now)?;
        self.1.lock().unwrap().retain(|days| DAY * *days < age);
        Ok(tally)
    }
}

/// Refuses folders named `locked`.
struct Check;

impl FolderCheck for Check {
    fn prepare(&self, folder: &Path) -> Result<(), FolderProblem> {
        if folder.ends_with("locked") {
            Err(FolderProblem::ReadOnly)
        } else {
            Ok(())
        }
    }
}

/// Remembers the folders opened.
#[derive(Default)]
struct Opened(Mutex<Vec<PathBuf>>);

impl FolderOpener for Opened {
    fn open_folder(&self, folder: &Path, _: &gpui::App) {
        self.0.lock().unwrap().push(folder.to_path_buf());
    }

    fn show_file(&self, _: &Path, _: &gpui::App) {}

    fn is_there(&self, _: &Path) -> bool {
        false
    }
}

/// The services of a page, and what the tests look at.
struct Fixture {
    services: UiServices,
    crash: Arc<Files>,
    installers: Arc<Files>,
    opened: Arc<Opened>,
}

impl Fixture {
    fn new() -> Self {
        let mut services = UiServices::in_memory();
        let crash = Arc::new(Files(OwnFileKind::CrashLogs, Mutex::new(vec![1, 40, 90])));
        let installers = Arc::new(Files(OwnFileKind::UpdateInstallers, Mutex::new(vec![50])));
        let opened = Arc::new(Opened::default());
        services.media.opener = Arc::clone(&opened) as _;
        services.upkeep = UpkeepServices {
            copies: Arc::new(CopiesFolderService::new(
                Arc::clone(&services.preferences),
                Arc::new(Check),
                Arc::new(InMemoryVolumeSpace::new(Ok(VolumeSpace {
                    available: 300 << 30,
                    total: 1000 << 30,
                }))),
            )),
            own_files: Arc::new(OwnFilesService::new(
                Arc::clone(&services.preferences),
                vec![Arc::clone(&crash) as _, Arc::clone(&installers) as _],
                Some(PathBuf::from("crash-logs")),
            )),
        };
        Self {
            services,
            crash,
            installers,
            opened,
        }
    }

    fn preferences(&self) -> &dyn PreferencesStore {
        self.services.preferences.as_ref()
    }

    /// The Settings tab on `category`.
    fn open(&self, category: SettingsCategory) -> (Entity<SettingsView>, VisualTestContext) {
        let mut app = TestAppContext::single();
        app.set_global(self.services.clone());
        app.set_global(Appearance {
            settings: ThemeSettings::default(),
        });
        app.set_global(Locale::default().with_choice(LanguageChoice::Fixed(Language::English)));
        let window = app.open_window(size(px(1100.0), px(900.0)), |_, cx| {
            let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
            view.select(category, cx);
            view
        });
        let view = window.root(&mut app).expect("the root is the view");
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        cx.update(|_, cx| cx.set_reduce_motion(true));
        frame(&mut cx);
        frame(&mut cx);
        (view, cx)
    }
}

/// Upkeep services with something to show in each section, for the tests
/// of the whole tab.
pub(in super::super) fn services() -> UpkeepServices {
    Fixture::new().services.upkeep
}

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

/// Press the button `id` from the keyboard.
fn press(view: &Entity<SettingsView>, cx: &mut VisualTestContext, id: &'static str) {
    let focus = view.update(cx, |view, cx| view.focus.get(id, 0, cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.run_until_parked();
    // A key down and up on a focused element is a click.
    let keystroke = Keystroke::parse("space").expect("a key name");
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    frame(cx);
    frame(cx);
}

/// Put `typed` in the field `field` picks.
fn type_in(
    view: &Entity<SettingsView>,
    cx: &mut VisualTestContext,
    field: fn(&SettingsView) -> Option<&NumberField>,
    typed: &str,
) {
    let input = view.read_with(cx, |view, _| field(view).unwrap().input.clone());
    input.update(cx, |input, cx| input.set_text(typed, cx));
    frame(cx);
}

fn reserve_field(view: &SettingsView) -> Option<&NumberField> {
    view.upkeep.reserve.field.as_ref()
}

fn days_field(view: &SettingsView) -> Option<&NumberField> {
    view.upkeep.own_files.days.as_ref()
}

#[test]
fn numbers_out_of_bounds_are_refused_in_words() {
    assert_eq!(parse_number(" 256 ", &SIZES), Ok(256));
    assert_eq!(parse_number("64", &SIZES), Ok(64));
    assert_eq!(parse_number("4096", &SIZES), Ok(4096));
    for typed in ["", "-1", "1.5", "a lot"] {
        assert_eq!(parse_number(typed, &SIZES), Err(Key::NumberWhole));
    }
    for typed in ["63", "4097", "99999999999999"] {
        assert_eq!(parse_number(typed, &SIZES), Err(Key::NumberBounds));
    }
    assert_eq!(
        within(Key::NumberBounds, &SIZES, Language::English),
        "Choose a number from 64 to 4096."
    );
    assert_eq!(
        within(Key::NumberBounds, &SIZES, Language::French),
        "Choisissez un nombre de 64 à 4096."
    );
}

#[test]
fn the_reserve_typed_is_the_one_kept_and_one_out_of_bounds_is_not() {
    let fixture = Fixture::new();
    let (view, mut cx) = fixture.open(SettingsCategory::Recovery);
    type_in(&view, &mut cx, reserve_field, "8000");
    press(&view, &mut cx, "reserve-save");
    assert_eq!(fixture.preferences().emergency_reserve_mib().unwrap(), None);

    type_in(&view, &mut cx, reserve_field, "1024");
    press(&view, &mut cx, "reserve-save");
    assert_eq!(
        fixture.preferences().emergency_reserve_mib().unwrap(),
        Some(1024)
    );
    view.read_with(&cx, |view, _| {
        assert_eq!(view.upkeep.reserve.saved, Some(Ok(())));
    });

    press(&view, &mut cx, "reserve-default");
    assert_eq!(fixture.preferences().emergency_reserve_mib().unwrap(), None);
    let shown = view.read_with(&cx, |view, cx| reserve_field(view).unwrap().number(cx));
    assert_eq!(shown, Ok(256));
}

#[test]
fn a_folder_chosen_for_copies_is_kept_and_given_up_and_a_refused_one_is_said() {
    let fixture = Fixture::new();
    let (view, mut cx) = fixture.open(SettingsCategory::Recovery);
    let folder = std::env::temp_dir().join("Repaired");
    let locked = folder.join("locked");
    let kept = || fixture.preferences().repaired_copies_folder().unwrap();
    view.read_with(&cx, |view, _| {
        assert!(view.upkeep.copies.can_choose() && !view.upkeep.copies.can_reset());
    });

    let choice = folder.clone();
    view.update(&mut cx, |view, cx| {
        view.ask_copies(true, cx, move |folders| folders.choose(&choice));
    });
    frame(&mut cx);
    assert_eq!(kept(), Some(folder.clone()));

    view.update(&mut cx, |view, cx| {
        view.ask_copies(true, cx, move |folders| folders.choose(&locked));
    });
    frame(&mut cx);
    assert_eq!(kept(), Some(folder), "a refused folder changes nothing");
    view.read_with(&cx, |view, _| {
        let problem = view.upkeep.copies.problem.as_ref().unwrap();
        assert_eq!(
            super::copies::error_text(true, problem, Language::English),
            "Could not use that folder. The folder is read-only."
        );
    });

    press(&view, &mut cx, "copies-reset");
    assert_eq!(kept(), None);
    view.read_with(&cx, |view, _| {
        assert!(view.upkeep.copies.problem.is_none() && !view.upkeep.copies.can_reset());
    });
}

#[test]
fn a_folder_that_cannot_be_reached_says_where_copies_go_meanwhile() {
    assert_eq!(
        super::copies::space_text(None, Language::English),
        "This folder cannot be reached now: copies go next to their recording until it can."
    );
}

#[test]
fn files_are_removed_by_age_only_after_the_question_says_which() {
    let fixture = Fixture::new();
    let (view, mut cx) = fixture.open(SettingsCategory::Privacy);
    let left = || fixture.crash.1.lock().unwrap().clone();

    // The question reads what would go, and removes nothing.
    press(&view, &mut cx, "keep-ask");
    let asked = view.read_with(&cx, |view, _| view.upkeep.own_files.question.clone());
    let Some(Question::Keep { days: 30, files }) = asked else {
        panic!("{asked:?}");
    };
    let said = keep_question(30, &files, Language::English);
    assert_eq!(
        said,
        [
            "Remove files older than this many days, now and each time Open Record closes: 30?",
            "Crash logs removed now: 2 (4 KiB).",
            "Update installers removed now: 1 (2 KiB).",
            "No recording is ever removed.",
        ]
    );
    assert_eq!(left(), [1, 40, 90]);
    assert_eq!(fixture.preferences().keep_days().unwrap(), None);

    // Cancel leaves it off.
    press(&view, &mut cx, "own-files-cancel");
    assert_eq!(fixture.preferences().keep_days().unwrap(), None);
    assert_eq!(left(), [1, 40, 90]);

    // The days typed are the ones asked about, kept and used.
    type_in(&view, &mut cx, days_field, "60");
    press(&view, &mut cx, "keep-ask");
    press(&view, &mut cx, "keep-confirm");
    assert_eq!(fixture.preferences().keep_days().unwrap(), Some(60));
    assert_eq!(left(), [1, 40]);
    assert_eq!(*fixture.installers.1.lock().unwrap(), [50]);
    view.read_with(&cx, |view, _| {
        assert_eq!(view.upkeep.own_files.question, None);
        assert_eq!(view.upkeep.own_files.ended, Some(Ok(Did::Kept(1))));
    });

    press(&view, &mut cx, "keep-stop");
    assert_eq!(fixture.preferences().keep_days().unwrap(), None);
    assert_eq!(left(), [1, 40]);
}

#[test]
fn days_out_of_bounds_are_never_asked_about() {
    let fixture = Fixture::new();
    let (view, mut cx) = fixture.open(SettingsCategory::Privacy);
    type_in(&view, &mut cx, days_field, "0");
    press(&view, &mut cx, "keep-ask");
    view.read_with(&cx, |view, _| {
        assert_eq!(view.upkeep.own_files.question, None);
    });
}

#[test]
fn the_crash_logs_folder_opens_and_the_logs_go_only_once_confirmed() {
    let fixture = Fixture::new();
    let (view, mut cx) = fixture.open(SettingsCategory::Privacy);
    press(&view, &mut cx, "crash-open");
    assert_eq!(
        *fixture.opened.0.lock().unwrap(),
        [PathBuf::from("crash-logs")]
    );

    press(&view, &mut cx, "crash-delete");
    assert_eq!(fixture.crash.1.lock().unwrap().len(), 3, "asked first");
    // Leaving the page closes the question.
    view.update(&mut cx, |view, cx| {
        view.select(SettingsCategory::General, cx);
        view.select(SettingsCategory::Privacy, cx);
    });
    frame(&mut cx);
    frame(&mut cx);
    view.read_with(&cx, |view, _| {
        assert_eq!(view.upkeep.own_files.question, None);
    });

    press(&view, &mut cx, "crash-delete");
    press(&view, &mut cx, "crash-delete-confirm");
    assert!(fixture.crash.1.lock().unwrap().is_empty());
    assert_eq!(*fixture.installers.1.lock().unwrap(), [50]);
    view.read_with(&cx, |view, _| {
        assert_eq!(
            view.upkeep.own_files.ended,
            Some(Ok(Did::DeletedCrashLogs(3)))
        );
    });
}

#[test]
fn the_question_names_every_kind_even_with_nothing_to_remove() {
    let files = [OwnFileKind::CrashLogs, OwnFileKind::UpdateInstallers].map(|kind| OwnFiles {
        kind,
        tally: FileTally::default(),
    });
    let said = keep_question(7, &files, Language::French).join(" ");
    for words in [
        "plus de 7 jours",
        "plantage",
        "mise à jour",
        "Aucun enregistrement",
    ] {
        assert!(said.contains(words), "{said}");
    }
}
