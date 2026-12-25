//! The update notice (ADR-0036).
//!
//! When Open Record starts, unless the user turned it off on the Updates
//! page of Settings, the published releases are listed once, off the UI
//! thread. When a newer version is offered, a dialog asks whether to
//! install it now (ADR-0363, `update_question.rs`). While something is
//! recorded or streamed, and for a check asked for later, a notice docks
//! above the tab instead, as the recovery notice does: what is available,
//! What's new (its release page), Update and Hide. Update, on Windows, downloads the
//! installer, checks it and starts it, and Open Record quits so that the
//! installer can replace it and open it again; elsewhere it opens the
//! release page. Nothing is installed while a recording or a stream runs.
//!
//! A check that fails shows no notice: the Updates page says why.

use std::sync::Arc;

use gpui::{
    div, prelude::*, App, Context, Entity, FocusHandle, Global, Render, Role, Task, Window,
};
use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::updates::AvailableUpdate;
use openrecord_application::services::updates::{
    install_update, recording_in_flight, stream_in_flight, InstallError, UpdateCheck,
};

use crate::components::{ghost_button, rim, status_dot, StatusTone};
use crate::locale::{self, fill, text, Key, Language};
use crate::native::notifications::reachable;
use crate::services::UiServices;
use crate::theme::{Appearance, Palette};
use crate::tokens::{px, radius, spacing};

/// Height of the notice when its text fits one line.
const NOTICE_HEIGHT: f32 = 40.0;

/// Where the check and the update stand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UpdateState {
    /// Not checked in this session.
    Unchecked,
    /// Listing the published releases.
    Checking,
    /// No newer version is offered.
    UpToDate,
    /// A newer version is offered.
    Available(AvailableUpdate),
    /// The check failed; the sentence says why.
    CheckFailed(String),
    /// Downloading and checking the installer of the update.
    Installing(AvailableUpdate),
    /// The update could not start; it is still offered.
    InstallFailed {
        /// The update.
        update: AvailableUpdate,
        /// Why, as a sentence.
        reason: String,
    },
}

impl UpdateState {
    /// The update offered, in the states that have one.
    pub(crate) fn update(&self) -> Option<&AvailableUpdate> {
        match self {
            Self::Available(update)
            | Self::Installing(update)
            | Self::InstallFailed { update, .. } => Some(update),
            _ => None,
        }
    }

    /// What the notice says in `language`, or `None` when it shows
    /// nothing. A reason is the adapter's own words.
    pub(crate) fn notice(&self, language: Language) -> Option<(StatusTone, String)> {
        match self {
            Self::Available(update) => Some((
                StatusTone::Accent,
                fill(
                    Key::UpdateAvailable,
                    language,
                    &[("version", &update.version.to_string())],
                ),
            )),
            Self::Installing(update) => Some((
                StatusTone::Warning,
                fill(
                    Key::UpdateInstalling,
                    language,
                    &[("version", &update.version.to_string())],
                ),
            )),
            Self::InstallFailed { reason, .. } => Some((
                StatusTone::Danger,
                fill(Key::UpdateDidNotStart, language, &[("reason", reason)]),
            )),
            _ => None,
        }
    }

    /// What the Updates page says about the last check, in `language`.
    pub(crate) fn summary(&self, language: Language) -> String {
        match self {
            Self::Unchecked => text(Key::UpdateUnchecked, language).to_owned(),
            Self::Checking => text(Key::UpdateChecking, language).to_owned(),
            Self::UpToDate => text(Key::UpdateUpToDate, language).to_owned(),
            Self::Available(update) => fill(
                Key::UpdateAvailable,
                language,
                &[("version", &update.version.to_string())],
            ),
            Self::InstallFailed { reason, .. } => {
                fill(Key::UpdateDidNotStart, language, &[("reason", reason)])
            }
            Self::Installing(update) => fill(
                Key::UpdateDownloading,
                language,
                &[("version", &update.version.to_string())],
            ),
            Self::CheckFailed(reason) => {
                fill(Key::UpdateCheckFailed, language, &[("reason", reason)])
            }
        }
    }
}

/// `text` as a sentence: ends with a full stop.
fn sentence(text: impl std::fmt::Display) -> String {
    let text = text.to_string();
    if text.ends_with('.') {
        text
    } else {
        format!("{text}.")
    }
}

/// What the user is told about a failed check or update: the adapter's
/// own words, without the error type's prefix.
fn reason(error: &ApplicationError) -> String {
    match error {
        ApplicationError::Adapter(reason) => sentence(reason),
        other => sentence(other),
    }
}

