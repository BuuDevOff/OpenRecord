//! The notifications of running plugins (ADR-0256): the window's
//! notifications take the plugin catalog's events every
//! [`INBOX_PERIOD`], whichever tab is shown, and show each one: a plugin
//! that stopped unexpectedly and starts again, one turned off after too
//! many stops, one that could not start at launch, and what a plugin with
//! the notify permission asks to show, under its name.
//!
//! Taking the events touches nothing but a queue in memory. Plugin
//! events are not told outside the window: their text comes from the
//! plugin. Nothing here logs what an event says. [`notification`] and
//! [`why_text`] are pure.

use std::sync::Arc;

use gpui::{Context, Task};
use openrecord_application::ports::plugin_host::PluginHostError;
use openrecord_application::services::plugin_catalog::{
    PluginCatalog, PluginEvent, PluginEventKind,
};

use super::notifications::{Notification, NotificationTone, Notifications, INBOX_PERIOD};
use crate::locale::{self, fill, text, Key, Language};

/// Why the host refused, in `language`: a clause said after a colon,
/// ending with a full stop.
pub(crate) fn why_text(error: PluginHostError, language: Language) -> &'static str {
    let key = match error {
        PluginHostError::Unsigned => Key::PluginsWhyUnsigned,
        PluginHostError::Revoked => Key::PluginsWhyRevoked,
        PluginHostError::NewerFormat => Key::PluginsWhyNewerFormat,
        PluginHostError::Untrusted => Key::PluginsWhyUntrusted,
        PluginHostError::Damaged => Key::PluginsWhyDamaged,
        PluginHostError::Invalid => Key::PluginsWhyInvalid,
        PluginHostError::Incompatible => Key::PluginsWhyIncompatible,
        PluginHostError::WrongSystem => Key::PluginsWhyWrongSystem,
        PluginHostError::NotGranted => Key::PluginsWhyNotGranted,
        PluginHostError::NotInstalled => Key::PluginsWhyNotInstalled,
        PluginHostError::Storage => Key::PluginsWhyStorage,
        PluginHostError::NoScriptHost => Key::PluginsWhyNoScriptHost,
    };
    text(key, language)
}

/// The window's notification of `event`, in `language`.
pub(crate) fn notification(event: &PluginEvent, language: Language) -> Notification {
    let name = [("name", event.name.as_str())];
    match &event.kind {
        PluginEventKind::Stopped { reason, .. } => Notification::new(
            NotificationTone::Warning,
            fill(Key::PluginsNoticeStopped, language, &name),
        )
        .with_body(match reason {
            Some(reason) => fill(
                Key::PluginsNoticeStoppedWhy,
                language,
                &[("reason", reason)],
            ),
            None => text(Key::PluginsNoticeStoppedBody, language).into(),
        }),
        PluginEventKind::TurnedOff { reason } => Notification::new(
            NotificationTone::Failure,
            fill(Key::PluginsNoticeTurnedOff, language, &name),
        )
        .with_body(match reason {
            Some(reason) => fill(
                Key::PluginsNoticeTurnedOffWhy,
                language,
                &[("reason", reason)],
            ),
            None => text(Key::PluginsNoticeTurnedOffBody, language).into(),
        }),
        PluginEventKind::NotStarted(error) => Notification::new(
            NotificationTone::Failure,
            fill(Key::PluginsNoticeNotStarted, language, &name),
        )
        .with_body(fill(
            Key::PluginsNoticeNotStartedBody,
            language,
            &[("reason", why_text(*error, language))],
        )),
        PluginEventKind::Said(said) => {
            Notification::new(NotificationTone::Info, event.name.clone()).with_body(said.clone())
        }
        PluginEventKind::PlayingNotTold => Notification::new(
            NotificationTone::Info,
            fill(Key::NoticePlayingNotTold, language, &name),
        )
        .with_body(text(Key::NoticePlayingNotToldBody, language)),
    }
}

/// Show the events of `catalog`'s running plugins in `cx`'s
/// notifications, until they are dropped.
pub(crate) fn watch(catalog: Arc<PluginCatalog>, cx: &mut Context<'_, Notifications>) -> Task<()> {
    cx.spawn(async move |this, cx| loop {
        cx.background_executor().timer(INBOX_PERIOD).await;
        let events = catalog.events().take();
        if events.is_empty() {
            continue;
        }
        let alive = this.update(cx, |notifications, cx| {
            let language = locale::language(cx);
            for event in &events {
                notifications.add(notification(event, language), cx);
            }
        });
        if alive.is_err() {
            break;
        }
    })
}

#[cfg(test)]
mod tests {
    use gpui::{div, prelude::*, px, size, Entity, TestAppContext, VisualTestContext, Window};
    use openrecord_application::stand_ins::InMemoryPluginHost;
    use openrecord_domain::plugin::{PluginId, PluginVersion};

    use super::*;
    use crate::services::UiServices;

