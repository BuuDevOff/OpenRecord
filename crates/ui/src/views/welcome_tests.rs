//! The first steps in the shell, in GPUI's test window (nothing on screen).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use gpui::{size, Modifiers, TestAppContext, VisualTestContext};
use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::recorder::{
    RecordedFile, Recorder, RecorderError, RecorderStatus,
};
use openrecord_application::ports::start_history::StartRecord;
use openrecord_application::ports::telemetry_consent::TelemetryConsentStore;
use openrecord_application::ports::welcome::WelcomeStore;
use openrecord_application::services::safe_mode::StartupMode;

use super::super::settings::telemetry_consent::Question;
use super::super::title_bar;
use super::*;
use crate::locale::Locale;

#[derive(Default)]
struct Kept(AtomicBool);

impl WelcomeStore for Kept {
    fn seen(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
    fn set_seen(&self) -> Result<(), ApplicationError> {
        self.0.store(true, Ordering::SeqCst);
        Ok(())
    }
}

struct Opened {
    cx: VisualTestContext,
    shell: Entity<Shell>,
    kept: Arc<Kept>,
    /// The consents to the reports and to both statistics.
    consents: [Arc<dyn TelemetryConsentStore>; 3],
}

impl Opened {
    fn new(seen: bool, mode: StartupMode, width: f32, height: f32, language: &str) -> Self {
        Self::start(seen, false, mode, (width, height), language)
    }

    /// A start where the question was not answered.
    fn asked(seen: bool, language: &str) -> Self {
        Self::start(seen, true, StartupMode::NORMAL, (960.0, 600.0), language)
    }

    fn start(
        seen: bool,
        ask: bool,
        mode: StartupMode,
        (width, height): (f32, f32),
        language: &str,
    ) -> Self {
        Self::start_with(seen, mode, (width, height), language, |services| {
            services.startup.ask_telemetry = ask;
        })
    }

    fn start_with(
        seen: bool,
        mode: StartupMode,
        (width, height): (f32, f32),
        language: &str,
        set: impl FnOnce(&mut UiServices),
    ) -> Self {
        let kept = Arc::new(Kept(AtomicBool::new(seen)));
        let mut services = UiServices::in_memory();
        services.startup.mode = mode;
        set(&mut services);
        let consents = [
            Arc::clone(&services.startup.consent_store),
            Arc::clone(&services.startup.statistics_store),
            Arc::clone(&services.startup.usage_store),
        ];
        services.startup.welcome = Some(Arc::clone(&kept) as Arc<_>);
        let mut app = TestAppContext::single();
        app.set_global(services);
        let window = app.open_window(size(px(width), px(height)), |window, cx| {
            Shell::new(ThemeSettings::default(), window, cx)
        });
        app.set_global(Locale::from_system_tags([language]));
        let shell = window.root(&mut app).expect("the shell");
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        cx.simulate_accessibility_activation();
        let mut opened = Self {
            cx,
            shell,
            kept,
            consents,
        };
        opened.settle();
        opened
    }

    fn first(language: &str) -> Self {
        Self::new(false, StartupMode::NORMAL, 960.0, 600.0, language)
    }

    fn settle(&mut self) {
        self.cx.run_until_parked();
        self.cx.update(|window, _| window.refresh());
        self.cx.run_until_parked();
    }

    fn draws(&mut self, selector: &'static str) -> bool {
        self.cx.debug_bounds(selector).is_some()
    }

    fn click(&mut self, selector: &'static str) {
        let at = self
            .cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is not drawn"))
            .center();
        self.cx.simulate_click(at, Modifiers::none());
        self.settle();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.settle();
    }

    fn answers(&self) -> [TelemetryConsent; 3] {
        [0, 1, 2].map(|at| self.consents[at].consent().unwrap())
    }

    /// Press the switch of the usage statistics, as Settings > Privacy does.
    fn turn_off_usage(&mut self) {
        let settings = self.shell.read_with(&self.cx, |shell, cx| {
            shell.welcome().read(cx).settings.clone()
        });
        settings.update(&mut self.cx, |settings, cx| {
            settings.answer_telemetry(Question::Usage, TelemetryConsent::Off, cx);
        });
        self.settle();
    }

