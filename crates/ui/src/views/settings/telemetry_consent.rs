//! The telemetry sections of the Privacy page (ADR-0219, ADR-0265): the
//! user's consent to crash and error reports (ADR-0367), the one to
//! performance statistics (ADR-0368) and the one to usage statistics
//! (ADR-0369). Each is a [`Question`] of its own, kept by the store the
//! composition root wired for it. The first steps ask them together, and
//! nothing is sent before a yes (ADR-0377).
//!
//! Each switch shows the consent read when the run started, then each
//! answer given; a change is saved on the background executor, and a save
//! that fails is said in a notification and the switch goes back.

use crate::views::settings::page::{row, section_title, settings_panel};
use std::sync::Arc;
use std::time::Duration;

use gpui::{div, prelude::*, App, Context, Div, Global, Role, Toggled};
use openrecord_application::ports::telemetry_consent::{TelemetryConsent, TelemetryConsentStore};
use openrecord_application::services::updates::{recording_in_flight, stream_in_flight};

use super::statistics_choices::{Summary, PRIVACY_PAGE};
use super::SettingsView;
use crate::components::{toggle, SWITCH_RADIUS};
use crate::locale::{self, fill, text, Key};
use crate::native::notifications::{self, Notification, NotificationTone};
use crate::services::UiServices;
use crate::theme::Palette;

/// What the user is asked to allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::views) enum Question {
    /// Crash and error reports.
    Reports,
    /// Performance statistics.
    Statistics,
    /// Usage statistics.
    Usage,
}

impl Question {
    /// All of them, in the order of the page.
    pub(super) const ALL: [Self; 3] = [Self::Reports, Self::Statistics, Self::Usage];

    /// Its title, its switch, what it does, and what is said when an
    /// answer is not saved.
    fn keys(self) -> [Key; 4] {
        match self {
            Self::Reports => [
                Key::PrivacyTelemetry,
                Key::PrivacyTelemetryConsent,
                Key::WelcomeAskReports,
                Key::PrivacyTelemetryNotSaved,
            ],
            Self::Statistics => [
                Key::PrivacyStatistics,
                Key::PrivacyStatisticsConsent,
                Key::WelcomeAskStatistics,
                Key::PrivacyStatisticsNotSaved,
            ],
            Self::Usage => [
                Key::PrivacyUsage,
                Key::PrivacyUsageConsent,
                Key::WelcomeAskUsage,
                Key::PrivacyStatisticsNotSaved,
            ],
        }
    }

    /// The identifiers of its switch and of the switch's focus.
    fn ids(self) -> [&'static str; 2] {
        match self {
            Self::Reports => ["telemetry-consent", "telemetry-consent-switch"],
            Self::Statistics => ["statistics-consent", "statistics-consent-switch"],
            Self::Usage => ["usage-consent", "usage-consent-switch"],
        }
    }

    /// The answer kept when the run started, and where one is kept.
    fn wired(self, services: &UiServices) -> (TelemetryConsent, &Arc<dyn TelemetryConsentStore>) {
        let startup = &services.startup;
        match self {
            Self::Reports => (startup.consent, &startup.consent_store),
            Self::Statistics => (startup.statistics, &startup.statistics_store),
            Self::Usage => (startup.usage, &startup.usage_store),
        }
    }
}

/// The consents the switches show, once the user answered in this run.
#[derive(Debug, Clone, Copy, Default)]
struct Answered {
    reports: Option<TelemetryConsent>,
    statistics: Option<TelemetryConsent>,
    usage: Option<TelemetryConsent>,
}

impl Global for Answered {}

impl Answered {
    fn to(&mut self, question: Question) -> &mut Option<TelemetryConsent> {
        match question {
            Question::Reports => &mut self.reports,
            Question::Statistics => &mut self.statistics,
            Question::Usage => &mut self.usage,
        }
    }
}

/// The answer to `question` from now on.
fn answer(question: Question, consent: TelemetryConsent, cx: &mut App) {
    *cx.default_global::<Answered>().to(question) = Some(consent);
}

/// The consent to show: the last answer of this run, or the one kept
/// when it started; off without services.
fn shown(question: Question, cx: &App) -> TelemetryConsent {
    let answered = cx
        .try_global::<Answered>()
        .and_then(|answered| *{ *answered }.to(question));
    answered.unwrap_or_else(|| {
        cx.try_global::<UiServices>()
            .map_or(TelemetryConsent::Off, |services| question.wired(services).0)
    })
}

/// Outputs still run although the user stopped the sending: the app stays
/// open until they end.
#[derive(Debug, Clone, Copy, Default)]
struct Finishing(bool);

impl Global for Finishing {}

