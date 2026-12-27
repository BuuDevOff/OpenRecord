//! The accounts linked to the destinations, on the Accounts page
//! (TASK.md 9.3e, ADR-0189, ADR-0253).
//!
//! For each platform that offers a sign-in, each destination on it gets
//! a line: whether an account is connected, and Connect, Cancel, Refresh
//! or Disconnect. Connect opens the loopback listener and the platform's
//! sign-in page in the browser, on the click and never otherwise; the
//! wait for the browser, the refresh, the disconnect and the reading of
//! what is linked run on the background executor. Leaving the page
//! cancels a sign-in that waits. The authorization URL goes to the
//! browser only: it is never drawn or logged.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{div, prelude::*, AnyElement, Context, FontWeight, Role};
use openrecord_application::cancellation::{cancellation_pair, Canceller};
use openrecord_application::ports::oauth::OAuthError;
use openrecord_application::services::oauth::accounts::AccountLinks;
use openrecord_application::services::oauth::Revocation;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::{PlatformId, PlatformInfo};
use openrecord_domain::stream::Destination;

use super::account_channels::{adds_channel, Adding};
use super::accounts::BADGE;
use super::page::{error_note, note};
use super::SettingsView;
use crate::components::{button, ButtonKind};
use crate::locale::{fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// Focus names of a destination's controls.
pub(super) const CONNECT_FOCUS: &str = "account-connect";
pub(super) const CANCEL_FOCUS: &str = "account-cancel";
pub(super) const REFRESH_FOCUS: &str = "account-refresh";
pub(super) const DISCONNECT_FOCUS: &str = "account-disconnect";

/// The destinations of the platforms that offer a sign-in, as read.
#[derive(Debug, Default)]
pub(super) enum Listing {
    /// Not read since the page was last shown.
    #[default]
    Unread,
    /// Being read.
    Reading,
    /// Read.
    Read(Vec<Destination>),
    /// Could not be read, and why.
    Failed(String),
}

/// What runs for a destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Busy {
    /// The browser has the sign-in page.
    SigningIn,
    /// Asking the platform for a fresh token.
    Refreshing,
    /// Revoking and forgetting the account.
    Disconnecting,
}

/// What a destination's last action ended with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Outcome {
    /// The platform still honours the sign-in.
    Refreshed,
    /// The platform gave nothing to renew the sign-in with: it stays
    /// connected until it expires.
    NotRenewable,
    /// The platform no longer does: connect again.
    Relink,
    /// The platform revoked the access.
    Revoked,
    /// Forgotten here; the platform did not confirm a revocation.
    ForgottenHere,
    /// The sign-in did not finish.
    SignInFailed(OAuthError),
    /// The refresh failed for another reason.
    RefreshFailed(OAuthError),
    /// The disconnect failed.
    DisconnectFailed(OAuthError),
    /// Whether an account is linked could not be read.
    ReadFailed(OAuthError),
}

/// A destination's account.
#[derive(Debug, Default)]
pub(super) struct Link {
    /// Whether an account is connected; `None` until read.
    pub linked: Option<bool>,
    /// The access the platform granted at the sign-in of this session.
    pub scope: Option<String>,
    /// What runs for it.
    pub busy: Option<Busy>,
    /// What the last action ended with.
    pub outcome: Option<Outcome>,
    /// Cancels the sign-in that waits for the browser; dropping it does
    /// too.
    waiting: Option<Canceller>,
}

/// The state of the accounts linked to destinations.
#[derive(Debug, Default)]
pub(super) struct AccountLinksState {
    /// The destinations shown.
    pub listing: Listing,
    /// Each destination's account.
    pub links: HashMap<DestinationId, Link>,
    /// The sign-ins that add a channel, by platform.
    pub adding: HashMap<&'static str, Adding>,
}

impl AccountLinksState {
    /// The page is left: read again when it is next shown, and cancel
    /// the sign-ins that wait for the browser.
    pub(super) fn leave(&mut self) {
        self.listing = Listing::Unread;
        for link in self.links.values_mut() {
            link.waiting = None;
        }
        self.adding.values_mut().for_each(Adding::cancel);
    }

