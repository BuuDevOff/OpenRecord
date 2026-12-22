//! The Updates page (ADR-0036): the running version, the switch that turns
//! the check at startup on or off, Check now, and how updates come.

use std::sync::Arc;

use gpui::{div, prelude::*, AnyElement, Context, Div, FontWeight, Role, Subscription, Toggled};

use super::page::{column, error_note, fact_list, note, page_header};
use super::SettingsView;
use crate::components::{button, glass_panel, section_header, toggle, ButtonKind};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};
use crate::views::update::{UpdateHandle, UpdateState, UpdateView};

/// Corner radius of the switch, for its focus ring.
const SWITCH_RADIUS: f32 = 11.0;

/// What the page holds between frames.
#[derive(Default)]
pub(super) struct UpdatesPage {
    /// The switch as the user set it, until the store has saved it.
    pending: Option<bool>,
    /// Why the switch could not be saved.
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

/// How updates come, on a platform that installs them from the app.
const HOW_INSTALLED: &[&str] = &[
    "Open Record asks GitHub for the list of its releases. The request carries no account, token or identifier.",
    "Update downloads the installer, checks its SHA-256 against SHA256SUMS.txt of the same release and starts it. Open Record closes, and the installer opens it again.",
    "Releases are not signed yet: the checksum shows the file is the one the release lists, not who published it.",
    "A test build, such as 1.0.0-rc.1, is offered only to someone who runs one.",
    "Nothing is installed while a recording runs.",
];

/// How updates come, elsewhere.
const HOW_DOWNLOADED: &[&str] = &[
    "Open Record asks GitHub for the list of its releases. The request carries no account, token or identifier.",
    "On this system, Download opens the release page; install the new version from there.",
    "A test build, such as 1.0.0-rc.1, is offered only to someone who runs one.",
];

/// What a build that never checks says, here and on the General page.
pub(super) const NEVER_CHECKS: &str =
    "This build does not look for updates: it is a development build, or its version is not a release.";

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

        let mut build = glass_panel(palette)
            .child(section_header("This build", None, palette))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(format!("Open Record {}", services.updates.version)),
            );
        if checks {
            build = build
                .child(self.startup_switch(&services, palette, cx))
                .child(self.check_row(&state, handle.as_ref(), installs, palette, cx));
        } else {
            build = build.child(note(NEVER_CHECKS, palette));
        }
        if let Some(error) = &self.updates.error {
            build = build.child(error_note("updates-error", error.clone(), palette));
        }

        column()
            .child(page_header(
                "Updates",
                super::SettingsCategory::Updates.summary(),
                palette,
            ))
            .child(build)
            .child(fact_list(
                "How updates come",
                if installs {
                    HOW_INSTALLED
                } else {
                    HOW_DOWNLOADED
                },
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
        let saved = services.preferences.checks_for_updates().unwrap_or(true);
        let on = self.updates.pending.unwrap_or(saved);
        let focus = self.focus.get("updates-switch", 0, cx);
        let store = Arc::clone(&services.preferences);
        let switch = self
            .focusable(
                toggle("updates-at-startup", on, palette)
                    .role(Role::Switch)
                    .aria_label("Look for a newer version when Open Record starts")
                    .aria_toggled(if on { Toggled::True } else { Toggled::False }),
                &focus,
                SWITCH_RADIUS,
                palette,
            )
            .on_click(cx.listener(move |view, _, _, cx| {
                let next = !on;
                view.updates.pending = Some(next);
                cx.notify();
                let store = Arc::clone(&store);
                cx.spawn(async move |this, cx| {
                    let result = cx
                        .background_executor()
                        .spawn(async move { store.save_checks_for_updates(next) })
                        .await;
                    let _ = this.update(cx, |view, cx| {
                        view.updates.pending = None;
                        view.updates.error = result
                            .err()
                            .map(|error| format!("Could not save the update setting: {error}."));
                        cx.notify();
                    });
                })
                .detach();
            }));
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
                            .child("Look for updates when Open Record starts"),
                    )
                    .child(
                        div()
                            .text_size(px(font_size::CAPTION))
                            .text_color(palette.text_faint)
                            .child("Once per start, off the screen; a failed check shows nothing."),
                    ),
            )
            .child(switch)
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
        let busy = matches!(state, UpdateState::Checking | UpdateState::Installing(_));
        let check_focus = self.focus.get("updates-check", 0, cx);
        let entity = handle.map(|handle| handle.0.clone());
        let check_entity = entity.clone();
        let check = self
            .focusable(
                button(
                    "updates-check-now",
                    "Check now",
                    ButtonKind::Secondary,
                    busy,
                    palette,
                )
                .role(Role::Button)
                .aria_label("Look for a newer version now"),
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
            let label = if installs && update.package.is_some() {
                "Update"
            } else {
                "Download"
            };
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
                    .aria_label(format!("{label} Open Record {}", update.version)),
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
                .child(state.summary()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_fact_is_a_sentence() {
        for fact in HOW_INSTALLED
            .iter()
            .chain(HOW_DOWNLOADED)
            .chain([&NEVER_CHECKS])
        {
            assert!(fact.ends_with('.'), "{fact}");
            assert!(fact.starts_with(char::is_uppercase), "{fact}");
        }
    }

    #[test]
    fn the_pages_say_what_the_checksum_does_not_prove() {
        assert!(HOW_INSTALLED.iter().any(|fact| fact.contains("not signed")));
        assert!(HOW_INSTALLED.iter().any(|fact| fact.contains("recording")));
        assert!(!HOW_DOWNLOADED.iter().any(|fact| fact.contains("installer")));
    }
}
