//! The Recovery page (ADR-0249): its sentences in English and French,
//! and the page in GPUI's headless window (ADR-0040) over a fake recovery
//! port and in-memory preferences. Scan now runs the port's scan once and
//! says what it found; the switch saves the look at startup. Nothing
//! touches the disk.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use gpui::{px, size, Entity, Keystroke, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::preferences::{PreferencesStore, RecoveryPreferences};
use openrecord_application::ports::recovery::SessionStatus;
use openrecord_application::ports::startup_recovery::{
    RecordingKey, RecoveryActionError, RecoveryItem, RecoveryList, RecoveryStatus, RecoveryStep,
    StartupRecovery,
};

use super::recovery_settings::{
    can_scan, found_line, safety_facts, scan_line, RecoveryPage, ScanNow,
};
use super::{SettingsCategory, SettingsView};
use crate::locale::{Language, LanguageChoice, Locale};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};

const EN: Language = Language::English;
const FR: Language = Language::French;

fn item(index: u32) -> RecoveryItem {
    RecoveryItem {
        key: RecordingKey { scan: 1, index },
        name: format!("take {index}.mkv"),
        status: SessionStatus::Whole,
        details: Vec::new(),
        repairable: true,
        step: RecoveryStep::Found,
    }
}

fn found(count: u32) -> RecoveryStatus {
    RecoveryStatus::Scanned(RecoveryList {
        recordings: (0..count).map(item).collect(),
        leftovers: 0,
    })
}

/// A sentence: a capital first, a full stop last.
fn sentence(line: &str) {
    assert!(line.ends_with('.'), "{line}");
    assert!(line.starts_with(char::is_uppercase), "{line}");
}

#[test]
fn the_page_says_what_the_last_look_found() {
    let cases = [
        (RecoveryStatus::NotScanned, "has not looked"),
        (RecoveryStatus::Scanning, "Looking for"),
        (
            RecoveryStatus::ScanFailed {
                reason: "the folder is gone".into(),
            },
            "failed: the folder is gone.",
        ),
        (found(0), "No recording needs attention."),
        (found(1), "One recording needs attention"),
        (found(2), "Recordings that need attention: 2;"),
    ];
    for (status, said) in cases {
        let line = found_line(&status, EN);
        sentence(&line);
        assert!(line.contains(said), "{line}");
        assert!(!line.contains(".mkv"), "{line}");
    }
    let reason = "Recovery is not available in this build.";
    let status = RecoveryStatus::Unavailable {
        reason: reason.into(),
    };
    assert_eq!(found_line(&status, EN), reason);
    assert!(found_line(
        &RecoveryStatus::ScanFailed {
            reason: "the folder is gone".into(),
        },
        FR
    )
    .ends_with("a échoué\u{a0}: the folder is gone."));
}

#[test]
fn scan_now_reports_in_words() {
    let none = found(0);
    assert_eq!(
        scan_line(&ScanNow::Idle, &none, EN),
        "No recording needs attention."
    );
    assert_eq!(
        scan_line(&ScanNow::Running, &none, EN),
        "Looking for unfinished recordings."
    );
    assert_eq!(
        scan_line(&ScanNow::Done, &none, EN),
        "Looked again just now. No recording needs attention."
    );
    assert_eq!(
        scan_line(&ScanNow::Done, &none, FR),
        "Nouvelle recherche faite à l’instant. Aucun enregistrement ne demande d’attention."
    );
    let refused = ScanNow::Refused("another recovery step is still running".into());
    assert_eq!(
        scan_line(&refused, &none, EN),
        "Could not look now: another recovery step is still running."
    );
    assert_eq!(
        scan_line(&refused, &none, FR),
        "Impossible de chercher maintenant\u{a0}: une autre étape de récupération est encore en cours."
    );
}

#[test]
fn scan_now_waits_for_a_look_and_is_off_where_nothing_can_be_checked() {
    assert!(can_scan(&ScanNow::Idle, &RecoveryStatus::NotScanned));
    assert!(can_scan(&ScanNow::Done, &found(1)));
    assert!(can_scan(
        &ScanNow::Refused("busy".into()),
        &RecoveryStatus::ScanFailed {
            reason: "gone".into()
        }
    ));
    assert!(!can_scan(&ScanNow::Running, &found(0)));
    assert!(!can_scan(&ScanNow::Idle, &RecoveryStatus::Scanning));
    assert!(!can_scan(
        &ScanNow::Idle,
        &RecoveryStatus::Unavailable {
            reason: "not here".into()
        }
    ));
}