    /// The destinations of `platform`, once read.
    pub(super) fn of_platform<'a>(
        &'a self,
        platform: &'a str,
    ) -> impl Iterator<Item = &'a Destination> + 'a {
        let listed = match &self.listing {
            Listing::Read(listed) => listed.as_slice(),
            _ => &[],
        };
        listed
            .iter()
            .filter(move |destination| destination.platform.as_str() == platform)
    }
}

/// The account links of the services, or `None` when this build offers
/// no sign-in.
pub(super) fn links_of(cx: &gpui::App) -> Option<Arc<AccountLinks>> {
    cx.try_global::<UiServices>()
        .and_then(|services| services.accounts.clone())
}

/// What a destination's line says about its account.
pub(super) fn status_text(link: &Link, language: Language) -> String {
    match (link.busy, link.linked) {
        (Some(Busy::SigningIn), _) => text(Key::AccountsWaiting, language).to_owned(),
        (Some(_), _) | (None, None) => text(Key::AccountsWorking, language).to_owned(),
        (None, Some(true)) => match &link.scope {
            Some(scope) if !scope.is_empty() => {
                fill(Key::AccountsLinkedScope, language, &[("scope", scope)])
            }
            _ => text(Key::AccountsLinked, language).to_owned(),
        },
        (None, Some(false)) => text(Key::AccountsNotLinked, language).to_owned(),
    }
}

/// What a destination's line says about its last action, on `platform`.
pub(super) fn outcome_text(outcome: &Outcome, platform: &str, language: Language) -> String {
    let error = |key, error: &OAuthError| fill(key, language, &[("error", &error.to_string())]);
    match outcome {
        Outcome::Refreshed => text(Key::AccountsRefreshed, language).to_owned(),
        Outcome::NotRenewable => text(Key::AccountsNotRenewable, language).to_owned(),
        Outcome::Relink => text(Key::AccountsRelink, language).to_owned(),
        Outcome::Revoked => text(Key::AccountsRevoked, language).to_owned(),
        Outcome::ForgottenHere => fill(
            Key::AccountsForgottenHere,
            language,
            &[("platform", platform)],
        ),
        Outcome::SignInFailed(cause) => error(Key::AccountsSignInFailed, cause),
        Outcome::RefreshFailed(cause) => error(Key::AccountsRefreshFailed, cause),
        Outcome::DisconnectFailed(cause) => error(Key::AccountsDisconnectFailed, cause),
        Outcome::ReadFailed(cause) => error(Key::AccountsReadLinkFailed, cause),
    }
}

/// Whether `outcome` says something failed.
fn is_failure(outcome: &Outcome) -> bool {
    matches!(
        outcome,
        Outcome::Relink
            | Outcome::SignInFailed(_)
            | Outcome::RefreshFailed(_)
            | Outcome::DisconnectFailed(_)
            | Outcome::ReadFailed(_)
    )
}

