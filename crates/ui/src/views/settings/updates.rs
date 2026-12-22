//! The Updates page (ADR-0036): the running version, the switch that turns
//! the check at startup on or off, Check now, and how updates come.

use std::sync::Arc;

use gpui::{div, prelude::*, AnyElement, Context, Div, FontWeight, Role, Subscription, Toggled};

use super::page::{column, error_note, fact_list, page_header, said};
use super::SettingsView;
use crate::components::{button, glass_panel, section_header, toggle, ButtonKind};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};
use crate::views::save_order::SaveOrder;
use crate::views::update::{UpdateHandle, UpdateState, UpdateView};

/// Corner radius of the switch, for its focus ring.
const SWITCH_RADIUS: f32 = 11.0;

/// What the page holds between frames.
#[derive(Default)]
pub(super) struct UpdatesPage {
    /// The switch as the user set it, until the store has saved it.
    pending: Option<bool>,
    /// Saves the switch in the order it was pressed.
    saves: SaveOrder,
    /// Why the switch could not be saved: the store's reason, said in a
    /// sentence of the language of the frame ([`Self::error_text`]).
    pub(super) error: Option<String>,
    /// Redraws the page when the check or the update moves on.
    observing: Option<Subscription>,
}

impl std::fmt::Debug for UpdatesPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UpdatesPage")
            .field("pending", &self.pending)
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

impl UpdatesPage {
    /// Why the switch could not be saved, in a sentence of `language`.
    pub(super) fn error_text(&self, language: Language) -> Option<String> {
        self.error
            .as_ref()
            .map(|reason| fill(Key::UpdatesNotSaved, language, &[("reason", reason)]))
    }
}

/// How updates come, on a platform that installs them from the app.
const HOW_INSTALLED: &[Key] = &[
    Key::UpdatesAsksGithub,
    Key::UpdatesInstaller,
    Key::UpdatesNotSigned,
    Key::UpdatesTestBuilds,
    Key::UpdatesNotWhileRecording,
];

/// How updates come, elsewhere.
const HOW_DOWNLOADED: &[Key] = &[
    Key::UpdatesAsksGithub,
    Key::UpdatesDownloadPage,
    Key::UpdatesTestBuilds,
];

/// What a build that never checks says, here and on the General page.
pub(super) const NEVER_CHECKS: Key = Key::UpdatesNeverChecks;

impl SettingsView {
    /// The Updates page.
    pub(super) fn render_updates(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let Some(services) = cx.try_global::<UiServices>().cloned() else {
            return div().into_any_element();
        };
        let handle = cx.try_global::<UpdateHandle>().cloned();
        if self.updates.observing.is_none() {
            if let Some(handle) = &handle {
                self.updates.observing = Some(cx.observe(&handle.0, |_, _, cx| cx.notify()));
            }
        }
        let state = handle.as_ref().map_or(UpdateState::Unchecked, |handle| {
            handle.0.read(cx).state().clone()
        });
        let checks = services.updates.check.is_some();
        let installs = services.updates.installer.is_some();
        let language = locale::language(cx);

        let mut build = glass_panel(palette)
            .child(section_header(
                text(Key::PageThisBuild, language),
                None,
                palette,
            ))
            .child(div().font_weight(FontWeight::MEDIUM).child(fill(
                Key::PageVersion,
                language,
                &[("version", &services.updates.version)],
            )));
        // A build that never checks says so under the page title
        // (`service_notice.rs`).
        if checks {
            build = build
                .child(self.startup_switch(&services, palette, cx))
                .child(self.check_row(&state, handle.as_ref(), installs, palette, cx));
        }
        if let Some(error) = self.updates.error_text(language) {
            build = build.child(error_note("updates-error", error, palette));
        }
        let category = super::SettingsCategory::Updates;

        column()
            .child(page_header(
                category.label_in(language),
                category.summary_in(language),
                palette,
            ))
            .child(build)
            .child(fact_list(
                text(Key::UpdatesHow, language),
                &said(
                    if installs {
                        HOW_INSTALLED
                    } else {
                        HOW_DOWNLOADED
                    },
                    language,
                ),
                palette,
            ))
            .into_any_element()
    }

