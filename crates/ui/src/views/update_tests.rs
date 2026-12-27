//! The update notice and the Updates page in a headless GPUI window
//! (ADR-0036), with a release feed, an installer and a recorder that are
//! fakes: no test opens a network connection or starts a program.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use gpui::{px, size, Entity, TestAppContext, VisualTestContext, Window};
use openrecord_application::errors::ApplicationError;
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::live::{GoLive, LiveError, LiveStatus};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::recorder::{
    RecordedFile, Recorder, RecorderError, RecorderStatus,
};
use openrecord_application::ports::updates::{
    CheckedInstaller, Downloaded, PublishedRelease, ReleaseAsset, ReleaseFeed, UpdateInstaller,
    UpdatePackage,
};
use openrecord_application::services::updates::{UpdateCheck, UpdatePlatform, UpdateProblem};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::version::Version;

use super::{problem_key, reason, UpdateState, UpdateView};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};

/// What the fake feed answers.
#[derive(Clone)]
enum Answer {
    Releases(Vec<PublishedRelease>),
    Offline,
}

/// A release feed that answers what the test set and counts the calls.
struct Feed {
    answer: Mutex<Answer>,
    calls: AtomicUsize,
}

impl Feed {
    fn new(answer: Answer) -> Arc<Self> {
        Arc::new(Self {
            answer: Mutex::new(answer),
            calls: AtomicUsize::new(0),
        })
    }

    fn answer(&self, answer: Answer) {
        *self.answer.lock().expect("not poisoned") = answer;
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl ReleaseFeed for Feed {
    fn published(&self) -> Result<Vec<PublishedRelease>, ApplicationError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        match self.answer.lock().expect("not poisoned").clone() {
            Answer::Releases(releases) => Ok(releases),
            Answer::Offline => Err(ApplicationError::Adapter(
                "cannot list the releases on GitHub: offline".to_owned(),
            )),
        }
    }
}

/// Release 1.1.0 with its Windows installer and checksums.
fn release() -> PublishedRelease {
    let asset = |name: &str| ReleaseAsset {
        name: name.to_owned(),
        url: format!("https://example.test/{name}"),
    };
    PublishedRelease {
        version: "1.1.0".parse().expect("a version"),
        page: "https://example.test/v1.1.0".to_owned(),
        assets: vec![
            asset("OpenRecord-1.1.0-windows-x64-setup.exe"),
            asset("SHA256SUMS.txt"),
        ],
    }
}

/// An installer that records what it was asked and never starts anything.
#[derive(Default)]
struct Installer {
    prepared: AtomicUsize,
    launched: AtomicUsize,
    /// Whether an earlier start ended without replacing the program.
    ended_early: AtomicBool,
    /// Whether the download fails.
    fails: AtomicBool,
}

impl UpdateInstaller for Installer {
    fn prepare(
        &self,
        _: &UpdatePackage,
        progress: &dyn Fn(Downloaded),
    ) -> Result<CheckedInstaller, ApplicationError> {
        self.prepared.fetch_add(1, Ordering::SeqCst);
        progress(Downloaded {
            bytes: 420,
            total: Some(1_000),
        });
        if self.fails.load(Ordering::SeqCst) {
            return Err(ApplicationError::Adapter("the file is damaged".to_owned()));
        }
        Ok(CheckedInstaller {
            path: PathBuf::from("setup.exe"),
        })
    }

    fn launch(&self, _: &CheckedInstaller) -> Result<(), ApplicationError> {
        self.launched.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn ended_early(&self, _: &UpdatePackage) -> bool {
        self.ended_early.swap(false, Ordering::SeqCst)
    }
}

/// A recorder that is always recording.
struct Recording;

impl Recorder for Recording {
    fn status(&self) -> RecorderStatus {
        RecorderStatus::Recording {
            path: PathBuf::from("take.mp4"),
            recorded: std::time::Duration::from_secs(3),
            note: None,
            paused: false,
        }
    }

    fn start(&self) -> Result<PathBuf, RecorderError> {
        Err(RecorderError::Busy)
    }

    fn stop(&self) -> Result<RecordedFile, RecorderError> {
        Err(RecorderError::NotRecording)
    }
}

/// A Go Live control that is always live.
struct OnAir;

impl GoLive for OnAir {
    fn status(&self) -> LiveStatus {
        LiveStatus::Live { destinations: 1 }
    }

    fn start(&self) -> Result<usize, LiveError> {
        Err(LiveError::Busy)
    }

    fn stop(&self) -> Result<(), LiveError> {
        Err(LiveError::Busy)
    }

