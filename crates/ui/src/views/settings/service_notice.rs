//! The line under a Settings page's title that says which service this
//! build lacks (ADR-0208): a page whose settings depend on a service the
//! composition root did not wire says so first, in one line, before any
//! control or fact.
//!
//! The line is the port's own reason where the port gives one (the
//! recorder, Go Live, the recovery report and the audio engine each say
//! why in one sentence for the user), or a catalog sentence otherwise.
//! Pages that already said it in one line under their title keep their
//! line: Accounts (sign-in is not built) and Destinations (where the
//! destinations are kept), Instant Delay (no controller runs the delay
//! yet) and Plugins (no plugin catalog). The other pages, Appearance, Video, Virtual camera,
//! Hotkeys, Advanced and Privacy, work with what any build has, or say
//! in their own section what a missing probe leaves out.

use gpui::App;
use openrecord_application::ports::live::LiveStatus;
use openrecord_application::ports::recorder::RecorderStatus;
use openrecord_application::ports::startup_recovery::RecoveryStatus;

use super::updates::NEVER_CHECKS;
use super::{service_status, SettingsCategory};
use crate::locale::{text, Key, Language, Reason};
use crate::services::UiServices;

/// The services a page may depend on that this build lacks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Lacks {
    /// The views were started without services at all.
    pub services: bool,
    /// No update check is wired.
    pub update_check: bool,
    /// Why nothing can be recorded, if it cannot.
    pub recorder: Option<String>,
    /// Why nothing can be streamed, if it cannot.
    pub live: Option<String>,
    /// Why interrupted recordings cannot be looked for, if they cannot.
    pub recovery: Option<String>,
    /// Why the audio routing cannot be read, if it cannot.
    pub audio: Option<String>,
}

impl Lacks {
    /// What the services in `cx` lack. The statuses read here are cheap
    /// and never touch the disk; the recorder and Go Live lack nothing
    /// until their first status is known ([`service_status`]).
    pub(super) fn of(cx: &App) -> Self {
        let Some(services) = cx.try_global::<UiServices>() else {
            return Self {
                services: true,
                ..Self::default()
            };
        };
        Self {
            services: false,
            update_check: services.updates.check.is_none(),
            recorder: match service_status::recorder(cx) {
                Some(RecorderStatus::Unavailable { reason }) => Some(reason),
                _ => None,
            },
            live: match service_status::live(cx) {
                Some(LiveStatus::Unavailable { reason }) => Some(reason),
                _ => None,
            },
            recovery: match services.recovery.status() {
                RecoveryStatus::Unavailable { reason } => Some(reason),
                _ => None,
            },
            audio: services
                .audio
                .routing
                .is_none()
                .then(|| services.audio.unavailable.clone()),
        }
    }
}

/// What the page of `category` says under its title about a service
/// `lacks` names, in `language`, or `None` when it depends on none of
/// them.
pub(super) fn notice(
    category: SettingsCategory,
    lacks: &Lacks,
    language: Language,
) -> Option<String> {
    use SettingsCategory as C;
    if lacks.services {
        return match category {
            // Drawn from the appearance and the binding tables alone.
            C::Appearance | C::Hotkeys => None,
            _ => Some(text(Key::StatusNotWired, language).to_owned()),
        };
    }
    let said = |reason: &Option<String>| {
        let reason = reason.clone()?;
        Some(Reason::from(reason).said_in(language))
    };
    match category {
        C::General | C::Updates => lacks
            .update_check
            .then(|| text(NEVER_CHECKS, language).to_owned()),
        C::Output => said(&lacks.recorder).or_else(|| said(&lacks.live)),
        C::Recording => said(&lacks.recorder),
        C::Recovery => said(&lacks.recovery),
        C::Audio => said(&lacks.audio),
        C::Appearance
        | C::Accounts
        | C::Destinations
        | C::InstantDelay
        | C::Video
        | C::VirtualCamera
        | C::Hotkeys
        | C::Automation
        | C::Plugins
        | C::Advanced
        | C::Privacy => None,
    }
}

