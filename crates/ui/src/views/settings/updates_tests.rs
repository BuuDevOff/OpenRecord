//! The Updates page in a headless window (ADR-0036): Check now asks the
//! release feed, which is a fake, and the switch saves the check at
//! startup through the preferences port. No test opens a connection.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use gpui::{
    px, size, AppContext, Entity, Keystroke, TestAppContext, VisualTestContext, WeakEntity, Window,
};
use openrecord_application::errors::ApplicationError;
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::updates::{PublishedRelease, ReleaseFeed};
use openrecord_application::services::updates::{UpdateCheck, UpdatePlatform};
use openrecord_domain::version::Version;

use super::{SettingsCategory, SettingsView};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::update::{UpdateHandle, UpdateState, UpdateView};

/// A feed that lists release 1.1.0 and counts the requests.
#[derive(Default)]
struct Feed {
    calls: AtomicUsize,
}

impl ReleaseFeed for Feed {
    fn published(&self) -> Result<Vec<PublishedRelease>, ApplicationError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(vec![PublishedRelease {
            version: Version::new(1, 1, 0),
            page: "https://example.test/v1.1.0".to_owned(),
            assets: Vec::new(),
        }])
    }
}

/// The Updates page of a release build at 1.0.0 whose check at startup
/// was turned off, with the notice's view as the shell makes it.
fn page(
    feed: &Arc<Feed>,
    preferences: &Arc<InMemoryPreferencesStore>,
) -> (Entity<SettingsView>, Entity<UpdateView>, VisualTestContext) {
    let mut services = UiServices {
        preferences: Arc::clone(preferences) as Arc<dyn PreferencesStore>,
        ..UiServices::in_memory()
    };
    services.updates.check = Some(Arc::new(UpdateCheck::new(
        Arc::clone(feed) as Arc<dyn ReleaseFeed>,
        Version::new(1, 0, 0),
        UpdatePlatform::DownloadPage,
    )));
    services.updates.version = "1.0.0".to_owned();
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let update = app.new(UpdateView::new);
    app.set_global(UpdateHandle(update.clone()));
    let window = app.open_window(size(px(960.0), px(600.0)), |_, cx| {
        let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
        view.select(SettingsCategory::Updates, cx);
        view
    });
    let view = window.root(&mut app).expect("the root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    (view, update, cx)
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
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
}

#[test]
fn check_now_asks_once_and_the_switch_saves_the_check_at_startup() {
    let feed = Arc::new(Feed::default());
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    preferences
        .save_checks_for_updates(false)
        .expect("in memory");
    let (view, update, mut cx) = page(&feed, &preferences);
    assert_eq!(
        feed.calls.load(Ordering::SeqCst),
        0,
        "turned off at startup"
    );

    press(&view, &mut cx, "updates-check");
    assert_eq!(feed.calls.load(Ordering::SeqCst), 1, "Check now asks once");
    let state = update.read_with(&cx, |update, _| update.state().clone());
    assert!(
        matches!(&state, UpdateState::Available(found) if found.version == Version::new(1, 1, 0)),
        "{state:?}"
    );

    press(&view, &mut cx, "updates-switch");
    assert!(
        preferences.checks_for_updates().expect("readable"),
        "the switch turned the check at startup back on"
    );
    view.read_with(&cx, |view, _| assert_eq!(view.updates.error, None));
}
