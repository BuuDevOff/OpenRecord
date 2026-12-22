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
    /// The Telemetry section: the consent switch and what it does.
    pub(super) fn telemetry_section(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let on = shown(cx) == TelemetryConsent::On;
        let focus = self.focus.get("telemetry-consent-switch", 0, cx);
        let store = cx
            .try_global::<UiServices>()
            .map(|services| Arc::clone(&services.startup.consent_store));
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
            .on_click(cx.listener(move |_, _, _, cx| {
                let before = shown(cx);
                let next = if on {
                    TelemetryConsent::Off
                } else {
                    TelemetryConsent::On
                };
                cx.set_global(Answered(next));
                cx.notify();
                let Some(store) = store.clone() else {
                    return;
                };
                cx.spawn(async move |this, cx| {
                    let saved = cx
                        .background_executor()
                        .spawn(async move { store.save_consent(next) })
                        .await;
                    let _ = this.update(cx, |_, cx| {
                        if let Err(error) = saved {
                            cx.set_global(Answered(before));
                            let reason = error.to_string();
                            let said = fill(
                                Key::PrivacyTelemetryNotSaved,
                                locale::language(cx),
                                &[("reason", &reason)],
                            );
                            notifications::post(
                                Notification::new(NotificationTone::Failure, said)
                                    .with_details(reason),
                                cx,
                            );
                        }
                        cx.notify();
                    });
                })
                .detach();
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
    use gpui::TestAppContext;

    use super::*;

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
}