/// What the user is told in `language` when an update did not start.
fn install_reason(error: &InstallError, language: Language) -> String {
    match error {
        InstallError::Failed(error) => reason(error),
        InstallError::Recording => text(Key::UpdateWhileRecording, language).to_owned(),
        InstallError::Live => text(Key::UpdateWhileLive, language).to_owned(),
    }
}

/// The view of the update, for the Updates page of Settings.
#[derive(Clone)]
pub(crate) struct UpdateHandle(pub Entity<UpdateView>);

impl Global for UpdateHandle {}

/// The notice, and the state the Updates page shows.
pub struct UpdateView {
    state: UpdateState,
    /// Hidden by the user until Open Record starts again, the next check
    /// or the next attempt to update.
    hidden: bool,
    /// Whether the dialog asks to install the update found at startup.
    asking: bool,
    /// The check or the download in flight.
    task: Option<Task<()>>,
    /// The Tab stops of What's new, Update and Hide.
    stops: [FocusHandle; 3],
}

impl std::fmt::Debug for UpdateView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UpdateView")
            .field("state", &self.state)
            .field("hidden", &self.hidden)
            .finish_non_exhaustive()
    }
}

/// The check, when this build looks for updates.
fn update_check(cx: &App) -> Option<Arc<UpdateCheck>> {
    cx.try_global::<UiServices>()
        .and_then(|services| services.updates.check.clone())
}

impl UpdateView {
    /// The notice, empty until a check finds an update. Starts the check
    /// unless the user turned it off.
    pub fn new(cx: &mut Context<'_, Self>) -> Self {
        let mut view = Self {
            state: UpdateState::Unchecked,
            hidden: false,
            asking: false,
            task: None,
            stops: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
        };
        let enabled = update_check(cx).is_some()
            && cx
                .try_global::<UiServices>()
                .is_some_and(|services| services.preferences.checks_for_updates().unwrap_or(true));
        if enabled {
            view.check(true, cx);
        }
        view
    }

    /// Whether a button of the notice holds the focus.
    pub(crate) fn holds_focus(&self, window: &Window) -> bool {
        self.stops.iter().any(|stop| stop.is_focused(window))
    }

    /// Where the check and the update stand.
    pub(crate) fn state(&self) -> &UpdateState {
        &self.state
    }

    /// List the published releases now, off the UI thread. Does nothing
    /// while a check or an update runs, or when this build never checks.
    pub(crate) fn check_now(&mut self, cx: &mut Context<'_, Self>) {
        self.check(false, cx);
    }

    /// Whether the dialog asks to install the offered update.
    pub(crate) fn asking(&self) -> bool {
        self.asking
    }

    /// The user's answer to the dialog: install the update now, or keep
    /// the running version until the next start.
    pub(crate) fn answer(&mut self, yes: bool, cx: &mut Context<'_, Self>) {
        if !std::mem::take(&mut self.asking) {
            return;
        }
        self.hidden = true;
        cx.notify();
        if yes {
            self.update_now(cx);
        }
    }

    /// Whether Update replaces this copy of Open Record, rather than
    /// opening the release page.
    pub(crate) fn installs_here(&self, cx: &App) -> bool {
        self.state
            .update()
            .is_some_and(|update| update.package.is_some())
            && cx
                .try_global::<UiServices>()
                .is_some_and(|services| services.updates.installer.is_some())
    }