    /// The switch that turns the check at startup on or off, here and on
    /// the General page.
    pub(super) fn startup_switch(
        &mut self,
        services: &UiServices,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let saved = services.preferences.checks_for_updates().unwrap_or(true);
        let on = self.updates.pending.unwrap_or(saved);
        let focus = self.focus.get("updates-switch", 0, cx);
        let switch = self
            .focusable(
                toggle("updates-at-startup", on, palette)
                    .role(Role::Switch)
                    .aria_label(text(Key::UpdatesAtStartupName, language))
                    .aria_toggled(if on { Toggled::True } else { Toggled::False }),
                &focus,
                SWITCH_RADIUS,
                palette,
            )
            .on_click(cx.listener(move |view, _, _, cx| view.set_checks_for_updates(!on, cx)));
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
                            .child(text(Key::UpdatesAtStartup, language)),
                    )
                    .child(
                        div()
                            .text_size(px(font_size::CAPTION))
                            .text_color(palette.text_faint)
                            .child(text(Key::UpdatesAtStartupHelp, language)),
                    ),
            )
            .child(switch)
    }

    /// Show the switch at `next` at once, and save it on the background
    /// executor.
    pub(super) fn set_checks_for_updates(&mut self, next: bool, cx: &mut Context<'_, Self>) {
        let Some(services) = cx.try_global::<UiServices>() else {
            return;
        };
        let store = Arc::clone(&services.preferences);
        let save = self.updates.saves.begin();
        self.updates.pending = Some(next);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let ordered = save.clone();
            let result = cx
                .background_executor()
                .spawn(async move { ordered.run(|| store.save_checks_for_updates(next)) })
                .await;
            let _ = this.update(cx, |view, cx| {
                if save.is_newest() {
                    view.updates.pending = None;
                    view.updates.error =
                        result.and_then(Result::err).map(|error| error.to_string());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Check now, what the last check found, and Update when it found one.
    fn check_row(
        &mut self,
        state: &UpdateState,
        handle: Option<&UpdateHandle>,
        installs: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let busy = matches!(state, UpdateState::Checking | UpdateState::Installing(_));
        let check_focus = self.focus.get("updates-check", 0, cx);
        let entity = handle.map(|handle| handle.0.clone());
        let check_entity = entity.clone();
        let check = self
            .focusable(
                button(
                    "updates-check-now",
                    text(Key::UpdatesCheckNow, language),
                    ButtonKind::Secondary,
                    busy,
                    palette,
                )
                .role(Role::Button)
                .aria_label(text(Key::UpdatesCheckNowName, language)),
                &check_focus,
                radius::MD,
                palette,
            )
            .when(!busy, |check| {
                check.on_click(move |_, _, cx| {
                    if let Some(entity) = &check_entity {
                        entity.update(cx, UpdateView::check_now);
                    }
                })
            });
        let mut row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(spacing::M))
            .py(px(spacing::XS))
            .child(check);
        if let (Some(update), Some(entity)) = (state.update(), entity) {
            let installing = matches!(state, UpdateState::Installing(_));
            let (label, name) = if installs && update.package.is_some() {
                (Key::UpdatesUpdate, Key::UpdatesUpdateName)
            } else {
                (Key::UpdatesDownload, Key::UpdatesDownloadName)
            };
            let name = fill(name, language, &[("version", &update.version.to_string())]);
            let label = text(label, language);
            let update_focus = self.focus.get("updates-update", 0, cx);
            row = row.child(
                self.focusable(
                    button(
                        "updates-update",
                        label,
                        ButtonKind::Primary,
                        installing,
                        palette,
                    )
                    .role(Role::Button)
                    .aria_label(name),
                    &update_focus,
                    radius::MD,
                    palette,
                )
                .when(!installing, |update| {
                    update.on_click(move |_, _, cx| {
                        entity.update(cx, UpdateView::update_now);
                    })
                }),
            );
        }
        row.child(
            div()
                .id("updates-status")
                .role(Role::Status)
                .flex_1()
                .min_w(px(200.0))
                .text_size(px(font_size::BODY))
                .text_color(palette.text_muted)
                .child(state.summary(language)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_fact_is_a_sentence() {
        for language in Language::ALL {
            for fact in said(HOW_INSTALLED, language)
                .into_iter()
                .chain(said(HOW_DOWNLOADED, language))
                .chain([text(NEVER_CHECKS, language)])
            {
                assert!(fact.ends_with('.'), "{fact}");
                assert!(fact.starts_with(char::is_uppercase), "{fact}");
            }
        }
    }

    #[test]
    fn the_pages_say_what_the_checksum_does_not_prove() {
        let installed = said(HOW_INSTALLED, Language::English);
        let downloaded = said(HOW_DOWNLOADED, Language::English);
        assert!(installed.iter().any(|fact| fact.contains("not signed")));
        assert!(installed.iter().any(|fact| fact.contains("recording")));
        assert!(!downloaded.iter().any(|fact| fact.contains("installer")));
    }

    #[test]
    fn a_save_error_is_said_in_the_language_of_the_frame() {
        let page = UpdatesPage {
            error: Some("disk full".to_owned()),
            ..UpdatesPage::default()
        };
        assert_eq!(
            page.error_text(Language::English).as_deref(),
            Some("Could not save the update setting: disk full.")
        );
        assert_eq!(
            page.error_text(Language::French).as_deref(),
            Some(
                "Impossible d’enregistrer le réglage des mises à jour\u{a0}: le disque est plein."
            )
        );
        assert_eq!(UpdatesPage::default().error_text(Language::French), None);
    }
}