#[test]
fn the_page_says_where_copies_go_and_that_nothing_expires() {
    for language in Language::ALL {
        for chosen in [false, true] {
            assert_eq!(safety_facts(chosen, 256, language).len(), 5);
        }
        let facts = safety_facts(true, 256, language);
        for fact in &facts {
            sentence(fact);
        }
    }
    let facts = safety_facts(false, 512, EN);
    assert!(facts
        .iter()
        .any(|fact| fact.contains("next to its recording")));
    assert!(facts.iter().any(|fact| fact.contains("clip.recovered.mp4")));
    assert!(facts.iter().any(|fact| fact.contains("Nothing is removed")));
    assert!(facts.iter().any(|fact| fact.contains("listed again")));
    assert!(facts.last().is_some_and(|fact| fact.contains("512 MiB")));
    assert!(safety_facts(false, 512, FR)
        .last()
        .is_some_and(|fact| fact.contains("512 Mio")));
    let chosen = safety_facts(true, 512, EN).join(" ");
    assert!(chosen.contains("the folder you chose") && !chosen.contains("next to"));
}

/// A recovery port that answers from memory: nothing found before its
/// first scan, one recording after it, or a refusal when told to.
#[derive(Default)]
struct FakeRecovery {
    status: Mutex<Option<RecoveryStatus>>,
    scans: AtomicUsize,
    refuse: Option<RecoveryActionError>,
}

impl StartupRecovery for FakeRecovery {
    fn status(&self) -> RecoveryStatus {
        self.status
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .unwrap_or(RecoveryStatus::NotScanned)
    }

    fn scan(&self) -> Result<(), RecoveryActionError> {
        if let Some(error) = &self.refuse {
            return Err(error.clone());
        }
        self.scans.fetch_add(1, Ordering::SeqCst);
        *self.status.lock().unwrap_or_else(PoisonError::into_inner) = Some(found(1));
        Ok(())
    }

    fn repair(&self, _: RecordingKey) -> Result<(), RecoveryActionError> {
        Err(RecoveryActionError::Unsupported)
    }

    fn remove_original(
        &self,
        _: &openrecord_application::ports::startup_recovery::ConfirmedRemoval,
    ) -> Result<(), RecoveryActionError> {
        Err(RecoveryActionError::Unsupported)
    }

    fn keep_as_is(&self, _: RecordingKey) -> Result<(), RecoveryActionError> {
        Err(RecoveryActionError::Unsupported)
    }
}

/// The Settings tab on its Recovery page over `port` and `preferences`,
/// speaking `language`.
fn open(
    port: &Arc<FakeRecovery>,
    preferences: &Arc<InMemoryPreferencesStore>,
    language: Language,
) -> (Entity<SettingsView>, VisualTestContext) {
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        recovery: Arc::clone(port) as Arc<dyn StartupRecovery>,
        preferences: Arc::clone(preferences) as Arc<dyn PreferencesStore>,
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    app.set_global(Locale::default().with_choice(LanguageChoice::Fixed(language)));
    let window = app.open_window(size(px(1100.0), px(800.0)), |_, cx| {
        let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
        view.select(SettingsCategory::Recovery, cx);
        view
    });
    let view = window.root(&mut app).expect("the root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    frame(&mut cx);
    (view, cx)
}

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

/// Press the page control `kind` from the keyboard.
fn press(view: &Entity<SettingsView>, cx: &mut VisualTestContext, kind: &'static str) {
    let focus = view.update(cx, |view, cx| view.focus.get(kind, 0, cx));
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
}

/// What the line beside Scan now says.
fn said(view: &Entity<SettingsView>, port: &FakeRecovery, cx: &mut VisualTestContext) -> String {
    let language = cx.update(|_, cx| crate::locale::language(cx));
    let scan = view.read_with(cx, |view, _| view.recovery.scan.clone());
    scan_line(&scan, &port.status(), language)
}

#[test]
fn scan_now_looks_once_and_says_what_it_found() {
    let port = Arc::new(FakeRecovery::default());
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (view, mut cx) = open(&port, &preferences, EN);
    assert_eq!(port.scans.load(Ordering::SeqCst), 0, "nothing on its own");
    assert!(said(&view, &port, &mut cx).contains("has not looked"));

    press(&view, &mut cx, "recovery-scan");
    assert_eq!(port.scans.load(Ordering::SeqCst), 1);
    assert_eq!(
        view.read_with(&cx, |view, _| view.recovery.scan.clone()),
        ScanNow::Done
    );
    let line = said(&view, &port, &mut cx);
    assert!(
        line.starts_with("Looked again just now. One recording needs attention"),
        "{line}"
    );
}

#[test]
fn a_look_is_no_longer_just_now_once_the_page_was_left() {
    let port = Arc::new(FakeRecovery::default());
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (view, mut cx) = open(&port, &preferences, EN);
    press(&view, &mut cx, "recovery-scan");
    assert!(said(&view, &port, &mut cx).starts_with("Looked again just now."));

    // To another page and back.
    view.update(&mut cx, |view, cx| {
        view.select(SettingsCategory::General, cx);
        view.select(SettingsCategory::Recovery, cx);
    });
    frame(&mut cx);
    let line = said(&view, &port, &mut cx);
    assert!(line.starts_with("One recording needs attention"), "{line}");

    // To another tab and back.
    press(&view, &mut cx, "recovery-scan");
    assert!(said(&view, &port, &mut cx).starts_with("Looked again just now."));
    view.update(&mut cx, super::SettingsView::leave);
    let line = said(&view, &port, &mut cx);
    assert!(line.starts_with("One recording needs attention"), "{line}");

    // A look still running is not forgotten.
    view.update(&mut cx, |view, _| {
        view.recovery.scan = ScanNow::Running;
        view.recovery.leave();
        assert_eq!(view.recovery.scan, ScanNow::Running);
    });
}

#[test]
fn a_look_that_ends_while_the_page_is_away_is_not_said_to_be_just_now() {
    let port = Arc::new(FakeRecovery::default());
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (view, mut cx) = open(&port, &preferences, EN);
    let scan = |view: &mut SettingsView, cx: &mut gpui::Context<'_, SettingsView>| {
        view.scan_recordings(Arc::clone(&port) as Arc<dyn StartupRecovery>, cx);
        view.select(SettingsCategory::General, cx);
    };

    // It ends while another page is shown.
    view.update(&mut cx, scan);
    frame(&mut cx);
    assert_eq!(port.scans.load(Ordering::SeqCst), 1);
    view.update(&mut cx, |view, cx| {
        view.select(SettingsCategory::Recovery, cx);
    });
    frame(&mut cx);
    let line = said(&view, &port, &mut cx);
    assert!(line.starts_with("One recording needs attention"), "{line}");

    // The next one, watched to its end, is just now again.
    press(&view, &mut cx, "recovery-scan");
    assert!(said(&view, &port, &mut cx).starts_with("Looked again just now."));

    // One that was refused meanwhile still says why.
    let mut page = RecoveryPage::default();
    page.leave();
    page.ended(Err(RecoveryActionError::Unavailable("No folder.".into())));
    assert_eq!(page.scan, ScanNow::Refused("No folder.".into()));
}

