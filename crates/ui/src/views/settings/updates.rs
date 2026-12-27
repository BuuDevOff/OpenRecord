//! The Updates page (ADR-0036): the running version, the switch that turns
//! the check at startup on or off, and Check now or Update.

use crate::views::settings::page::{category_header, row, settings_panel};
use std::sync::Arc;

use gpui::{div, prelude::*, AnyElement, Context, Div, FontWeight, Role, Subscription, Toggled};

use super::page::{column, error_note, MAX_WIDTH};
use super::SettingsView;
use crate::components::{button, icon, motion, toggle, ButtonKind, IconName};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, icon_size, line_height, px, radius, spacing};
use crate::views::save_order::SaveOrder;
use crate::views::update::{UpdateHandle, UpdateState, UpdateView};

/// Corner radius of the switch, for its focus ring.
const SWITCH_RADIUS: f32 = 11.0;
/// The round mark beside the version.
const BADGE: f32 = 40.0;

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

        let mut build = settings_panel(palette).child(self.release_row(
            &services.updates.version,
            &state,
            handle.as_ref(),
            checks,
            installs,
            palette,
            cx,
        ));
        // A build that never checks says so under the page title
        // (`service_notice.rs`).
        if checks {
            build = build.child(self.startup_switch(&services, palette, cx));
        }
        if let Some(error) = self.updates.error_text(language) {
            build = build.child(error_note("updates-error", error, palette));
        }
        let category = super::SettingsCategory::Updates;

        column()
            .child(category_header(category, language, palette))
            .child(build)
            .narrow(MAX_WIDTH)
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
        row(
            text(Key::UpdatesAtStartup, language),
            text(Key::UpdatesAtStartupHelp, language),
            Some(switch.into_any_element()),
            palette,
        )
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

    /// The version that runs, where the last check stands, and the one
    /// button that moves it on: Check now, or Update once a check found a
    /// newer version.
    #[allow(clippy::too_many_arguments)]
    fn release_row(
        &mut self,
        version: &str,
        state: &UpdateState,
        handle: Option<&UpdateHandle>,
        checks: bool,
        installs: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let (mark, colour) = match state {
            UpdateState::Available(_) | UpdateState::Installing(_) => {
                (IconName::Download, palette.text)
            }
            UpdateState::UpToDate => (IconName::Check, palette.shared.meter_ok),
            UpdateState::CheckFailed(_) | UpdateState::InstallFailed { .. } => {
                (IconName::Warning, palette.error_text)
            }
            UpdateState::Unchecked | UpdateState::Checking => (IconName::Info, palette.text_muted),
        };
        // The mark arrives again each time the check moves on.
        let badge = div()
            .flex_none()
            .size(px(BADGE))
            .rounded_full()
            .bg(colour.opacity(0.14))
            .flex()
            .items_center()
            .justify_center()
            .child(motion::arrive(
                icon(mark, icon_size::LG, colour),
                ("updates-mark", mark as usize),
            ));
        let status = div()
            .id("updates-status")
            .role(Role::Status)
            .text_size(px(font_size::BODY))
            .text_color(palette.text_muted)
            .child(state.summary(language));
        let said = div()
            .flex_1()
            .min_w(px(200.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(
                div()
                    .text_size(px(font_size::TITLE))
                    .line_height(px(line_height::TITLE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(fill(Key::PageVersion, language, &[("version", version)])),
            )
            .children(checks.then_some(status));
        let action = if checks {
            handle.map(|handle| {
                if state.update().is_some() {
                    self.update_button(state, handle, installs, palette, cx)
                } else {
                    self.check_button(state, handle, palette, cx)
                }
            })
        } else {
            None
        };
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(spacing::M))
            .py(px(spacing::XS))
            .child(badge)
            .child(said)
            .children(action)
    }

    fn check_button(
        &mut self,
        state: &UpdateState,
        handle: &UpdateHandle,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let language = locale::language(cx);
        let busy = matches!(state, UpdateState::Checking);
        let focus = self.focus.get("updates-check", 0, cx);
        let entity = handle.0.clone();
        self.focusable(
            button(
                "updates-check-now",
                text(Key::UpdatesCheckNow, language),
                ButtonKind::Secondary,
                busy,
                palette,
            )
            .role(Role::Button)
            .aria_label(text(Key::UpdatesCheckNowName, language)),
            &focus,
            radius::MD,
            palette,
        )
        .when(!busy, |check| {
            check.on_click(move |_, _, cx| entity.update(cx, UpdateView::check_now))
        })
        .into_any_element()
    }

    fn update_button(
        &mut self,
        state: &UpdateState,
        handle: &UpdateHandle,
        installs: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let language = locale::language(cx);
        let installing = matches!(state, UpdateState::Installing(_));
        let update = state.update();
        let (label, name) = if installs && update.is_some_and(|update| update.package.is_some()) {
            (Key::UpdatesUpdate, Key::UpdatesUpdateName)
        } else {
            (Key::UpdatesDownload, Key::UpdatesDownloadName)
        };
        let version = update.map_or_else(String::new, |update| update.version.to_string());
        let name = fill(name, language, &[("version", &version)]);
        let focus = self.focus.get("updates-update", 0, cx);
        let entity = handle.0.clone();
        self.focusable(
            button(
                "updates-update",
                text(label, language),
                ButtonKind::Primary,
                installing,
                palette,
            )
            .role(Role::Button)
            .aria_label(name),
            &focus,
            radius::MD,
            palette,
        )
        .when(!installing, |update| {
            update.on_click(move |_, _, cx| entity.update(cx, UpdateView::update_now))
        })
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