    /// List the releases; `at_startup`, what is found is asked about in
    /// the dialog, unless something is recorded or streamed by then.
    fn check(&mut self, at_startup: bool, cx: &mut Context<'_, Self>) {
        if matches!(
            self.state,
            UpdateState::Checking | UpdateState::Installing(_)
        ) {
            return;
        }
        let Some(check) = update_check(cx) else {
            return;
        };
        let services = cx.try_global::<UiServices>();
        let installer = services.and_then(|services| services.updates.installer.clone());
        let outputs =
            services.map(|services| (Arc::clone(&services.recorder), Arc::clone(&services.live)));
        let language = locale::language(cx);
        self.state = UpdateState::Checking;
        self.hidden = false;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let found = check.check()?;
                    // Open Record quit for this installer, which did not
                    // replace it: the user is told only now.
                    let ended_early = found
                        .as_ref()
                        .and_then(|update| update.package.as_ref())
                        .zip(installer)
                        .is_some_and(|(package, installer)| installer.ended_early(package));
                    let ask = at_startup
                        && !outputs.is_some_and(|(recorder, live)| {
                            recording_in_flight(&recorder.status())
                                || stream_in_flight(&live.status())
                        });
                    Ok(found.map(|update| (update, ended_early, ask)))
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.asking = matches!(result, Ok(Some((_, false, true))));
                view.state = match result {
                    Ok(Some((update, true, _))) => UpdateState::InstallFailed {
                        update,
                        reason: text(Key::UpdateEndedEarly, language).to_owned(),
                    },
                    Ok(Some((update, false, _))) => UpdateState::Available(update),
                    Ok(None) => UpdateState::UpToDate,
                    Err(error) => UpdateState::CheckFailed(reason(&error)),
                };
                cx.notify();
            });
        }));
    }

    /// Install the offered update: on Windows download, check and start
    /// the installer, then quit; elsewhere open the release page.
    pub(crate) fn update_now(&mut self, cx: &mut Context<'_, Self>) {
        let Some(update) = self.state.update().cloned() else {
            return;
        };
        if matches!(self.state, UpdateState::Installing(_)) {
            return;
        }
        let services = cx.try_global::<UiServices>().cloned();
        let installer = services
            .as_ref()
            .and_then(|services| services.updates.installer.clone());
        let (Some(package), Some(installer), Some(services)) =
            (update.package.clone(), installer, services)
        else {
            cx.open_url(&update.page);
            return;
        };
        let recorder = Arc::clone(&services.recorder);
        let live = Arc::clone(&services.live);
        let language = locale::language(cx);
        self.state = UpdateState::Installing(update.clone());
        // The Updates page offers Update after Hide too: the notice comes
        // back to say how this attempt goes.
        self.hidden = false;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    // Asks the recorder and Go Live before the download
                    // and again before the installer starts.
                    install_update(
                        installer.as_ref(),
                        recorder.as_ref(),
                        live.as_ref(),
                        &package,
                    )
                    .map_err(|error| install_reason(&error, language))
                })
                .await;
            let _ = this.update(cx, |view, cx| match result {
                // The installer replaces the program and opens it again.
                Ok(()) => cx.quit(),
                Err(reason) => {
                    view.state = UpdateState::InstallFailed { update, reason };
                    cx.notify();
                }
            });
        }));
    }

    /// Open the release page of the offered update.
    pub(crate) fn open_page(&self, cx: &mut Context<'_, Self>) {
        if let Some(update) = self.state.update() {
            cx.open_url(&update.page);
        }
    }

    fn hide(&mut self, cx: &mut Context<'_, Self>) {
        self.hidden = true;
        cx.notify();
    }

    /// The notice: a dot, what is available, What's new, Update and Hide.
    fn notice_strip(
        &self,
        tone: StatusTone,
        text: String,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement {
        let language = locale::language(cx);
        let installing = matches!(self.state, UpdateState::Installing(_));
        let installs_here = self.installs_here(cx);
        let strip = div()
            .id("update-notice")
            .debug_selector(|| "update-notice".to_owned())
            .role(Role::Status)
            .aria_label(text.clone())
            .flex()
            .items_center()
            .gap(px(spacing::S))
            .min_h(px(NOTICE_HEIGHT))
            .py(px(spacing::XS))
            .pl(px(spacing::M))
            .pr(px(spacing::XS + 2.0))
            .rounded(px(radius::MD))
            .bg(palette.panel)
            .border_1()
            .border_color(palette.border)
            .shadow(vec![rim(palette.specular)])
            .child(status_dot(tone, palette))
            .child(div().flex_1().min_w_0().child(text));
        if installing {
            return strip;
        }
        let (label, aria) = if installs_here {
            (Key::UpdatesUpdate, Key::UpdateInstallName)
        } else {
            (Key::UpdatesDownload, Key::UpdatePageName)
        };
        let (label, aria) = (locale::text(label, language), locale::text(aria, language));
        let [notes, now, hide] = &self.stops;
        strip
            .child(
                reachable(
                    ghost_button("update-notes", false, false, palette),
                    notes,
                    palette,
                    window,
                )
                .role(Role::Link)
                .aria_label(locale::text(Key::UpdateNotesName, language))
                .child(locale::text(Key::UpdateWhatsNew, language))
                .on_click(cx.listener(|view, _, _, cx| view.open_page(cx))),
            )
            .child(
                reachable(
                    ghost_button("update-now", false, false, palette),
                    now,
                    palette,
                    window,
                )
                .role(Role::Button)
                .aria_label(aria)
                .child(label)
                .on_click(cx.listener(|view, _, _, cx| view.update_now(cx))),
            )
            .child(
                reachable(
                    ghost_button("update-hide", false, false, palette),
                    hide,
                    palette,
                    window,
                )
                .role(Role::Button)
                .aria_label(locale::text(Key::UpdateHideName, language))
                .child(locale::text(Key::UpdateHide, language))
                .on_click(cx.listener(|view, _, _, cx| view.hide(cx))),
            )
    }
}