#[test]
fn a_refused_scan_is_said_in_french_and_changes_nothing() {
    let port = Arc::new(FakeRecovery {
        refuse: Some(RecoveryActionError::Busy),
        ..FakeRecovery::default()
    });
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (view, mut cx) = open(&port, &preferences, FR);
    press(&view, &mut cx, "recovery-scan");
    assert_eq!(port.scans.load(Ordering::SeqCst), 0);
    assert_eq!(
        said(&view, &port, &mut cx),
        "Impossible de chercher maintenant\u{a0}: une autre étape de récupération est encore en cours."
    );
    assert_eq!(port.status(), RecoveryStatus::NotScanned);
}

#[test]
fn the_switch_saves_the_look_at_startup() {
    let port = Arc::new(FakeRecovery::default());
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (view, mut cx) = open(&port, &preferences, EN);
    assert_eq!(preferences.recovery_preferences().expect("readable"), None);

    press(&view, &mut cx, "recovery-switch");
    assert_eq!(
        preferences.recovery_preferences().expect("readable"),
        Some(RecoveryPreferences {
            scan_at_start: false
        }),
        "turned off"
    );
    press(&view, &mut cx, "recovery-switch");
    assert_eq!(
        preferences.recovery_preferences().expect("readable"),
        Some(RecoveryPreferences::DEFAULT),
        "turned back on"
    );
    view.read_with(&cx, |view, _| assert_eq!(view.recovery.error, None));
    assert_eq!(
        port.scans.load(Ordering::SeqCst),
        0,
        "the switch scans nothing"
    );
}

#[test]
fn a_switch_the_store_cannot_keep_says_why_in_the_language_of_the_frame() {
    let mut page = super::recovery_settings::RecoveryPage::default();
    page.error = Some("disk full".to_owned());
    assert_eq!(
        page.error_text(EN).as_deref(),
        Some("Could not save the recovery setting: disk full.")
    );
    assert_eq!(
        page.error_text(FR).as_deref(),
        Some("Impossible d’enregistrer le réglage de récupération\u{a0}: le disque est plein.")
    );
}

#[test]
fn the_page_draws_where_nothing_can_be_checked() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        preferences: Arc::clone(&preferences) as Arc<dyn PreferencesStore>,
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(960.0), px(600.0)), |_, cx| {
        let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
        view.select(SettingsCategory::Recovery, cx);
        view
    });
    let view = window.root(&mut app).expect("the root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    frame(&mut cx);
    view.read_with(&cx, |view, _| {
        assert_eq!(view.category(), SettingsCategory::Recovery);
        assert_eq!(view.recovery.scan, ScanNow::Idle);
    });
}
