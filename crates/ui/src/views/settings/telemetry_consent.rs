//! The Telemetry section of the Privacy page (ADR-0219, ADR-0265): the
//! user's consent, off unless they turn it on, kept by the store the
//! composition root wired. Open Record has no telemetry endpoint, so the
//! answer sends nothing either way; the section says so.
//!
//! The switch shows the consent read when the run started, then each
//! answer given; a change is saved on the background executor, and a save
//! that fails is said in a notification and the switch goes back.

use std::sync::Arc;

use gpui::{div, prelude::*, App, Context, Div, FontWeight, Global, Role, Toggled};
use openrecord_application::ports::telemetry_consent::TelemetryConsent;

use super::SettingsView;
use crate::components::{glass_panel, section_header, toggle, SWITCH_RADIUS};
use crate::locale::{self, fill, text, Key};
use crate::native::notifications::{self, Notification, NotificationTone};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, px, spacing};

/// The consent the switch shows, once the user answered in this run.
#[derive(Debug, Clone, Copy)]
struct Answered(TelemetryConsent);

impl Global for Answered {}

/// The consent to show: the last answer of this run, or the one kept
/// when it started; off without services.
fn shown(cx: &App) -> TelemetryConsent {
    if let Some(Answered(consent)) = cx.try_global::<Answered>() {
        return *consent;
    }
    cx.try_global::<UiServices>()
        .map_or(TelemetryConsent::Off, |services| services.startup.consent)
}

impl SettingsView {
    /// Show the answer `next` at once, and save it on the background
    /// executor. When it is not saved the switch goes back to the consent
    /// the store keeps.
    pub(super) fn answer_telemetry(&mut self, next: TelemetryConsent, cx: &mut Context<'_, Self>) {
        cx.set_global(Answered(next));
        cx.notify();
        let Some(store) = cx
            .try_global::<UiServices>()
            .map(|services| Arc::clone(&services.startup.consent_store))
        else {
            return;
        };
        let save = self.consent_saves.begin();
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
                    cx.set_global(Answered(kept));
                    let reason = error.to_string();
                    let said = fill(
                        Key::PrivacyTelemetryNotSaved,
                        locale::language(cx),
                        &[("reason", &reason)],
                    );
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

    /// The Telemetry section: the consent switch and what it does.
    pub(super) fn telemetry_section(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let on = shown(cx) == TelemetryConsent::On;
        let focus = self.focus.get("telemetry-consent-switch", 0, cx);
        let switch = self
            .focusable(
                toggle("telemetry-consent", on, palette)
                    .role(Role::Switch)
                    .aria_label(text(Key::PrivacyTelemetryConsent, language))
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
                view.answer_telemetry(next, cx);
            }));
        glass_panel(palette)
            .child(section_header(
                text(Key::PrivacyTelemetry, language),
                None,
                palette,
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(spacing::L))
                    .py(px(spacing::XS))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(text(Key::PrivacyTelemetryConsent, language)),
                            )
                            .child(
                                div()
                                    .id("telemetry-consent-help")
                                    .text_size(px(font_size::CAPTION))
                                    .text_color(palette.text_faint)
                                    .child(text(Key::PrivacyTelemetryHelp, language)),
                            ),
                    )
                    .child(switch),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui::{px, size, Entity, TestAppContext, VisualTestContext, WeakEntity, Window};
    use openrecord_application::errors::ApplicationError;
    use openrecord_application::ports::telemetry_consent::{
        InMemoryTelemetryConsent, TelemetryConsentStore,
    };

    use super::super::SettingsCategory;
    use super::*;
    use crate::theme::{Appearance, ThemeSettings};

    #[test]
    fn the_switch_shows_the_kept_consent_then_the_last_answer() {
        let app = TestAppContext::single();
        app.update(|cx| {
            assert_eq!(shown(cx), TelemetryConsent::Off);
            let mut services = UiServices::in_memory();
            services.startup.consent = TelemetryConsent::On;
            cx.set_global(services);
            assert_eq!(shown(cx), TelemetryConsent::On);
            cx.set_global(Answered(TelemetryConsent::Off));
            assert_eq!(shown(cx), TelemetryConsent::Off);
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

    /// The Privacy page in a headless window over `store`, with the
    /// switch pressed once from the keyboard.
    fn press_the_switch(store: Arc<dyn TelemetryConsentStore>) -> VisualTestContext {
        let mut services = UiServices::in_memory();
        services.startup.consent_store = store;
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
        let switch = view.update(&mut cx, |view, cx| {
            view.focus.get("telemetry-consent-switch", 0, cx)
        });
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
    fn the_privacy_page_switch_saves_the_consent() {
        let store = Arc::new(InMemoryTelemetryConsent::default());
        let mut cx = press_the_switch(Arc::clone(&store) as _);
        assert_eq!(store.consent().unwrap(), TelemetryConsent::On);
        assert_eq!(cx.update(|_, cx| shown(cx)), TelemetryConsent::On);
    }

    #[test]
    fn a_consent_that_cannot_be_saved_goes_back_to_off() {
        let mut cx = press_the_switch(Arc::new(Refusing));
        assert_eq!(cx.update(|_, cx| shown(cx)), TelemetryConsent::Off);
    }
}
