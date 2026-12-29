//! The General, Advanced and Privacy pages (TASK.md 11.7).
//!
//! General holds the one startup setting a port saves, the look for a
//! newer version (the same preference as the Updates page), says what
//! else happens at startup, and holds the switch of system notifications
//! (ADR-0247). Advanced holds the capability report, the settings backup
//! the graphics card and the threads (`processing.rs`, ADR-0345) and the
//! adaptive resource policy (`adaptive.rs`, ADR-0266); no port saves a log
//! level. Privacy holds the three telemetry consents
//! (`telemetry_consent.rs`, ADR-0265), what the statistics measure
//! (`statistics_choices.rs`, ADR-0369), the crash logs and how long files
//! are kept (`upkeep/own_files.rs`, ADR-0344). What is sent and kept is
//! said in full on the site, whose page it opens.

use std::sync::Arc;

use gpui::{prelude::*, AnyElement, Context, Div, Role, Toggled};

use super::super::shell::Shell;
use super::page::{category_header, column, row, section_title, settings_panel};
use super::{SettingsCategory, SettingsView};
use crate::components::{button, toggle, ButtonKind};
use crate::locale::{self, fill, text, Key};
use crate::native::notifications::{self, Notification, NotificationTone};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::radius;
/// Corner radius of a switch, for its focus ring.
const SWITCH_RADIUS: f32 = 11.0;

impl SettingsView {
    /// The General, Advanced or Privacy page; empty for the others.
    pub(super) fn render_info_page(
        &mut self,
        category: SettingsCategory,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let language = locale::language(cx);
        // Made where it is drawn: the first header of a page build takes
        // the line about a missing service (`page::with_notice`).
        let header = || category_header(category, language, palette);
        let page = match category {
            SettingsCategory::General => return self.render_general(palette, cx),
            SettingsCategory::Advanced => column()
                .child(header())
                .child(self.system_panel(palette, cx))
                .child(self.backup_panel(palette, cx))
                .children(self.other_programs_panel(palette, cx))
                .child(self.processing_panel(palette, cx))
                .child(self.adaptive_panel(palette, cx)),
            SettingsCategory::Privacy => column()
                .child(header())
                .child(self.telemetry_panel(palette, cx))
                .children(self.own_files_sections(palette, cx)),
            _ => column(),
        };
        page.into_any_element()
    }

    /// The General page: the language, the update check at startup and the
    /// notifications.
    fn render_general(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> AnyElement {
        let category = SettingsCategory::General;
        let language = locale::language(cx);
        let services = cx.try_global::<UiServices>().cloned();
        let mut startup = settings_panel(palette).child(section_title(
            text(Key::GeneralAtStartup, language),
            None,
            palette,
        ));
        // A build that never checks says so under the page title
        // (`service_notice.rs`).
        if let Some(services) = services
            .as_ref()
            .filter(|services| services.updates.check.is_some())
        {
            startup = startup.child(self.startup_switch(services, palette, cx));
        }
        if let Some(error) = &self.updates.error {
            let error = fill(Key::UpdatesNotSaved, language, &[("reason", error)]);
            startup = startup.child(super::page::error_note(
                "general-updates-error",
                error,
                palette,
            ));
        }
        let mut page = column()
            .child(category_header(category, language, palette))
            .child(self.language_section(palette, cx))
            .child(startup);
        if let Some(services) = &services {
            page = page.child(self.notifications_section(services, palette, cx));
        }
        page = page.child(self.welcome_section(palette, cx));
        page.into_any_element()
    }

    /// The first steps, to see again (ADR-0373).
    fn welcome_section(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement {
        let language = locale::language(cx);
        let focus = self.focus.get("welcome-again", 0, cx);
        let again = self
            .focusable(
                button(
                    "welcome-again",
                    text(Key::WelcomeAgain, language),
                    ButtonKind::Secondary,
                    false,
                    palette,
                ),
                &focus,
                radius::MD,
                palette,
            )
            .debug_selector(|| "welcome-again".to_owned())
            .on_click(cx.listener(|view, _, _, cx| {
                let _ = view.shell.update(cx, Shell::show_welcome);
            }));
        settings_panel(palette)
            .child(section_title(
                text(Key::WelcomeName, language),
                None,
                palette,
            ))
            .child(row(
                text(Key::WelcomeAgainHelp, language),
                "",
                Some(again.into_any_element()),
                palette,
            ))
    }

    /// Turn the system notifications on or off at once, and save the
    /// switch on the background executor.
    pub(super) fn set_system_notices(&mut self, next: bool, cx: &mut Context<'_, Self>) {
        notifications::set_system_notices(next, cx);
        cx.notify();
        let Some(services) = cx.try_global::<UiServices>() else {
            return;
        };
        let store = Arc::clone(&services.preferences);
        let save = self.notice_saves.begin();
        cx.spawn(async move |this, cx| {
            let ordered = save.clone();
            let saved = cx
                .background_executor()
                .spawn(async move { ordered.run(|| store.save_system_notifications(next)) })
                .await;
            let _ = this.update(cx, |_, cx| {
                if !save.is_newest() {
                    return;
                }
                if let Some(Err(error)) = saved {
                    let reason = error.to_string();
                    let said = fill(
                        Key::GeneralSystemNoticesNotSaved,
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

    /// The Notifications section of the General page (ADR-0247): the
    /// switch that lets background events reach the system while the
    /// window is not in front. It acts at once on the window's
    /// notifications and is saved on the background executor; a save
    /// that fails is said in a notification.
    fn notifications_section(
        &mut self,
        services: &UiServices,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let (available, on) = notifications::system_notices(cx).unwrap_or_else(|| {
            (
                services.system_notifier.is_some(),
                services.preferences.system_notifications().unwrap_or(true),
            )
        });
        let focus = self.focus.get("system-notices-switch", 0, cx);
        let switch = self
            .focusable(
                toggle("system-notices", on, palette)
                    .role(Role::Switch)
                    .aria_label(text(Key::GeneralSystemNoticesName, language))
                    .aria_toggled(if on { Toggled::True } else { Toggled::False }),
                &focus,
                SWITCH_RADIUS,
                palette,
            )
            .on_click(cx.listener(move |view, _, _, cx| view.set_system_notices(!on, cx)));
        let help = if available {
            Key::GeneralSystemNoticesHelp
        } else {
            Key::GeneralSystemNoticesUnavailable
        };
        let refused = self.notice_permission_line(palette, cx);
        settings_panel(palette)
            .child(section_title(
                text(Key::GeneralNotifications, language),
                None,
                palette,
            ))
            .child(row(
                text(Key::GeneralSystemNotices, language),
                text(help, language),
                Some(switch.into_any_element()),
                palette,
            ))
            .children(refused)
    }
}

#[cfg(test)]
#[path = "info_pages_tests.rs"]
mod tests;