/// How often the outputs are looked at while they finish.
const FINISH_POLL: Duration = Duration::from_secs(1);

/// Whether this version stays closed because one of the three is not
/// allowed (ADR-0380). Read from the answers each time, so that nothing
/// that opens a page can go past it.
pub(in crate::views) fn access_closed(cx: &App) -> bool {
    needs_telemetry(cx)
        && Question::ALL
            .into_iter()
            .any(|question| !shown(question, cx).may_send())
        && !cx.try_global::<Finishing>().is_some_and(|open| open.0)
}

/// Whether this version opens only while the three are allowed.
pub(in crate::views) fn needs_telemetry(cx: &App) -> bool {
    cx.try_global::<UiServices>()
        .is_some_and(|services| services.startup.needs_telemetry)
}

/// Keep the app open while a recording or a stream runs, so that it can be
/// stopped, then let [`access_closed`] say.
fn finish_outputs(cx: &mut App) {
    if cx
        .try_global::<Finishing>()
        .is_some_and(|finishing| finishing.0)
    {
        return;
    }
    let Some(services) = cx.try_global::<UiServices>() else {
        return;
    };
    let recorder = services.every_recorder(&services.recorder);
    let live = Arc::clone(&services.live);
    cx.set_global(Finishing(true));
    cx.spawn(async move |cx| {
        loop {
            let (recorder, live) = (Arc::clone(&recorder), Arc::clone(&live));
            let runs = cx
                .background_executor()
                .spawn(async move {
                    recording_in_flight(&recorder.status()) || stream_in_flight(&live.status())
                })
                .await;
            if !runs {
                break;
            }
            cx.background_executor().timer(FINISH_POLL).await;
        }
        cx.update(|cx| {
            cx.set_global(Finishing(false));
            cx.refresh_windows();
        });
    })
    .detach();
}

impl SettingsView {
    /// The one answer the first steps ask, kept for each question.
    pub(in crate::views) fn answer_all_telemetry(
        &mut self,
        next: TelemetryConsent,
        cx: &mut Context<'_, Self>,
    ) {
        for question in Question::ALL {
            self.answer_telemetry(question, next, cx);
        }
    }