    /// A window holding the notifications as the shell builds them.
    struct Host {
        notifications: Entity<Notifications>,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
            div().size_full().child(self.notifications.clone())
        }
    }

    #[test]
    fn the_window_shows_the_events_of_the_catalog_of_the_services() {
        let catalog = Arc::new(PluginCatalog::new(
            Arc::new(InMemoryPluginHost::default()),
            PluginVersion::new(0, 1, 0),
        ));
        let mut app = TestAppContext::single();
        app.set_global(UiServices {
            plugins: Some(Arc::clone(&catalog)),
            ..UiServices::in_memory()
        });
        let window = app.open_window(size(px(1280.0), px(800.0)), |_, cx| Host {
            notifications: cx.new(Notifications::from_services),
        });
        let host = window.root(&mut app).unwrap();
        let cx = VisualTestContext::from_window(window.into(), &app);
        let notifications = host.read_with(&cx, |host, _| host.notifications.clone());
        catalog.events().push(event(PluginEventKind::Stopped {
            faults: 1,
            reason: None,
        }));
        catalog
            .events()
            .push(event(PluginEventKind::TurnedOff { reason: None }));
        cx.executor().advance_clock(INBOX_PERIOD * 2);
        cx.run_until_parked();
        let titles: Vec<String> = notifications.read_with(&cx, |notifications, _| {
            notifications
                .centre()
                .all()
                .map(|posted| posted.notification.title.to_string())
                .collect()
        });
        // Newest first.
        assert_eq!(
            titles,
            ["Notes was turned off", "Notes stopped unexpectedly"]
        );
        assert_eq!(catalog.events().take(), vec![]);
    }

    fn event(kind: PluginEventKind) -> PluginEvent {
        PluginEvent {
            plugin: PluginId::parse("org.example.notes").unwrap(),
            name: "Notes".into(),
            kind,
        }
    }

    #[test]
    fn each_event_names_the_plugin_in_each_language() {
        let kinds = [
            PluginEventKind::Stopped {
                faults: 1,
                reason: None,
            },
            PluginEventKind::TurnedOff { reason: None },
            PluginEventKind::NotStarted(PluginHostError::Damaged),
            PluginEventKind::Said("Ready".into()),
            PluginEventKind::PlayingNotTold,
        ];
        for language in Language::ALL {
            for kind in &kinds {
                let shown = notification(&event(kind.clone()), language);
                assert!(shown.title.contains("Notes"), "{}", shown.title);
                assert!(shown.body.is_some());
                assert_eq!(shown.outside, None);
            }
        }
        let stopped = notification(&event(kinds[0].clone()), Language::English);
        assert_eq!(stopped.title.as_ref(), "Notes stopped unexpectedly");
        assert_eq!(stopped.tone, NotificationTone::Warning);
        let off = notification(&event(kinds[1].clone()), Language::French);
        assert_eq!(off.title.as_ref(), "Notes a été désactivée");
        assert_eq!(off.tone, NotificationTone::Failure);
        let not_started = notification(&event(kinds[2].clone()), Language::English);
        assert_eq!(
            not_started.body.as_ref().map(AsRef::as_ref),
            Some("It was turned off: its files were changed since it was installed.")
        );
        let said = notification(&event(kinds[3].clone()), Language::English);
        assert_eq!(said.title.as_ref(), "Notes");
        assert_eq!(said.body.as_ref().map(AsRef::as_ref), Some("Ready"));
        assert_eq!(said.tone, NotificationTone::Info);
    }

    #[test]
    fn a_plugin_that_said_why_it_stopped_is_quoted() {
        let why = "main.js:12: x is not defined";
        let kinds = [
            PluginEventKind::Stopped {
                faults: 1,
                reason: Some(why.into()),
            },
            PluginEventKind::TurnedOff {
                reason: Some(why.into()),
            },
        ];
        for language in Language::ALL {
            for kind in &kinds {
                let body = notification(&event(kind.clone()), language).body.unwrap();
                assert!(body.contains(why), "{body}");
            }
        }
    }

    #[test]
    fn every_refusal_has_its_reason() {
        let every = [
            PluginHostError::Unsigned,
            PluginHostError::Revoked,
            PluginHostError::NewerFormat,
            PluginHostError::Untrusted,
            PluginHostError::Damaged,
            PluginHostError::Invalid,
            PluginHostError::Incompatible,
            PluginHostError::WrongSystem,
            PluginHostError::NotGranted,
            PluginHostError::NotInstalled,
            PluginHostError::Storage,
            PluginHostError::NoScriptHost,
        ];
        for language in Language::ALL {
            let said: Vec<&str> = every.iter().map(|e| why_text(*e, language)).collect();
            for (at, reason) in said.iter().enumerate() {
                assert!(reason.ends_with('.'), "{reason}");
                assert!(!said[..at].contains(reason), "{reason} said twice");
            }
        }
    }
}