/// [`notice`] for the services in `cx`.
pub(super) fn current(category: SettingsCategory, cx: &App) -> Option<String> {
    notice(category, &Lacks::of(cx), crate::locale::language(cx))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_wired() -> Lacks {
        Lacks::default()
    }

    fn none_wired() -> Lacks {
        Lacks {
            services: false,
            update_check: true,
            recorder: Some("Recording is not available in this build.".to_owned()),
            live: Some("Streaming is not available in this build.".to_owned()),
            recovery: Some("Recovery is not available in this build.".to_owned()),
            audio: Some("Audio is not available in this build.".to_owned()),
        }
    }

    #[test]
    fn a_build_with_every_service_says_nothing() {
        for category in SettingsCategory::ALL {
            for language in Language::ALL {
                assert_eq!(notice(category, &all_wired(), language), None);
            }
        }
    }

    #[test]
    fn each_page_names_the_service_it_depends_on() {
        let lacks = none_wired();
        let en = Language::English;
        let said = |category| notice(category, &lacks, en);
        assert_eq!(
            said(SettingsCategory::General).as_deref(),
            Some(text(NEVER_CHECKS, en))
        );
        assert_eq!(
            said(SettingsCategory::Updates),
            said(SettingsCategory::General)
        );
        assert_eq!(said(SettingsCategory::Output), lacks.recorder);
        assert_eq!(said(SettingsCategory::Recording), lacks.recorder);
        assert_eq!(said(SettingsCategory::Recovery), lacks.recovery);
        assert_eq!(said(SettingsCategory::Audio), lacks.audio);
        for category in [
            SettingsCategory::Appearance,
            SettingsCategory::Accounts,
            SettingsCategory::Destinations,
            SettingsCategory::InstantDelay,
            SettingsCategory::Video,
            SettingsCategory::VirtualCamera,
            SettingsCategory::Hotkeys,
            SettingsCategory::Advanced,
            SettingsCategory::Privacy,
        ] {
            assert_eq!(said(category), None, "{category:?}");
        }
    }

    #[test]
    fn output_names_streaming_when_only_streaming_is_missing() {
        let lacks = Lacks {
            live: Some("Streaming is not available in this build.".to_owned()),
            ..Lacks::default()
        };
        assert_eq!(
            notice(SettingsCategory::Output, &lacks, Language::English),
            lacks.live
        );
        assert_eq!(
            notice(SettingsCategory::Recording, &lacks, Language::English),
            None
        );
    }

    #[test]
    fn no_services_at_all_is_said_on_every_page_that_reads_one() {
        let lacks = Lacks {
            services: true,
            ..Lacks::default()
        };
        for language in Language::ALL {
            for category in SettingsCategory::ALL {
                let said = notice(category, &lacks, language);
                match category {
                    SettingsCategory::Appearance | SettingsCategory::Hotkeys => {
                        assert_eq!(said, None);
                    }
                    _ => assert_eq!(said.as_deref(), Some(text(Key::StatusNotWired, language))),
                }
            }
        }
    }

    #[test]
    fn pages_draw_the_line_under_their_title_in_a_headless_window() {
        use gpui::{px, size, TestAppContext, VisualTestContext, WeakEntity, Window};

        use crate::theme::{Appearance, ThemeSettings};
        use crate::views::settings::SettingsView;

        let mut app = TestAppContext::single();
        app.set_global(UiServices::in_memory());
        app.set_global(Appearance {
            settings: ThemeSettings::default(),
        });
        let window = app.open_window(size(px(960.0), px(600.0)), |_, cx| {
            SettingsView::new(WeakEntity::new_invalid(), cx)
        });
        let view = window.root(&mut app).expect("the root is the view");
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        for category in SettingsCategory::ALL {
            view.update(&mut cx, |view, cx| view.select(category, cx));
            cx.run_until_parked();
            cx.update(Window::simulate_next_frame);
            cx.run_until_parked();
            let said = cx.debug_bounds("service-notice").is_some();
            // The in-memory services lack the update check, the recorder,
            // Go Live, the recovery report and the audio engine.
            let expected = matches!(
                category,
                SettingsCategory::General
                    | SettingsCategory::Output
                    | SettingsCategory::Recording
                    | SettingsCategory::Recovery
                    | SettingsCategory::Audio
                    | SettingsCategory::Updates
            );
            assert_eq!(said, expected, "{category:?}");
        }
    }

    #[test]
    fn the_in_memory_services_lack_the_update_check_recorder_and_audio() {
        let app = gpui::TestAppContext::single();
        app.update(|cx| {
            assert!(Lacks::of(cx).services);
            cx.set_global(UiServices::in_memory());
            super::service_status::answer(cx);
            let lacks = Lacks::of(cx);
            assert!(!lacks.services);
            assert!(lacks.update_check);
            for reason in [&lacks.recorder, &lacks.live, &lacks.recovery, &lacks.audio] {
                let reason = reason.as_deref().expect("missing in memory");
                assert!(reason.ends_with("in this build."), "{reason}");
            }
        });
    }
}