    /// Show the answer `next` to `question` at once, and save it on the background
    /// executor. When it is not saved the switch goes back to the consent
    /// the store keeps.
    pub(in crate::views) fn answer_telemetry(
        &mut self,
        question: Question,
        next: TelemetryConsent,
        cx: &mut Context<'_, Self>,
    ) {
        if needs_telemetry(cx) && !next.may_send() && !access_closed(cx) {
            finish_outputs(cx);
        }
        answer(question, next, cx);
        cx.refresh_windows();
        if question == Question::Statistics {
            // A no deletes it.
            self.summary = Summary::Hidden;
        }
        cx.notify();
        let Some(store) = cx
            .try_global::<UiServices>()
            .map(|services| Arc::clone(question.wired(services).1))
        else {
            return;
        };
        let save = match question {
            Question::Reports => self.consent_saves.begin(),
            Question::Statistics => self.statistics_saves.begin(),
            Question::Usage => self.usage_saves.begin(),
        };
        cx.spawn(async move |this, cx| {
            let ordered = save.clone();
            let saved = cx
                .background_executor()
                .spawn(async move {
                    ordered.run(|| {
                        store
                            .save_consent(next)
                            .map_err(|error| (error, store.consent().unwrap_or_default()))
                    })
                })
                .await;
            let _ = this.update(cx, |_, cx| {
                if !save.is_newest() {
                    return;
                }
                if let Some(Err((error, kept))) = saved {
                    answer(question, kept, cx);
                    cx.refresh_windows();
                    let [.., not_saved] = question.keys();
                    let reason = error.to_string();
                    let said = fill(not_saved, locale::language(cx), &[("reason", &reason)]);
                    notifications::post(
                        Notification::new(NotificationTone::Failure, said).with_details(reason),
                        cx,
                    );
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The three switches, and the page of the site that says the rest.
    pub(super) fn telemetry_panel(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let language = locale::language(cx);
        let mut panel = settings_panel(palette).child(section_title(
            text(Key::PrivacySending, language),
            None,
            palette,
        ));
        for question in Question::ALL {
            panel = panel.children(self.telemetry_rows(question, palette, cx));
        }
        let needed = needs_telemetry(cx).then(|| {
            let needed = text(Key::WelcomeAskNeededChange, language);
            div()
                .id("privacy-needed")
                .role(Role::Label)
                .aria_label(needed)
                .text_color(palette.text_muted)
                .child(needed)
        });
        let more = self.quiet_button(
            "privacy-more",
            Key::PrivacyMore,
            |_, cx| cx.open_url(PRIVACY_PAGE),
            palette,
            cx,
        );
        panel.children(needed).child(div().flex().child(more))
    }

    /// The switch of `question` and what it sends, with the choices under it.
    fn telemetry_rows(
        &mut self,
        question: Question,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<Div> {
        let language = locale::language(cx);
        let [title, consent, sends, _] = question.keys();
        let [switch_id, focus_id] = question.ids();
        let on = shown(question, cx) == TelemetryConsent::On;
        let focus = self.focus.get(focus_id, 0, cx);
        let switch = self
            .focusable(
                toggle(switch_id, on, palette)
                    .role(Role::Switch)
                    .aria_label(text(consent, language))
                    .aria_toggled(if on { Toggled::True } else { Toggled::False }),
                &focus,
                SWITCH_RADIUS,
                palette,
            )
            .on_click(cx.listener(move |view, _, _, cx| {
                let next = if on {
                    TelemetryConsent::Off
                } else {
                    TelemetryConsent::On
                };
                view.answer_telemetry(question, next, cx);
            }));
        let mut rows = vec![row(
            text(title, language),
            text(sends, language),
            Some(switch.into_any_element()),
            palette,
        )];
        if question == Question::Statistics && on {
            rows.push(self.statistics_choices(palette, cx));
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use gpui::{px, size, Entity, TestAppContext, VisualTestContext, WeakEntity, Window};
    use openrecord_application::errors::ApplicationError;

    use super::super::SettingsCategory;
    use super::*;
    use crate::theme::{Appearance, ThemeSettings};

    #[test]
    fn the_switch_shows_the_kept_consent_then_the_last_answer() {
        let app = TestAppContext::single();
        app.update(|cx| {
            for question in Question::ALL {
                assert_eq!(shown(question, cx), TelemetryConsent::Off);
            }
            let mut services = UiServices::in_memory();
            services.startup.consent = TelemetryConsent::On;
            cx.set_global(services);
            assert_eq!(shown(Question::Reports, cx), TelemetryConsent::On);
            assert_eq!(shown(Question::Statistics, cx), TelemetryConsent::Off);
            answer(Question::Reports, TelemetryConsent::Off, cx);
            answer(Question::Statistics, TelemetryConsent::On, cx);
            assert_eq!(shown(Question::Reports, cx), TelemetryConsent::Off);
            assert_eq!(shown(Question::Statistics, cx), TelemetryConsent::On);
        });
    }

    /// A consent store that refuses every save.
    struct Refusing;

    impl TelemetryConsentStore for Refusing {
        fn consent(&self) -> Result<TelemetryConsent, ApplicationError> {
            Ok(TelemetryConsent::Off)
        }

        fn save_consent(&self, _consent: TelemetryConsent) -> Result<(), ApplicationError> {
            Err(ApplicationError::Adapter("the disk is full".into()))
        }
    }

    /// The Privacy page in a headless window over `services`, with the
    /// switch of `question` pressed once from the keyboard.
    fn press_the_switch(question: Question, services: UiServices) -> VisualTestContext {
        let mut app = TestAppContext::single();
        app.set_global(services);
        app.set_global(Appearance {
            settings: ThemeSettings::default(),
        });
        let window = app.open_window(size(px(960.0), px(600.0)), |_, cx| {
            let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
            view.select(SettingsCategory::Privacy, cx);
            view
        });
        let view: Entity<SettingsView> = window.root(&mut app).expect("the root is the view");
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        let switch = view.update(&mut cx, |view, cx| view.focus.get(question.ids()[1], 0, cx));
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
        cx
    }

    #[test]
    fn each_switch_of_the_privacy_page_saves_its_own_consent() {
        let all = Question::ALL;
        for pressed in all {
            let services = UiServices::in_memory();
            let stores = all.map(|question| Arc::clone(question.wired(&services).1));
            let mut cx = press_the_switch(pressed, services);
            for (question, store) in all.into_iter().zip(stores) {
                let expected = if question == pressed {
                    TelemetryConsent::On
                } else {
                    TelemetryConsent::Off
                };
                assert_eq!(store.consent().unwrap(), expected);
                assert_eq!(cx.update(|_, cx| shown(question, cx)), expected);
            }
        }
    }

    #[test]
    fn a_consent_that_cannot_be_saved_goes_back_to_off() {
        for question in Question::ALL {
            let mut services = UiServices::in_memory();
            services.startup.consent_store = Arc::new(Refusing);
            services.startup.statistics_store = Arc::new(Refusing);
            services.startup.usage_store = Arc::new(Refusing);
            let mut cx = press_the_switch(question, services);
            let after = cx.update(|_, cx| shown(question, cx));
            assert_eq!(after, TelemetryConsent::Off);
        }
    }
}
