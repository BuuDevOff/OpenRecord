//! The Settings backup section (ADR-0159): what it says, checked as plain
//! values, and the section in GPUI's test window (ADR-0040) over a fake
//! archive, nothing on screen, used from the keyboard alone: Tab to each
//! button, Enter, Escape. The system file dialogs are answered by the test
//! platform.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use gpui::{
    px, size, Entity, FocusHandle, KeyDownEvent, KeyUpEvent, Keystroke, TestAppContext,
    VisualTestContext, WeakEntity, Window,
};
use openrecord_application::ports::settings_archive::{
    ExportReport, ImportPreview, ImportedFile, PendingSettings, Scheduled, SettingsArchive,
    SettingsArchiveError, SettingsFile, NOT_INCLUDED,
};

use super::*;
use crate::locale::{choose, Language, LanguageChoice};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::settings::SettingsCategory;

/// More Tab presses than the page has stops.
const MOST_STOPS: usize = 40;

fn preview() -> ImportPreview {
    ImportPreview {
        version: 1,
        files: vec![
            ImportedFile {
                file: SettingsFile::Preferences,
                replaces: true,
            },
            ImportedFile {
                file: SettingsFile::Scenes,
                replaces: true,
            },
            ImportedFile {
                file: SettingsFile::Destinations,
                replaces: false,
            },
        ],
        kept: vec![SettingsFile::Workspace, SettingsFile::AudioRouting],
        destinations: 2,
        keys_deleted: 1,
    }
}

#[test]
fn the_dry_run_is_said_in_plain_lines() {
    assert_eq!(
        preview_lines(&preview()),
        [
            "Replaces your preferences and scenes; the current files are kept as copies.",
            "Adds destinations.",
            "Leaves your production layout and audio routing as they are.",
            "2 destinations come without their stream keys: on the computer they were exported \
             from the keys of those that did not change since are found again; elsewhere, add \
             each key again.",
            "1 of your destinations is different or missing in this file: its saved stream key \
             and sign-in are deleted from this computer.",
        ]
    );
    assert_eq!(
        listed(&[
            SettingsFile::Preferences,
            SettingsFile::Workspace,
            SettingsFile::Destinations
        ]),
        "preferences, production layout and destinations"
    );
}

/// Who moves to another computer reads here what to bring along by hand.
#[test]
fn the_page_says_what_an_export_never_holds() {
    let said = |language| crate::locale::text(crate::locale::Key::BackupSecrets, language);
    let english = said(crate::locale::Language::English);
    let french = said(crate::locale::Language::French);
    for left_out in [
        "Stream keys",
        "sign-in tokens",
        "SRT passphrases",
        "Plugins",
        "sign-in registrations",
    ] {
        assert!(english.contains(left_out), "{left_out}: {english}");
    }
    for left_out in [
        "clés de stream",
        "jetons de connexion",
        "phrases secrètes SRT",
        "plugins",
        "inscriptions de connexion",
    ] {
        assert!(french.contains(left_out), "{left_out}: {french}");
    }
}

#[test]
fn every_outcome_is_a_sentence_that_names_what_happened() {
    let exported = Notice::Exported(ExportReport {
        files: vec![SettingsFile::Preferences, SettingsFile::Destinations],
        left_out: vec![SettingsFile::AudioRouting],
        destinations: 1,
    });
    assert_eq!(
        notice_text(&exported),
        "Settings exported: preferences and destinations. The destinations are in it without \
         their stream keys. Left out because this build cannot read them: audio routing."
    );
    assert_eq!(
        notice_text(&Notice::Failed(
            Action::Import,
            SettingsArchiveError::NewerArchive {
                found: 2,
                supported: 1
            }
        )),
        "Could not import the settings. This archive was made by a newer Open Record (format \
         2; this build reads format 1). Update Open Record to import it."
    );
    assert_eq!(
        secrets_note(),
        "Stream keys, sign-in tokens and SRT passphrases are never included: they stay in this \
         computer's credential store. Plugins and the sign-in registrations you added are not \
         included either. The addresses of browser sources, network streams and \
         network sounds are included as they were typed, with any private token in them: share \
         the file with care."
    );
    for line in [
        say(INTRO),
        say(IMPORT_QUESTION),
        say(RESET_QUESTION),
        &scheduled_line(&Scheduled::Reset(SettingsFile::ALL.to_vec())),
        &scheduled_line(&Scheduled::Import(vec![SettingsFile::Scenes])),
        &notice_text(&Notice::Cancelled),
        &notice_text(&Notice::NoDialog(Action::Export)),
    ] {
        assert!(line.starts_with(char::is_uppercase), "{line}");
        assert!(line.ends_with('.') || line.ends_with('?'), "{line}");
    }
}