    fn retry(&self, _: DestinationId) -> Result<(), LiveError> {
        Err(LiveError::NotFailed)
    }
}

/// The services of a release build at 1.0.0 that checks with `feed`.
fn services(
    feed: &Arc<Feed>,
    preferences: &Arc<InMemoryPreferencesStore>,
    installer: Option<Arc<Installer>>,
) -> UiServices {
    let mut services = UiServices {
        preferences: Arc::clone(preferences) as Arc<dyn PreferencesStore>,
        ..UiServices::in_memory()
    };
    services.updates.check = Some(Arc::new(UpdateCheck::new(
        Arc::clone(feed) as Arc<dyn ReleaseFeed>,
        Version::new(1, 0, 0),
        UpdatePlatform::WindowsX64,
    )));
    services.updates.installer = installer.map(|installer| installer as Arc<dyn UpdateInstaller>);
    services.updates.version = "1.0.0".to_owned();
    services
}

/// The notice in its own window, after the check at startup settled, with
/// its question put aside.
fn notice(services: UiServices) -> (Entity<UpdateView>, VisualTestContext) {
    let (view, mut cx) = asked(services);
    view.update(&mut cx, |view, cx| {
        view.asking = false;
        cx.notify();
    });
    (view, cx)
}

/// The notice in its own window, after the check at startup settled.
fn asked(services: UiServices) -> (Entity<UpdateView>, VisualTestContext) {
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(960.0), px(200.0)), |_, cx| UpdateView::new(cx));
    let view = window.root(&mut app).expect("the root is the notice");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    (view, cx)
}

fn state(view: &Entity<UpdateView>, cx: &VisualTestContext) -> UpdateState {
    view.read_with(cx, |view, _| view.state().clone())
}

fn drawn(cx: &mut VisualTestContext) -> bool {
    cx.update(Window::simulate_next_frame);
    cx.debug_bounds("update-notice").is_some()
}

#[test]
fn the_check_at_startup_runs_unless_it_was_turned_off() {
    let feed = Feed::new(Answer::Releases(vec![release()]));
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    preferences
        .save_checks_for_updates(false)
        .expect("in memory");
    let (view, mut cx) = notice(services(&feed, &preferences, None));
    assert_eq!(feed.calls(), 0, "turned off: no request at startup");
    assert_eq!(state(&view, &cx), UpdateState::Unchecked);
    assert!(!drawn(&mut cx));

    let feed = Feed::new(Answer::Releases(vec![release()]));
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (view, mut cx) = notice(services(&feed, &preferences, None));
    assert_eq!(feed.calls(), 1, "on by default: one request at startup");
    let update = state(&view, &cx)
        .update()
        .cloned()
        .expect("1.1.0 is offered to 1.0.0");
    assert_eq!(update.version.to_string(), "1.1.0");
    assert!(
        update.package.is_some(),
        "the installer and checksums are there"
    );
    assert!(drawn(&mut cx));
}

#[test]
fn check_now_reports_up_to_date_an_update_or_why_it_failed() {
    let feed = Feed::new(Answer::Releases(Vec::new()));
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (view, mut cx) = notice(services(&feed, &preferences, None));
    assert_eq!(state(&view, &cx), UpdateState::UpToDate);
    assert!(!drawn(&mut cx), "nothing newer: no notice");

    feed.answer(Answer::Offline);
    view.update(&mut cx, UpdateView::check_now);
    cx.run_until_parked();
    let failed = state(&view, &cx);
    assert_eq!(
        failed,
        UpdateState::CheckFailed(
            "GitHub could not be reached. Check your internet connection, then try again."
                .to_owned()
        )
    );
    assert_eq!(
        failed.summary(crate::locale::Language::English),
        "The check failed: GitHub could not be reached. Check your internet connection, then \
         try again."
    );
    assert!(!drawn(&mut cx), "a failed check shows no notice");

    feed.answer(Answer::Releases(vec![release()]));
    view.update(&mut cx, UpdateView::check_now);
    cx.run_until_parked();
    assert!(matches!(state(&view, &cx), UpdateState::Available(_)));
    assert!(drawn(&mut cx));
    assert_eq!(feed.calls(), 3);
}

#[test]
fn hide_hides_the_notice_until_the_next_check() {
    let feed = Feed::new(Answer::Releases(vec![release()]));
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (view, mut cx) = notice(services(&feed, &preferences, None));
    assert!(drawn(&mut cx));

    view.update(&mut cx, UpdateView::hide);
    assert!(!drawn(&mut cx), "hidden");
    assert!(
        matches!(state(&view, &cx), UpdateState::Available(_)),
        "the update is still offered on the Updates page"
    );

    view.update(&mut cx, UpdateView::check_now);
    cx.run_until_parked();
    assert!(drawn(&mut cx), "a new check shows it again");
}

