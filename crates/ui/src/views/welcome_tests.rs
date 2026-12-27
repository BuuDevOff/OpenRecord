//! The first steps in the shell, in GPUI's test window (nothing on screen).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use gpui::{size, Modifiers, TestAppContext, VisualTestContext};
use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::start_history::StartRecord;
use openrecord_application::ports::welcome::WelcomeStore;
use openrecord_application::services::safe_mode::StartupMode;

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
}

impl Opened {
    fn new(seen: bool, mode: StartupMode, width: f32, height: f32, language: &str) -> Self {
        let kept = Arc::new(Kept(AtomicBool::new(seen)));
        let mut services = UiServices::in_memory();
        services.startup.mode = mode;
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
        let mut opened = Self { cx, shell, kept };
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
fn the_first_page_says_what_is_sent() {
    let mut opened = Opened::first("en-US");
    let tree = opened.tree();
    assert!(tree.contains("Settings > Privacy turns them off"), "{tree}");
    opened.cx.update(|_, cx| {
        cx.global_mut::<UiServices>().startup.telemetry_rule = TelemetryRule::Required;
    });
    opened.settle();
    assert!(opened
        .tree()
        .contains("Alpha and beta versions always send"));
    opened.click("welcome-next");
    assert!(!opened.draws("welcome-sent-words"));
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
        for (page, kind) in PAGES.into_iter().enumerate() {
            let whole = opened.cx.debug_bounds("welcome").expect("open");
            let next = opened.cx.debug_bounds("welcome-next").expect("its button");
            assert!(next.bottom() <= whole.bottom(), "{language}, page {page}");
            let drawn = match kind {
                Page::Theme => Some("welcome-light"),
                Page::Tour(..) => Some("welcome-studio"),
                Page::Channels => None,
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