impl Render for UpdateView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let language = locale::language(cx);
        let notice = (!self.hidden && !self.asking)
            .then(|| self.state.notice(language))
            .flatten();
        let Some((tone, text)) = notice else {
            return div().into_any_element();
        };
        let palette = cx.global::<Appearance>().settings.palette();
        div()
            .w_full()
            .pb(px(spacing::S))
            .child(self.notice_strip(tone, text, &palette, window, cx))
            .into_any_element()
    }
}

#[cfg(test)]
#[path = "update_tests.rs"]
mod window_tests;

#[cfg(test)]
mod tests {
    use openrecord_application::ports::updates::{ReleaseAsset, UpdatePackage};

    use super::*;

    fn update(package: bool) -> AvailableUpdate {
        AvailableUpdate {
            version: "0.2.0".parse().unwrap(),
            page: "https://example.test/v0.2.0".to_owned(),
            package: package.then(|| UpdatePackage {
                installer: ReleaseAsset {
                    name: "OpenRecord-0.2.0-windows-x64-setup.exe".to_owned(),
                    url: "https://example.test/setup.exe".to_owned(),
                },
                checksums: ReleaseAsset {
                    name: "SHA256SUMS.txt".to_owned(),
                    url: "https://example.test/SHA256SUMS.txt".to_owned(),
                },
            }),
        }
    }

    #[test]
    fn the_notice_shows_only_with_an_update() {
        for quiet in [
            UpdateState::Unchecked,
            UpdateState::Checking,
            UpdateState::UpToDate,
            UpdateState::CheckFailed("offline.".to_owned()),
        ] {
            assert_eq!(quiet.notice(Language::English), None, "{quiet:?}");
            assert_eq!(quiet.update(), None);
        }
        let (tone, text) = UpdateState::Available(update(true))
            .notice(Language::English)
            .unwrap();
        assert_eq!(tone, StatusTone::Accent);
        assert_eq!(text, "Open Record 0.2.0 is available.");
        let (_, text) = UpdateState::Installing(update(true))
            .notice(Language::English)
            .unwrap();
        assert!(text.contains("closes"), "{text}");
        let failed = UpdateState::InstallFailed {
            update: update(true),
            reason: "the file did not match.".to_owned(),
        };
        assert_eq!(
            failed.notice(Language::English).unwrap().0,
            StatusTone::Danger
        );
        assert_eq!(failed.update(), Some(&update(true)));
    }

    #[test]
    fn every_summary_is_a_sentence() {
        for state in [
            UpdateState::Unchecked,
            UpdateState::Checking,
            UpdateState::UpToDate,
            UpdateState::Available(update(false)),
            UpdateState::CheckFailed(sentence("cannot list the releases on GitHub: offline")),
            UpdateState::Installing(update(true)),
        ] {
            let summary = state.summary(Language::English);
            assert!(summary.ends_with('.'), "{summary}");
            assert!(summary.starts_with(char::is_uppercase), "{summary}");
        }
    }

    #[test]
    fn the_notice_and_the_summary_speak_french() {
        let (_, text) = UpdateState::Available(update(true))
            .notice(Language::French)
            .unwrap();
        assert_eq!(text, "Open Record 0.2.0 est disponible.");
        let failed = UpdateState::CheckFailed("offline.".to_owned());
        assert_eq!(
            failed.summary(Language::French),
            "La recherche a échoué\u{a0}: offline."
        );
        for state in [
            UpdateState::Unchecked,
            UpdateState::Checking,
            UpdateState::UpToDate,
            UpdateState::Installing(update(true)),
        ] {
            assert_ne!(
                state.summary(Language::French),
                state.summary(Language::English)
            );
        }
    }

    #[test]
    fn failures_read_as_sentences_without_the_error_prefix() {
        let failed =
            ApplicationError::Adapter("cannot list the releases on GitHub: offline".to_owned());
        assert_eq!(
            reason(&failed),
            "cannot list the releases on GitHub: offline."
        );
        assert_eq!(
            install_reason(&InstallError::Recording, Language::English),
            "a recording is running. Stop it, then update."
        );
        assert_eq!(
            install_reason(&InstallError::Live, Language::French),
            "un direct est en cours. Terminez-le, puis mettez à jour."
        );
        assert_eq!(
            install_reason(&InstallError::Failed(failed), Language::English),
            "cannot list the releases on GitHub: offline."
        );
    }
}