#[test]
fn nothing_downloads_or_starts_while_a_recording_runs() {
    let feed = Feed::new(Answer::Releases(vec![release()]));
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let installer = Arc::new(Installer::default());
    let mut services = services(&feed, &preferences, Some(Arc::clone(&installer)));
    services.recorder = Arc::new(Recording);
    let (view, mut cx) = notice(services);

    view.update(&mut cx, UpdateView::update_now);
    cx.run_until_parked();
    assert_eq!(installer.prepared.load(Ordering::SeqCst), 0, "no download");
    assert_eq!(installer.launched.load(Ordering::SeqCst), 0, "no installer");
    let refused = state(&view, &cx);
    let UpdateState::InstallFailed { reason, .. } = &refused else {
        panic!("{refused:?}");
    };
    assert_eq!(reason, "a recording is running. Stop it, then update.");
    assert!(drawn(&mut cx), "the notice says why");
    assert_eq!(cx.opened_url(), None, "no page opened either");
}

/// Open Record quits for the installer, which may end without installing:
/// the user refused the administrator prompt, or a file was in use.
#[test]
fn an_installer_that_ended_early_is_said_at_the_next_start() {
    let feed = Feed::new(Answer::Releases(vec![release()]));
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let installer = Arc::new(Installer::default());
    installer.ended_early.store(true, Ordering::SeqCst);
    let (view, mut cx) = notice(services(&feed, &preferences, Some(installer)));
    let failed = state(&view, &cx);
    assert!(
        matches!(failed, UpdateState::InstallFailed { .. }),
        "{failed:?}"
    );
    assert_eq!(
        failed.summary(crate::locale::Language::English),
        "The update did not start: the installer ended without replacing Open Record. The \
         Windows permission prompt may have been refused."
    );
    assert!(drawn(&mut cx), "the notice says why");
    assert!(failed.update().is_some(), "Update is offered again");

    view.update(&mut cx, UpdateView::check_now);
    cx.run_until_parked();
    assert!(
        matches!(state(&view, &cx), UpdateState::Available(_)),
        "said once"
    );
}

/// The Updates page has its own Update button, which works after Hide.
#[test]
fn an_update_that_fails_after_hide_says_why() {
    let feed = Feed::new(Answer::Releases(vec![release()]));
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let installer = Arc::new(Installer::default());
    let mut services = services(&feed, &preferences, Some(installer));
    services.recorder = Arc::new(Recording);
    let (view, mut cx) = notice(services);
    view.update(&mut cx, UpdateView::hide);
    assert!(!drawn(&mut cx), "hidden");

    view.update(&mut cx, UpdateView::update_now);
    cx.run_until_parked();
    assert_eq!(
        state(&view, &cx).summary(crate::locale::Language::English),
        "The update did not start: a recording is running. Stop it, then update.",
        "the status line of the Updates page"
    );
    assert!(drawn(&mut cx), "the notice is back for the new attempt");
}

#[test]
fn nothing_downloads_or_starts_while_a_stream_runs() {
    let feed = Feed::new(Answer::Releases(vec![release()]));
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let installer = Arc::new(Installer::default());
    let mut services = services(&feed, &preferences, Some(Arc::clone(&installer)));
    services.live = Arc::new(OnAir);
    let (view, mut cx) = notice(services);

    view.update(&mut cx, UpdateView::update_now);
    cx.run_until_parked();
    assert_eq!(installer.prepared.load(Ordering::SeqCst), 0, "no download");
    assert_eq!(installer.launched.load(Ordering::SeqCst), 0, "no installer");
    let refused = state(&view, &cx);
    let UpdateState::InstallFailed { reason, .. } = &refused else {
        panic!("{refused:?}");
    };
    assert_eq!(reason, "a stream is running. End it, then update.");
    assert!(drawn(&mut cx), "the notice says why");
}

#[test]
fn without_an_installer_update_opens_the_release_page() {
    let feed = Feed::new(Answer::Releases(vec![release()]));
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (view, mut cx) = notice(services(&feed, &preferences, None));

    view.update(&mut cx, UpdateView::update_now);
    cx.run_until_parked();
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://example.test/v1.1.0")
    );
    assert!(
        matches!(state(&view, &cx), UpdateState::Available(_)),
        "nothing was installed"
    );
}

