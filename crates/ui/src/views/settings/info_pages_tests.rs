//! Tests of the General, Advanced and Privacy pages: what each
//! saves, and the pages drawn in a headless GPUI window.

use std::sync::Arc;

use gpui::{px, size, Entity, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::preferences::PreferencesStore;

use super::*;
use crate::theme::{Appearance, ThemeSettings};

/// A Settings view on `category` in a headless window, with `services`.
fn settings(
    services: UiServices,
    category: SettingsCategory,
) -> (Entity<SettingsView>, VisualTestContext) {
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(960.0), px(600.0)), |_, cx| {
        let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
        view.select(category, cx);
        view
    });
    let view = window.root(&mut app).expect("the root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    (view, cx)
}

#[test]
fn the_three_pages_draw_with_the_in_memory_services() {
    for category in [
        SettingsCategory::General,
        SettingsCategory::Advanced,
        SettingsCategory::Privacy,
    ] {
        let (view, cx) = settings(UiServices::in_memory(), category);
        view.read_with(&cx, |view, _| assert_eq!(view.category(), category));
    }
}

/// A release feed that lists nothing; the test never checks.
struct NoReleases;

impl openrecord_application::ports::updates::ReleaseFeed for NoReleases {
    fn published(
        &self,
    ) -> Result<
        Vec<openrecord_application::ports::updates::PublishedRelease>,
        openrecord_application::errors::ApplicationError,
    > {
        Ok(Vec::new())
    }
}

#[test]
fn the_general_page_switch_saves_the_update_check_at_startup() {
    use openrecord_application::services::updates::{UpdateCheck, UpdatePlatform};
    use openrecord_domain::version::Version;

    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let mut services = UiServices {
        preferences: Arc::clone(&preferences) as Arc<dyn PreferencesStore>,
        ..UiServices::in_memory()
    };
    services.updates.check = Some(Arc::new(UpdateCheck::new(
        Arc::new(NoReleases),
        Version::new(1, 0, 0),
        UpdatePlatform::DownloadPage,
    )));
    let (view, mut cx) = settings(services, SettingsCategory::General);
    assert!(preferences.checks_for_updates().expect("readable"));
    let switch = view.update(&mut cx, |view, cx| view.focus.get("updates-switch", 0, cx));
    cx.update(|window, cx| window.focus(&switch, cx));
    cx.run_until_parked();
    // A key down and up on a focused element is a click.
    let keystroke = gpui::Keystroke::parse("space").expect("a key name");
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
    assert!(!preferences.checks_for_updates().expect("readable"));
    view.read_with(&cx, |view, _| {
        assert_eq!(view.updates.error, None);
        assert_eq!(view.category(), SettingsCategory::General);
    });
}

#[test]
fn the_general_page_switch_turns_system_notifications_off_and_saves_it() {
    use crate::native::notifications::Notifications;

    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let services = UiServices {
        preferences: Arc::clone(&preferences) as Arc<dyn PreferencesStore>,
        ..UiServices::in_memory()
    };
    let (view, mut cx) = settings(services, SettingsCategory::General);
    // The window's notifications, as the shell makes them.
    let notifications = cx.update(|_, cx| cx.new(Notifications::from_services));
    cx.update(Window::simulate_next_frame);
    assert!(preferences.system_notifications().expect("readable"));
    let switch = view.update(&mut cx, |view, cx| {
        view.focus.get("system-notices-switch", 0, cx)
    });
    cx.update(|window, cx| window.focus(&switch, cx));
    cx.run_until_parked();
    let keystroke = gpui::Keystroke::parse("space").expect("a key name");
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
    assert!(!preferences.system_notifications().expect("readable"));
    // The in-memory services have no notifier: off, and not available.
    assert_eq!(
        notifications.read_with(&cx, |n, _| n.system_notices()),
        (false, false)
    );
    let unseen = notifications.read_with(&cx, |n, _| n.centre().unseen());
    assert_eq!(unseen, 0, "saved: nothing to say");
}