#[test]
fn the_english_of_a_refusal_is_the_port_s_and_the_french_is_not() {
    let errors = [
        SettingsArchiveError::Unavailable,
        SettingsArchiveError::Unreadable,
        SettingsArchiveError::NotArchive,
        SettingsArchiveError::TooLarge,
        SettingsArchiveError::NewerArchive {
            found: 3,
            supported: 1,
        },
        SettingsArchiveError::Damaged,
        SettingsArchiveError::Empty,
        SettingsArchiveError::NewerFile(SettingsFile::Scenes),
        SettingsArchiveError::UnsupportedFile(SettingsFile::AudioRouting),
        SettingsArchiveError::DamagedFile(SettingsFile::SceneCollections),
        SettingsArchiveError::NothingToExport,
        SettingsArchiveError::SettingsUnreadable,
        SettingsArchiveError::InsideSettingsFolder,
        SettingsArchiveError::Unwritable,
    ];
    for error in &errors {
        assert_eq!(why(error), error.to_string());
    }
    for name in NOT_INCLUDED {
        let note = secrets_note().to_lowercase();
        assert!(note.contains(&name.to_lowercase()), "{name}");
    }
    let app = TestAppContext::single();
    app.update(|cx| choose(LanguageChoice::Fixed(Language::French), cx));
    for error in &errors {
        assert_ne!(why(error), error.to_string());
    }
    let failed = Notice::Failed(
        Action::Import,
        SettingsArchiveError::DamagedFile(SettingsFile::SceneCollections),
    );
    assert_eq!(
        notice_text(&failed),
        "Impossible d’importer les paramètres. Une partie de cette archive est \
         endommagée\u{a0}: collections de scènes."
    );
    assert_eq!(
        preview_lines(&preview())[0],
        "Remplacés\u{a0}: préférences et scènes\u{a0}; les fichiers actuels sont gardés en \
         copie."
    );
    app.update(|cx| choose(LanguageChoice::Fixed(Language::English), cx));
}

/// A settings archive that remembers what it was asked.
#[derive(Debug, Default)]
struct FakeArchive {
    state: Mutex<FakeState>,
}

#[derive(Debug, Default)]
struct FakeState {
    exported_to: Vec<PathBuf>,
    checked: Vec<PathBuf>,
    scheduled: Option<Scheduled>,
    requests: Vec<PendingSettings>,
    refuse_import: Option<SettingsArchiveError>,
}

impl FakeArchive {
    fn state(&self) -> std::sync::MutexGuard<'_, FakeState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl SettingsArchive for FakeArchive {
    fn export(&self, to: &Path) -> Result<ExportReport, SettingsArchiveError> {
        self.state().exported_to.push(to.to_path_buf());
        Ok(ExportReport {
            files: vec![SettingsFile::Preferences],
            left_out: Vec::new(),
            destinations: 0,
        })
    }

    fn check_import(&self, from: &Path) -> Result<ImportPreview, SettingsArchiveError> {
        let mut state = self.state();
        state.checked.push(from.to_path_buf());
        match state.refuse_import.clone() {
            Some(error) => Err(error),
            None => Ok(preview()),
        }
    }

    fn schedule(&self, request: &PendingSettings) -> Result<(), SettingsArchiveError> {
        let mut state = self.state();
        state.requests.push(request.clone());
        state.scheduled = Some(match request {
            PendingSettings::Import { .. } => Scheduled::Import(vec![SettingsFile::Preferences]),
            PendingSettings::Reset(files) => Scheduled::Reset(files.clone()),
        });
        Ok(())
    }

    fn scheduled(&self) -> Result<Option<Scheduled>, SettingsArchiveError> {
        Ok(self.state().scheduled.clone())
    }

    fn cancel(&self) -> Result<(), SettingsArchiveError> {
        self.state().scheduled = None;
        Ok(())
    }
}

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

/// The Settings tab on its Advanced page, over `archive`.
fn open(archive: Arc<FakeArchive>) -> (VisualTestContext, Entity<SettingsView>) {
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        settings_archive: archive,
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1280.0), px(900.0)), |_, cx| {
        SettingsView::new(WeakEntity::new_invalid(), cx)
    });
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    view.update(&mut cx, |view, cx| {
        view.select(SettingsCategory::Advanced, cx);
    });
    frame(&mut cx);
    let rail = view.read_with(&cx, |view, _| view.rail_focus.clone());
    cx.update(|window, cx| window.focus(&rail, cx));
    frame(&mut cx);
    (cx, view)
}

fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = Keystroke::parse(key).expect("a key name");
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(KeyUpEvent { keystroke });
    frame(cx);
}

fn focused(cx: &mut VisualTestContext) -> Option<FocusHandle> {
    cx.update(|window, cx| window.focused(cx))
}

/// Press Tab until the control `name` has the focus.
fn tab_to(cx: &mut VisualTestContext, view: &Entity<SettingsView>, name: &str) {
    for _ in 0..=MOST_STOPS {
        let target = view.read_with(cx, |view, _| view.focus.existing(name, 0));
        if target.is_some() && focused(cx) == target {
            return;
        }
        press(cx, "tab");
    }
    panic!("Tab never reached {name} in {MOST_STOPS} presses");
}