#[test]
fn yes_installs_the_update_found_at_startup_and_no_keeps_this_version() {
    let feed = Feed::new(Answer::Releases(vec![release()]));
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let installer = Arc::new(Installer::default());
    let (view, mut cx) = asked(services(&feed, &preferences, Some(Arc::clone(&installer))));
    assert!(view.read_with(&cx, |view, _| view.asking()));
    assert!(!drawn(&mut cx), "the question stands for the notice");

    view.update(&mut cx, |view, cx| view.answer(false, cx));
    cx.run_until_parked();
    assert!(!view.read_with(&cx, |view, _| view.asking()));
    assert!(!drawn(&mut cx), "nothing more is said until the next start");
    assert_eq!(installer.prepared.load(Ordering::SeqCst), 0, "no download");
    assert!(
        matches!(state(&view, &cx), UpdateState::Available(_)),
        "still offered on the Updates page"
    );

    let (view, mut cx) = asked(services(&feed, &preferences, Some(Arc::clone(&installer))));
    assert!(view.read_with(&cx, |view, _| view.asking()), "asked again");
    view.update(&mut cx, |view, cx| view.answer(true, cx));
    cx.run_until_parked();
    assert_eq!(installer.prepared.load(Ordering::SeqCst), 1);
    assert_eq!(installer.launched.load(Ordering::SeqCst), 1);
}

#[test]
fn the_question_is_for_the_start_and_never_over_a_recording_or_a_stream() {
    let feed = Feed::new(Answer::Releases(Vec::new()));
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (view, mut cx) = asked(services(&feed, &preferences, None));
    feed.answer(Answer::Releases(vec![release()]));
    view.update(&mut cx, UpdateView::check_now);
    cx.run_until_parked();
    assert!(!view.read_with(&cx, |view, _| view.asking()), "asked for");
    assert!(drawn(&mut cx), "the notice");

    let mut busy = services(&feed, &preferences, None);
    busy.recorder = Arc::new(Recording);
    let mut on_air = services(&feed, &preferences, None);
    on_air.live = Arc::new(OnAir);
    for services in [busy, on_air] {
        let (view, mut cx) = asked(services);
        assert!(!view.read_with(&cx, |view, _| view.asking()));
        assert!(drawn(&mut cx), "the notice instead");
    }
}

/// The dialog follows the update it was asked for: how far it is, why it
/// failed, and the same again.
#[test]
fn the_dialog_follows_the_download_and_can_be_put_aside() {
    let feed = Feed::new(Answer::Releases(vec![release()]));
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let installer = Arc::new(Installer::default());
    installer.fails.store(true, Ordering::SeqCst);
    let (view, mut cx) = asked(services(&feed, &preferences, Some(Arc::clone(&installer))));
    view.update(&mut cx, |view, cx| view.answer(true, cx));
    assert!(view.read_with(&cx, |view, _| view.in_dialog()));
    assert_eq!(view.read_with(&cx, |view, _| view.downloaded()), None);
    cx.run_until_parked();
    assert_eq!(view.read_with(&cx, |view, _| view.downloaded()), Some(420));
    assert!(matches!(
        state(&view, &cx),
        UpdateState::InstallFailed { .. }
    ));
    assert!(view.read_with(&cx, |view, _| view.in_dialog()), "says why");
    assert!(!drawn(&mut cx), "the dialog stands for the notice");

    view.update(&mut cx, |view, cx| {
        view.update_now(cx);
        view.leave_dialog(cx);
    });
    assert!(!view.read_with(&cx, |view, _| view.in_dialog()));
    assert!(drawn(&mut cx), "the notice follows it");
    cx.run_until_parked();
    assert_eq!(installer.prepared.load(Ordering::SeqCst), 2);
    assert!(drawn(&mut cx), "and says why it failed");
}

/// Every problem says what to do next, in the language of the interface,
/// and never in the words of the network or of the system.
#[test]
fn a_failed_update_says_what_to_do_in_each_language() {
    use crate::locale::{text, Language};
    let mut said = std::collections::HashSet::new();
    for problem in UpdateProblem::ALL {
        for language in Language::ALL {
            let sentence = text(problem_key(problem), language);
            assert!(sentence.ends_with('.'), "{sentence}");
            // What happened, then what to do.
            assert!(sentence.matches(". ").count() >= 1, "{sentence}");
            assert!(said.insert(sentence), "{problem:?} in {language:?}");
        }
    }
    let error = ApplicationError::Adapter("the download was cut: io: unexpected end".to_owned());
    assert_eq!(
        reason(&error, Language::French),
        "le téléchargement s’est interrompu. Vérifiez votre connexion internet, puis réessayez."
    );
}