impl SettingsView {
    /// Read the destinations of the platforms `links` offers, and whether
    /// each has an account, once per showing of the page.
    pub(super) fn read_account_links(
        &mut self,
        links: &Arc<AccountLinks>,
        cx: &mut Context<'_, Self>,
    ) {
        if !matches!(self.accounts.listing, Listing::Unread) {
            return;
        }
        let Some(repository) = cx
            .try_global::<UiServices>()
            .map(|services| Arc::clone(&services.destinations))
        else {
            return;
        };
        self.accounts.listing = Listing::Reading;
        let links = Arc::clone(links);
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move {
                    let listed: Vec<Destination> = repository
                        .list()
                        .map_err(|error| error.to_string())?
                        .into_iter()
                        .filter(|destination| links.offers(&destination.platform))
                        .collect();
                    let linked: Vec<Result<bool, OAuthError>> = listed
                        .iter()
                        .map(|destination| links.is_linked(destination.id))
                        .collect();
                    Ok::<_, String>((listed, linked))
                })
                .await;
            this.update(cx, |view, cx| {
                match read {
                    Ok((listed, linked)) => {
                        for (destination, linked) in listed.iter().zip(linked) {
                            let link = view.accounts.links.entry(destination.id).or_default();
                            match linked {
                                Ok(linked) => link.linked = Some(linked),
                                Err(error) => {
                                    link.linked = Some(false);
                                    link.outcome = Some(Outcome::ReadFailed(error));
                                }
                            }
                        }
                        view.accounts.listing = Listing::Read(listed);
                    }
                    Err(error) => view.accounts.listing = Listing::Failed(error),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Connect an account to `destination`: start the sign-in and wait for
    /// the browser on the background executor; the page is opened between
    /// the two, unless the user has cancelled.
    pub(super) fn connect_account(&mut self, destination: Destination, cx: &mut Context<'_, Self>) {
        let Some(links) = links_of(cx) else {
            return;
        };
        let link = self.accounts.links.entry(destination.id).or_default();
        if link.busy.is_some() {
            return;
        }
        link.outcome = None;
        let (canceller, token) = cancellation_pair();
        link.waiting = Some(canceller);
        link.busy = Some(Busy::SigningIn);
        self.pending_focus = Some(self.focus.get(CANCEL_FOCUS, destination.id.get(), cx));
        cx.notify();
        let id = destination.id;
        cx.spawn(async move |this, cx| {
            let background = cx.background_executor().clone();
            let (starting, to) = (Arc::clone(&links), destination.clone());
            let started = background.spawn(async move { starting.begin(&to) }).await;
            let done = match started {
                Ok(_) if token.is_cancelled() => Err(OAuthError::Cancelled),
                Ok(pending) => {
                    cx.update(|cx| cx.open_url(pending.authorization_url()));
                    background
                        .spawn(async move {
                            links.complete(pending, &destination.platform, Some(&token))
                        })
                        .await
                }
                Err(error) => Err(error),
            };
            this.update(cx, |view, cx| {
                let link = view.accounts.links.entry(id).or_default();
                link.waiting = None;
                link.busy = None;
                match done {
                    Ok(account) => {
                        link.linked = Some(true);
                        link.scope = account.granted_scope;
                        view.pending_focus = Some(view.focus.get(REFRESH_FOCUS, id.get(), cx));
                    }
                    Err(OAuthError::Cancelled) => {
                        view.pending_focus = Some(view.focus.get(CONNECT_FOCUS, id.get(), cx));
                    }
                    Err(error) => {
                        link.outcome = Some(Outcome::SignInFailed(error));
                        view.pending_focus = Some(view.focus.get(CONNECT_FOCUS, id.get(), cx));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Stop waiting for the browser for `destination`.
    pub(super) fn cancel_sign_in(
        &mut self,
        destination: DestinationId,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(link) = self.accounts.links.get_mut(&destination) {
            // The wait ends with `Cancelled`, which resets the line.
            link.waiting = None;
        }
        cx.notify();
    }

    /// Ask the platform for a fresh token for `destination`.
    pub(super) fn refresh_account(&mut self, destination: Destination, cx: &mut Context<'_, Self>) {
        self.run_account_action(destination, Busy::Refreshing, cx);
    }

    /// Revoke and forget the account of `destination`.
    pub(super) fn disconnect_account(
        &mut self,
        destination: Destination,
        cx: &mut Context<'_, Self>,
    ) {
        self.run_account_action(destination, Busy::Disconnecting, cx);
    }

    fn run_account_action(
        &mut self,
        destination: Destination,
        action: Busy,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(links) = links_of(cx) else {
            return;
        };
        let link = self.accounts.links.entry(destination.id).or_default();
        if link.busy.is_some() {
            return;
        }
        link.busy = Some(action);
        link.outcome = None;
        cx.notify();
        let id = destination.id;
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_executor()
                .spawn(async move {
                    if action == Busy::Refreshing {
                        links.refresh(&destination).map(|()| None)
                    } else {
                        links.unlink(&destination).map(Some)
                    }
                })
                .await;
            this.update(cx, |view, cx| {
                let link = view.accounts.links.entry(id).or_default();
                link.busy = None;
                let (outcome, linked) = match (action, done) {
                    (_, Ok(None)) => (Outcome::Refreshed, true),
                    (_, Ok(Some(Revocation::Revoked | Revocation::NothingToRevoke))) => {
                        (Outcome::Revoked, false)
                    }
                    (_, Ok(Some(Revocation::NotSupported | Revocation::Failed(_)))) => {
                        (Outcome::ForgottenHere, false)
                    }
                    (Busy::Refreshing, Err(OAuthError::RelinkRequired | OAuthError::NotLinked)) => {
                        (Outcome::Relink, false)
                    }
                    (Busy::Refreshing, Err(OAuthError::NotRenewable)) => {
                        (Outcome::NotRenewable, true)
                    }
                    (Busy::Refreshing, Err(error)) => (Outcome::RefreshFailed(error), true),
                    (_, Err(error)) => (Outcome::DisconnectFailed(error), true),
                };
                link.linked = Some(linked);
                if !linked {
                    link.scope = None;
                }
                link.outcome = Some(outcome);
                let focus = if linked { REFRESH_FOCUS } else { CONNECT_FOCUS };
                view.pending_focus = Some(view.focus.get(focus, id.get(), cx));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The lines of the destinations of `platform`, or what stands in
    /// their place.
    pub(super) fn destination_lines(
        &mut self,
        platform: &PlatformInfo,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let destinations: Vec<Destination> =
            self.accounts.of_platform(platform.id).cloned().collect();
        let mut lines = div()
            .flex()
            .flex_col()
            .gap(px(spacing::XS))
            // Under the platform's name, its buttons under the platform's.
            .pl(px(spacing::M + BADGE + spacing::M))
            .pr(px(spacing::M));
        match &self.accounts.listing {
            Listing::Unread | Listing::Reading => {
                return lines
                    .child(note(text(Key::AccountsWorking, language), palette))
                    .into_any_element();
            }
            Listing::Failed(error) => {
                return lines
                    .child(error_note(
                        format!("accounts-read-{}", platform.id),
                        fill(Key::AccountsReadFailed, language, &[("error", error)]),
                        palette,
                    ))
                    .into_any_element();
            }
            Listing::Read(_) => {}
        }
        // Connect on the platform's row adds one.
        if destinations.is_empty() && adds_channel(links_of(cx).as_ref(), platform) {
            return div().into_any_element();
        }
        if destinations.is_empty() {
            return lines
                .child(note(text(Key::AccountsNoDestination, language), palette))
                .into_any_element();
        }
        for destination in &destinations {
            lines =
                lines.child(self.destination_line(destination, platform, language, palette, cx));
        }
        lines.into_any_element()
    }

    fn destination_line(
        &mut self,
        destination: &Destination,
        platform: &PlatformInfo,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement {
        let link = self.accounts.links.entry(destination.id).or_default();
        let status = status_text(link, language);
        let outcome = link.outcome.as_ref().map(|outcome| {
            (
                outcome_text(outcome, platform.name, language),
                is_failure(outcome),
            )
        });
        let state = (link.busy, link.linked);
        let actions = self.destination_actions(destination, platform, state, language, palette, cx);
        let id = destination.id.get();
        div()
            .id(("account-destination", id))
            .role(Role::ListItem)
            .aria_label(destination.channel.clone())
            .flex()
            .items_center()
            .gap(px(spacing::M))
            .py(px(spacing::XS))
            .child(destination_words(destination, status, outcome, palette))
            .child(actions)
    }

    /// The buttons of a destination's line, for its `(busy, linked)`
    /// state.
    fn destination_actions(
        &mut self,
        destination: &Destination,
        platform: &PlatformInfo,
        state: (Option<Busy>, Option<bool>),
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let names = [
            ("channel", destination.channel.as_str()),
            ("platform", platform.name),
        ];
        let specs: Vec<ButtonSpec> = match state {
            (Some(Busy::SigningIn), _) => vec![ButtonSpec {
                focus: CANCEL_FOCUS,
                label: text(Key::AccountsCancelSignIn, language),
                name: fill(Key::AccountsCancelName, language, &names),
                on_click: |view, destination, cx| view.cancel_sign_in(destination.id, cx),
            }],
            (Some(_), _) | (None, None) => Vec::new(),
            (None, Some(true)) => vec![
                ButtonSpec {
                    focus: REFRESH_FOCUS,
                    label: text(Key::AccountsRefresh, language),
                    name: fill(Key::AccountsRefreshName, language, &names),
                    on_click: Self::refresh_account,
                },
                ButtonSpec {
                    focus: DISCONNECT_FOCUS,
                    label: text(Key::AccountsDisconnect, language),
                    name: fill(Key::AccountsDisconnectName, language, &names),
                    on_click: Self::disconnect_account,
                },
            ],
            (None, Some(false)) => vec![ButtonSpec {
                focus: CONNECT_FOCUS,
                label: text(Key::AccountsConnect, language),
                name: fill(Key::AccountsConnectChannel, language, &names),
                on_click: Self::connect_account,
            }],
        };
        let id = destination.id.get();
        let mut actions = div()
            .debug_selector(|| format!("account-actions-{id}"))
            .flex()
            .items_center()
            .gap(px(spacing::S));
        for spec in specs {
            actions = actions.child(self.account_button(spec, destination, palette, cx));
        }
        actions
    }

    fn account_button(
        &mut self,
        spec: ButtonSpec,
        destination: &Destination,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement {
        let ButtonSpec {
            focus,
            label,
            name,
            on_click,
        } = spec;
        let index = destination.id.get();
        let handle = self.focus.get(focus, index, cx);
        let destination = destination.clone();
        self.focusable(
            button((focus, index), label, ButtonKind::Secondary, false, palette),
            &handle,
            radius::MD,
            palette,
        )
        .aria_label(name)
        .on_click(cx.listener(move |view, _, _, cx| on_click(view, destination.clone(), cx)))
    }
}

/// A button of a destination's line.
struct ButtonSpec {
    /// Its focus name.
    focus: &'static str,
    /// What it says.
    label: &'static str,
    /// Its accessible name, naming the destination.
    name: String,
    /// What a click does.
    on_click: fn(&mut SettingsView, Destination, &mut Context<'_, SettingsView>),
}

/// The channel of a destination's line, what its account is and what its
/// last action ended with (`said`, and whether it failed).
fn destination_words(
    destination: &Destination,
    status: String,
    outcome: Option<(String, bool)>,
    palette: &Palette,
) -> gpui::Div {
    let id = destination.id.get();
    let words = div()
        .debug_selector(|| format!("account-words-{id}"))
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .truncate()
                .child(destination.channel.clone()),
        )
        .child(
            div()
                .id(("account-status", id))
                .role(Role::Status)
                .text_size(px(font_size::CAPTION))
                .text_color(palette.text_faint)
                .child(status),
        );
    match outcome {
        None => words,
        Some((said, true)) => {
            words.child(error_note(format!("account-outcome-{id}"), said, palette))
        }
        Some((said, false)) => words.child(
            div()
                .id(("account-outcome", id))
                .role(Role::Status)
                .text_size(px(font_size::CAPTION))
                .child(said),
        ),
    }
}

/// Whether `links` offers a sign-in on `platform`.
pub(super) fn offers(links: Option<&Arc<AccountLinks>>, platform: &PlatformInfo) -> bool {
    links.is_some_and(|links| links.offers(&PlatformId::new(platform.id)))
}

#[cfg(test)]
#[path = "account_links_tests.rs"]
pub(super) mod tests;