    fn tree(&mut self) -> String {
        self.cx
            .update(|window, _| window.debug_a11y_tree_json())
            .expect("a screen reader is attached")
    }
}

#[test]
fn it_shows_once_and_goes_through_its_pages() {
    let mut opened = Opened::first("en-US");
    for said in [
        "Pick your theme",
        "1 of 4",
        "Check your sound",
        "Record, or keep a clip",
        "Go live everywhere",
        "Add your channels",
    ] {
        assert!(opened.tree().contains(said), "{said}");
        assert!(!opened.kept.seen(), "not kept before its end");
        opened.keys("enter");
    }
    assert!(!opened.draws("welcome"));
    assert!(opened.kept.seen());
    // At the next start it stays closed.
    let mut again = Opened::new(true, StartupMode::NORMAL, 1280.0, 800.0, "en-US");
    assert!(!again.draws("welcome"));
}

#[test]
fn the_first_page_asks_and_only_its_buttons_answer() {
    for (button, answer) in [
        ("welcome-yes", TelemetryConsent::On),
        ("welcome-no", TelemetryConsent::Off),
    ] {
        let mut opened = Opened::asked(false, "en-US");
        // Its bare keys do nothing, and nothing passes it.
        opened.keys("enter");
        opened.keys("escape");
        assert!(opened.draws("welcome-question"));
        assert!(!opened.draws("welcome-skip") && !opened.draws("welcome-next"));
        assert_eq!(opened.answers(), [TelemetryConsent::Off; 3]);
        assert!(opened.tree().contains("Nothing is sent without your yes"));

        opened.click(button);
        assert_eq!(opened.answers(), [answer; 3]);
        assert!(opened.tree().contains("Pick your theme"));
        assert!(!opened.draws("welcome-back"), "answered once");
        opened.keys("escape");
        assert!(opened.kept.seen());
        // Settings shows the steps again, not the question.
        let shell = opened.shell.clone();
        shell.update(&mut opened.cx, Shell::show_welcome);
        opened.settle();
        assert!(opened.draws("welcome-dark") && !opened.draws("welcome-question"));
    }
}

#[test]
fn who_saw_the_steps_is_asked_the_question_alone() {
    let mut opened = Opened::asked(true, "fr-FR");
    assert!(opened.draws("welcome-question"));
    opened.click("welcome-no");
    assert!(!opened.draws("welcome"));
    assert_eq!(opened.answers(), [TelemetryConsent::Off; 3]);
}

#[test]
fn both_answers_look_alike_and_fit_the_smallest_window() {
    for language in ["en-US", "fr-FR"] {
        let mut opened = Opened::asked(false, language);
        let mut at = |name| opened.cx.debug_bounds(name).expect(name);
        let (yes, no) = (at("welcome-yes"), at("welcome-no"));
        let (asked, whole) = (at("welcome-question"), at("welcome"));
        assert_eq!((yes.size, yes.top()), (no.size, no.top()), "{language}");
        assert!(asked.bottom() < yes.top(), "{language}: {asked:?} {yes:?}");
        assert!(yes.bottom() <= whole.bottom() && yes.right() <= whole.right());
    }
}

#[test]
fn the_theme_changes_at_once() {
    let mut opened = Opened::first("fr-FR");
    assert!(opened.tree().contains("Choisissez votre thème"));
    opened.click("welcome-light");
    let theme = |opened: &Opened| {
        opened
            .shell
            .read_with(&opened.cx, |shell, _| shell.settings().theme)
    };
    assert_eq!(theme(&opened), ThemeKind::LightGlass);
    opened.click("welcome-dark");
    assert_eq!(theme(&opened), ThemeKind::DarkGlass);
    assert!(opened.draws("welcome"), "still there");
}

#[test]
fn the_tour_or_all_of_it_can_be_passed() {
    let mut opened = Opened::first("en-US");
    opened.click("welcome-next");
    opened.click("welcome-pass-tour");
    assert!(opened.tree().contains("Add your channels"));
    opened.click("welcome-back");
    assert!(opened.tree().contains("Go live everywhere"));
    opened.click("welcome-skip");
    assert!(!opened.draws("welcome") && opened.kept.seen());

    let mut opened = Opened::first("en-US");
    opened.keys("escape");
    assert!(!opened.draws("welcome") && opened.kept.seen());
}

#[test]
fn without_a_sign_in_a_key_is_pasted_in_settings() {
    let mut opened = Opened::first("en-US");
    opened.click("welcome-next");
    opened.click("welcome-pass-tour");
    let tree = opened.tree();
    for platform in ["Twitch", "YouTube", "Kick", "TikTok", "Instagram"] {
        assert!(tree.contains(platform), "{platform}: {tree}");
    }
    assert!(tree.contains("Paste the stream key"), "{tree}");
    opened.click("account-paste-key-twitch");
    assert!(!opened.draws("welcome"));
    assert!(opened.kept.seen());
    let tree = opened.tree();
    assert!(tree.contains("Stream key"), "the form of its key: {tree}");
}

#[test]
fn settings_shows_it_again() {
    let mut opened = Opened::new(true, StartupMode::NORMAL, 1280.0, 1600.0, "en-US");
    let shell = opened.shell.clone();
    shell.update(&mut opened.cx, Shell::show_welcome);
    opened.settle();
    assert!(opened.draws("welcome"));
}

#[test]
fn every_page_fits_the_smallest_window() {
    for language in ["en-US", "fr-FR"] {
        let mut opened = Opened::first(language);
        for (page, kind) in PAGES.into_iter().enumerate().skip(THEME) {
            let whole = opened.cx.debug_bounds("welcome").expect("open");
            let next = opened.cx.debug_bounds("welcome-next").expect("its button");
            assert!(next.bottom() <= whole.bottom(), "{language}, page {page}");
            let drawn = match kind {
                Page::Theme => Some("welcome-light"),
                Page::Tour(..) => Some("welcome-studio"),
                Page::Question | Page::Channels => None,
            };
            if let Some(drawn) = drawn {
                let drawn = opened.cx.debug_bounds(drawn).expect("its picture");
                assert!(
                    drawn.bottom() <= next.top() && drawn.right() <= whole.right(),
                    "{language}, page {page}: {drawn:?} over {next:?} in {whole:?}"
                );
            }
            opened.click("welcome-next");
        }
    }
}

#[test]
fn a_safe_start_goes_straight_to_the_studio() {
    let mode = StartupMode::decide(true, StartRecord::default());
    let mut opened = Opened::new(false, mode, 1280.0, 800.0, "en-US");
    assert!(!opened.draws("welcome"));
    assert!(!opened.kept.seen(), "the next normal start shows it");
}

/// A start of an alpha: its question was answered with `kept`, or not.
fn alpha(seen: bool, kept: Option<TelemetryConsent>, mode: StartupMode) -> Opened {
    let answer = kept.unwrap_or_default();
    Opened::start_with(seen, mode, (960.0, 600.0), "en-US", |services| {
        let startup = &mut services.startup;
        startup.needs_telemetry = true;
        startup.ask_telemetry = kept.is_none();
        (startup.consent, startup.statistics, startup.usage) = (answer, answer, answer);
    })
}

/// The question, its help and the closed page speak of this version: they
/// change when a version leaves the beta.
#[test]
fn the_consent_names_the_stage_of_this_version() {
    for language in Language::ALL {
        let Some(badge) = title_bar::stage_badge(env!("CARGO_PKG_VERSION")) else {
            return;
        };
        let stage = text(badge, language).to_lowercase();
        for key in [
            Key::WelcomeAskNeeded,
            Key::WelcomeAskNeededChange,
            Key::ClosedHelp,
        ] {
            let said = text(key, language).to_lowercase();
            assert!(said.contains(&stage), "{language:?}: {said}");
        }
    }
}

#[test]
fn an_alpha_stays_closed_after_a_no_until_a_yes() {
    let mut opened = alpha(false, None, StartupMode::NORMAL);
    assert!(opened.tree().contains("the app stays closed"));
    opened.click("welcome-no");
    assert_eq!(opened.answers(), [TelemetryConsent::Off; 3]);
    // Nothing goes past it: not its keys, nor what opens another page.
    opened.keys("enter");
    opened.keys("escape");
    let shell = opened.shell.clone();
    shell.update(&mut opened.cx, |shell, cx| {
        shell.welcome_to_settings(cx);
        shell.show_welcome(cx);
    });
    opened.settle();
    assert!(opened.draws("welcome-quit") && !opened.draws("welcome-no"));
    assert!(opened.tree().contains("needs your reports"));
    assert!(!opened.draws("welcome-skip") && !opened.draws("welcome-dark"));

    opened.click("welcome-yes");
    assert_eq!(opened.answers(), [TelemetryConsent::On; 3]);
    assert!(opened.draws("welcome-dark"), "the steps go on");
}

#[test]
fn an_alpha_that_was_refused_starts_closed_on_a_safe_start_too() {
    let safe = StartupMode::decide(true, StartRecord::default());
    for (mode, kept) in [
        (StartupMode::NORMAL, Some(TelemetryConsent::Off)),
        (safe, Some(TelemetryConsent::Off)),
        (safe, None),
    ] {
        let mut opened = alpha(true, kept, mode);
        assert!(opened.draws("welcome-quit"), "{mode:?} {kept:?}");
        opened.click("welcome-yes");
        assert!(!opened.draws("welcome"), "{mode:?} {kept:?}");
    }
    let mut opened = alpha(true, Some(TelemetryConsent::On), StartupMode::NORMAL);
    assert!(!opened.draws("welcome"));
}

#[test]
fn turning_one_off_in_settings_closes_an_alpha_and_no_other_version() {
    for needs in [true, false] {
        let mut opened = alpha(true, Some(TelemetryConsent::On), StartupMode::NORMAL);
        opened.cx.update(|_, cx| {
            cx.global_mut::<UiServices>().startup.needs_telemetry = needs;
        });
        opened.turn_off_usage();
        assert_eq!(opened.draws("welcome-quit"), needs);
        let closed = opened.cx.update(|_, cx| access_closed(cx));
        assert_eq!(closed, needs, "what the shortcuts and the panels ask");
    }
}

/// A recorder whose status is what the test says.
struct Recording(AtomicBool);

impl Recorder for Recording {
    fn status(&self) -> RecorderStatus {
        if self.0.load(Ordering::SeqCst) {
            RecorderStatus::Starting
        } else {
            RecorderStatus::Ready {
                setup: String::new(),
                last: None,
                problem: None,
            }
        }
    }
    fn start(&self) -> Result<PathBuf, RecorderError> {
        Err(RecorderError::NotRecording)
    }
    fn stop(&self) -> Result<RecordedFile, RecorderError> {
        Err(RecorderError::NotRecording)
    }
}

#[test]
fn an_alpha_closes_only_once_the_recording_ends() {
    let recorder = Arc::new(Recording(AtomicBool::new(true)));
    let mut opened = Opened::start_with(
        true,
        StartupMode::NORMAL,
        (960.0, 600.0),
        "en-US",
        |services| {
            services.recorder = Arc::clone(&recorder) as Arc<_>;
            let startup = &mut services.startup;
            startup.needs_telemetry = true;
            let on = TelemetryConsent::On;
            (startup.consent, startup.statistics, startup.usage) = (on, on, on);
        },
    );
    opened.turn_off_usage();
    assert_eq!(opened.answers()[2], TelemetryConsent::Off, "kept at once");
    assert!(!opened.draws("welcome"), "it can still be stopped");

    recorder.0.store(false, Ordering::SeqCst);
    opened.cx.executor().advance_clock(Duration::from_secs(1));
    opened.settle();
    assert!(opened.draws("welcome-quit"));
}

#[test]
fn the_closed_page_fits_the_smallest_window() {
    for language in ["en-US", "fr-FR"] {
        for kept in [None, Some(TelemetryConsent::Off)] {
            let mut opened = alpha(true, kept, StartupMode::NORMAL);
            opened
                .cx
                .update(|_, cx| cx.set_global(Locale::from_system_tags([language])));
            opened.settle();
            let mut at = |name| opened.cx.debug_bounds(name).expect(name);
            let first = if kept.is_none() {
                "welcome-no"
            } else {
                "welcome-quit"
            };
            let (yes, first) = (at("welcome-yes"), at(first));
            let (asked, whole) = (at("welcome-question"), at("welcome"));
            assert_eq!((yes.size, yes.top()), (first.size, first.top()));
            assert!(asked.bottom() < yes.top(), "{language}: {asked:?} {yes:?}");
            assert!(at("welcome-more").bottom() <= whole.bottom(), "{language}");
        }
    }
}