fn has_focus(cx: &mut VisualTestContext, view: &Entity<SettingsView>, name: &str) -> bool {
    let target = view.read_with(cx, |view, _| view.focus.existing(name, 0));
    target.is_some() && focused(cx) == target
}

fn question(view: &Entity<SettingsView>, cx: &VisualTestContext) -> Option<Question> {
    view.read_with(cx, |view, _| view.backup.question.clone())
}

fn notice(view: &Entity<SettingsView>, cx: &VisualTestContext) -> Option<Notice> {
    view.read_with(cx, |view, _| view.backup.notice.clone())
}

#[gpui::test]
fn an_import_is_checked_asked_about_scheduled_and_can_be_cancelled() {
    let archive = Arc::new(FakeArchive::default());
    let (mut cx, view) = open(Arc::clone(&archive));
    let picked = PathBuf::from("backup").join("open-record-settings.json");

    tab_to(&mut cx, &view, IMPORT_FOCUS);
    press(&mut cx, "enter");
    assert!(cx.did_prompt_for_paths());
    let answer = picked.clone();
    cx.simulate_path_prompt_response(move |_| Some(vec![answer]));
    frame(&mut cx);

    assert_eq!(archive.state().checked, std::slice::from_ref(&picked));
    assert_eq!(
        question(&view, &cx),
        Some(Question::Import {
            from: picked.clone(),
            preview: preview()
        })
    );
    assert!(archive.state().requests.is_empty(), "nothing before a yes");
    assert!(has_focus(&mut cx, &view, KEEP_FOCUS), "Cancel is first");

    tab_to(&mut cx, &view, CONFIRM_FOCUS);
    press(&mut cx, "enter");
    assert_eq!(
        archive.state().requests,
        [PendingSettings::Import { from: picked }]
    );
    assert_eq!(question(&view, &cx), None);
    assert_eq!(
        view.read_with(&cx, |view, _| view.backup.waiting.clone()),
        Waiting::Change(Scheduled::Import(vec![SettingsFile::Preferences]))
    );
    assert!(has_focus(&mut cx, &view, CANCEL_PENDING_FOCUS));

    press(&mut cx, "enter");
    assert_eq!(archive.state().scheduled, None);
    assert_eq!(notice(&view, &cx), Some(Notice::Cancelled));
    assert_eq!(
        view.read_with(&cx, |view, _| view.backup.waiting.clone()),
        Waiting::Nothing
    );
}

#[gpui::test]
fn a_refused_archive_is_said_and_nothing_is_asked() {
    let archive = Arc::new(FakeArchive::default());
    archive.state().refuse_import = Some(SettingsArchiveError::DamagedFile(SettingsFile::Scenes));
    let (mut cx, view) = open(Arc::clone(&archive));

    tab_to(&mut cx, &view, IMPORT_FOCUS);
    press(&mut cx, "enter");
    cx.simulate_path_prompt_response(|_| Some(vec![PathBuf::from("broken.json")]));
    frame(&mut cx);

    assert_eq!(question(&view, &cx), None);
    assert_eq!(
        notice(&view, &cx),
        Some(Notice::Failed(
            Action::Import,
            SettingsArchiveError::DamagedFile(SettingsFile::Scenes)
        ))
    );
    assert_eq!(archive.state().requests, Vec::<PendingSettings>::new());
}

#[gpui::test]
fn a_reset_is_asked_first_and_escape_keeps_the_settings() {
    let archive = Arc::new(FakeArchive::default());
    let (mut cx, view) = open(Arc::clone(&archive));

    tab_to(&mut cx, &view, RESET_FOCUS);
    press(&mut cx, "enter");
    assert_eq!(question(&view, &cx), Some(Question::Reset));
    press(&mut cx, "escape");
    assert_eq!(question(&view, &cx), None);
    assert_eq!(archive.state().requests, Vec::<PendingSettings>::new());
    assert!(has_focus(&mut cx, &view, RESET_FOCUS), "focus goes back");

    press(&mut cx, "enter");
    tab_to(&mut cx, &view, CONFIRM_FOCUS);
    press(&mut cx, "enter");
    assert_eq!(
        archive.state().requests,
        [PendingSettings::Reset(SettingsFile::ALL.to_vec())]
    );
}

#[gpui::test]
fn an_export_writes_where_the_dialog_says() {
    let archive = Arc::new(FakeArchive::default());
    let (mut cx, view) = open(Arc::clone(&archive));
    let to = PathBuf::from("exports").join("settings.json");

    tab_to(&mut cx, &view, EXPORT_FOCUS);
    press(&mut cx, "enter");
    let answer = to.clone();
    cx.simulate_new_path_selection(move |_| Some(answer));
    frame(&mut cx);

    assert_eq!(archive.state().exported_to, [to]);
    assert!(matches!(notice(&view, &cx), Some(Notice::Exported(_))));
    assert_eq!(view.read_with(&cx, |view, _| view.backup.busy), None);
}
