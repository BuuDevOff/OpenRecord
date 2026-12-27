//! Adding a channel by signing in, on the Accounts page (ADR-0370).
//!
//! Where the platform's API gives the stream key, Connect on the
//! platform's row opens its sign-in page in the browser, then the channel
//! appears among the destinations with its server and key: nothing to
//! copy. The wait, the reading of the key and the saving run on the
//! background executor; leaving the page cancels a sign-in that waits.
//! Neither the key nor the authorization URL is drawn or logged.
//!
//! TikTok and Instagram give no key to a desktop app. Their rows open the
//! page of theirs that shows it, and the form it is pasted into.

use std::sync::Arc;

use gpui::{div, prelude::*, AnyElement, Context, FontWeight, Role, Window};
use openrecord_application::cancellation::{cancellation_pair, Canceller};
use openrecord_application::ports::destinations::channels::ChannelReadError;
use openrecord_application::ports::oauth::OAuthError;
use openrecord_application::services::oauth::accounts::{
    AccountLinks, AddChannelError, AddedChannel,
};
use openrecord_domain::platform::{PlatformId, PlatformInfo};

use super::super::shell::Shell;
use super::account_links::{links_of, Listing};
use super::page::error_note;
use super::{SettingsCategory, SettingsView};
use crate::components::{button, glass_panel, platform_badge, section_header, ButtonKind};
use crate::locale::{fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// Focus names of a platform row's controls.
pub(super) const ADD_FOCUS: &str = "account-add-channel";
pub(super) const CANCEL_ADD_FOCUS: &str = "account-cancel-channel";
pub(super) const KEY_PAGE_FOCUS: &str = "account-key-page";
const PASTE_FOCUS: &str = "account-paste-key";
/// Name of the button that says a platform has its account.
const CONNECTED: &str = "account-connected";

/// The platforms of the first steps, in their order.
const WELCOMED: [&str; 5] = ["twitch", "youtube", "kick", "tiktok", "instagram"];

/// Side of the platform badge in a row.
const BADGE: f32 = 32.0;
/// Narrowest the words of a row are drawn beside its buttons.
const WORDS_MIN: f32 = 240.0;

/// A sign-in that adds a channel, on one platform.
#[derive(Debug, Default)]
pub(super) struct Adding {
    /// Whether it runs.
    pub busy: bool,
    /// What the last one ended with, and whether it failed.
    pub said: Option<(String, bool)>,
    /// Cancels the wait for the browser; dropping it does too.
    waiting: Option<Canceller>,
}

impl Adding {
    /// Stop waiting for the browser.
    pub(super) fn cancel(&mut self) {
        self.waiting = None;
    }
}

/// Whether Connect on the row of `platform` adds its channel.
pub(super) fn adds_channel(links: Option<&Arc<AccountLinks>>, platform: &PlatformInfo) -> bool {
    links.is_some_and(|links| links.adds_channels(&PlatformId::new(platform.id)))
}

/// What the row says once a sign-in ended, and whether it failed; `None`
/// after a cancel.
fn ending(
    done: Result<AddedChannel, AddChannelError>,
    platform: &PlatformInfo,
    language: Language,
) -> Option<(String, bool)> {
    let on = [("platform", platform.name)];
    Some(match done {
        Ok(added) => {
            let key = if added.known {
                Key::AccountsChannelUpdated
            } else {
                Key::AccountsChannelAdded
            };
            (fill(key, language, &[("channel", &added.channel)]), false)
        }
        Err(AddChannelError::SignIn(OAuthError::Cancelled)) => return None,
        Err(AddChannelError::Channel(ChannelReadError::NotAllowed)) => {
            (fill(Key::AccountsCannotStream, language, &on), true)
        }
        Err(AddChannelError::Channel(ChannelReadError::NoChannel)) => {
            (fill(Key::AccountsNoChannel, language, &on), true)
        }
        Err(error) => {
            let why = [("error", &*error.to_string())];
            (fill(Key::AccountsSignInFailed, language, &why), true)
        }
    })
}

impl SettingsView {
    /// Sign in on `platform` and add the channel of the account.
    pub(super) fn add_channel(
        &mut self,
        platform: &'static PlatformInfo,
        cx: &mut Context<'_, Self>,
    ) {
        let (Some(links), Some(destinations)) = (
            links_of(cx),
            cx.try_global::<UiServices>()
                .map(|services| Arc::clone(&services.destination_service)),
        ) else {
            return;
        };
        let index = self.platform_index(platform);
        let adding = self.accounts.adding.entry(platform.id).or_default();
        if adding.busy {
            return;
        }
        let id = PlatformId::new(platform.id);
        let (canceller, token) = cancellation_pair();
        *adding = Adding {
            busy: true,
            said: None,
            waiting: Some(canceller),
        };
        self.pending_focus = Some(self.focus.get(CANCEL_ADD_FOCUS, index, cx));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let background = cx.background_executor().clone();
            let (starting, on) = (Arc::clone(&links), id.clone());
            let started = background
                .spawn(async move { starting.begin_channel(&on) })
                .await;
            let done = match started {
                Ok(_) if token.is_cancelled() => Err(OAuthError::Cancelled.into()),
                Ok(pending) => {
                    cx.update(|cx| cx.open_url(pending.authorization_url()));
                    background
                        .spawn(async move {
                            links.add_channel(pending, &id, &destinations, Some(&token))
                        })
                        .await
                }
                Err(error) => Err(error.into()),
            };
            this.update(cx, |view, cx| {
                if let Ok(added) = &done {
                    view.accounts.links.remove(&added.destination);
                    // Both lists are read again: the channel is in them.
                    view.accounts.listing = Listing::Unread;
                    view.destinations.wrote();
                }
                let language = crate::locale::language(cx);
                view.accounts.adding.insert(
                    platform.id,
                    Adding {
                        said: ending(done, platform, language),
                        ..Adding::default()
                    },
                );
                view.pending_focus = Some(view.focus.get(ADD_FOCUS, index, cx));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The place of `platform` in the catalog, which numbers its controls.
    fn platform_index(&self, platform: &PlatformInfo) -> u64 {
        let place = self.catalog.iter().position(|p| p.id == platform.id);
        place
            .and_then(|p| u64::try_from(p).ok())
            .unwrap_or(u64::MAX)
    }

    /// Connect on the row of `platform`, or Cancel while its sign-in
    /// waits for the browser.
    pub(super) fn add_channel_button(
        &mut self,
        platform: &'static PlatformInfo,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let index = self.platform_index(platform);
        let busy = self
            .accounts
            .adding
            .get(platform.id)
            .is_some_and(|a| a.busy);
        let name = [("platform", platform.name), ("channel", platform.name)];
        let (focus, label, named, kind) = if busy {
            (
                CANCEL_ADD_FOCUS,
                Key::AccountsCancelSignIn,
                Key::AccountsCancelName,
                ButtonKind::Quiet,
            )
        } else {
            (
                ADD_FOCUS,
                Key::AccountsConnect,
                Key::AccountsConnectName,
                ButtonKind::Primary,
            )
        };
        let handle = self.focus.get(focus, index, cx);
        self.focusable(
            button((focus, index), text(label, language), kind, false, palette),
            &handle,
            radius::MD,
            palette,
        )
        .aria_label(fill(named, language, &name))
        .on_click(cx.listener(move |view, _, _, cx| {
            if busy {
                // The wait ends with `Cancelled`, which resets the row.
                if let Some(adding) = view.accounts.adding.get_mut(platform.id) {
                    adding.cancel();
                }
            } else {
                view.add_channel(platform, cx);
            }
        }))
        .into_any_element()
    }

    /// Whether `platform` has an account: one just signed in to, or one
    /// linked to a destination before.
    fn is_connected(&self, platform: &PlatformInfo) -> bool {
        let adding = self.accounts.adding.get(platform.id);
        if adding.is_some_and(|adding| adding.busy) {
            return false;
        }
        adding.is_some_and(|adding| matches!(adding.said, Some((_, false))))
            || self.accounts.of_platform(platform.id).any(|destination| {
                let link = self.accounts.links.get(&destination.id);
                link.is_some_and(|link| link.linked == Some(true))
            })
    }

    /// In place of Connect on the first steps, once `platform` has an
    /// account: grey, and it does nothing. It keeps the focus of the button
    /// it replaces, so the keyboard stays where it was.
    fn connected_button(
        &mut self,
        platform: &'static PlatformInfo,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let index = self.platform_index(platform);
        let handle = self.focus.get(ADD_FOCUS, index, cx);
        self.focusable(
            button(
                (CONNECTED, index),
                text(Key::AccountsConnected, language),
                ButtonKind::Secondary,
                true,
                palette,
            ),
            &handle,
            radius::MD,
            palette,
        )
        .debug_selector(move || format!("{CONNECTED}-{}", platform.id))
        .aria_label(fill(
            Key::AccountsConnectedName,
            language,
            &[("platform", platform.name)],
        ))
        .into_any_element()
    }

    /// What the row of `platform` says of its sign-in, if anything.
    pub(super) fn adding_words(
        &self,
        platform: &PlatformInfo,
        language: Language,
        palette: &Palette,
    ) -> Option<AnyElement> {
        let adding = self.accounts.adding.get(platform.id)?;
        let said = if adding.busy {
            text(Key::AccountsWaiting, language).to_owned()
        } else {
            let (said, failed) = adding.said.clone()?;
            if failed {
                let id = format!("account-adding-{}", platform.id);
                return Some(error_note(id, said, palette).into_any_element());
            }
            said
        };
        Some(
            div()
                .id(format!("account-adding-{}", platform.id))
                .role(Role::Status)
                .text_size(px(font_size::CAPTION))
                .child(said)
                .into_any_element(),
        )
    }

    /// The platforms that show their key on a page of their own, or
    /// `None` when the catalog has none.
    pub(super) fn key_pages(
        &mut self,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<AnyElement> {
        let listed: Vec<(&'static PlatformInfo, &'static str)> = self
            .catalog
            .iter()
            .filter_map(|platform| Some((platform, platform.key_page()?)))
            .collect();
        if listed.is_empty() {
            return None;
        }
        let mut rows = div()
            .id("key-page-list")
            .role(Role::List)
            .aria_label(text(Key::AccountsKeyPages, language))
            .flex()
            .flex_col()
            .gap(px(spacing::S));
        for (platform, page) in listed {
            rows = rows.child(self.key_page_row(platform, page, language, palette, cx));
        }
        Some(
            glass_panel(palette)
                .child(section_header(
                    text(Key::AccountsKeyPages, language),
                    None,
                    palette,
                ))
                .child(rows)
                .into_any_element(),
        )
    }

    /// Open the form a stream key of `platform` is pasted into, leaving the
    /// first steps for it when they are open.
    pub(super) fn paste_key(&mut self, platform: &PlatformInfo, cx: &mut Context<'_, Self>) {
        self.select(SettingsCategory::Destinations, cx);
        self.open_add(platform, cx);
        let shell = self.shell.clone();
        cx.defer(move |cx| {
            let _ = shell.update(cx, Shell::welcome_to_settings);
        });
    }

    /// The channels of the first steps (ADR-0373): a row for each platform
    /// of [`WELCOMED`], as on the Accounts page, and whether one of them can
    /// be signed in to.
    pub(in crate::views) fn welcome_channels(
        &mut self,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> (bool, AnyElement) {
        // This view is not drawn meanwhile, and its rows ask for the focus.
        if let Some(focus) = self.pending_focus.take() {
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
        self.visible_focus = window
            .last_input_was_keyboard()
            .then(|| window.focused(cx))
            .flatten();
        let language = crate::locale::language(cx);
        let links = links_of(cx);
        if let Some(links) = &links {
            self.read_account_links(links, cx);
        }
        let mut signs_in = false;
        let mut rows = div()
            .id("welcome-channel-list")
            .role(Role::List)
            .aria_label(text(Key::AccountsPlatforms, language))
            .flex()
            .flex_col()
            .gap(px(spacing::S));
        for id in WELCOMED {
            let Some(platform) = self.catalog.iter().find(|platform| platform.id == id) else {
                continue;
            };
            let row = if adds_channel(links.as_ref(), platform) {
                signs_in = true;
                let connect = if self.is_connected(platform) {
                    self.connected_button(platform, language, palette, cx)
                } else {
                    self.add_channel_button(platform, language, palette, cx)
                };
                self.welcome_row(platform, connect, language, palette)
            } else if let Some(page) = platform.key_page() {
                self.key_page_row(platform, page, language, palette, cx)
                    .into_any_element()
            } else {
                let paste = self.paste_button(platform, language, palette, cx);
                self.welcome_row(platform, paste, language, palette)
            };
            rows = rows.child(
                div()
                    .rounded(px(radius::MD))
                    .bg(palette.panel)
                    .border_1()
                    .border_color(palette.border)
                    .child(row),
            );
        }
        (signs_in, rows.into_any_element())
    }

    /// A platform with one button, and what its sign-in came to.
    fn welcome_row(
        &self,
        platform: &PlatformInfo,
        action: AnyElement,
        language: Language,
        palette: &Palette,
    ) -> AnyElement {
        div()
            .id(("welcome-channel", self.platform_index(platform)))
            .role(Role::ListItem)
            .aria_label(platform.name)
            .flex()
            .items_center()
            .gap(px(spacing::M))
            .px(px(spacing::M))
            .py(px(spacing::S))
            .child(platform_badge(platform, BADGE))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().font_weight(FontWeight::MEDIUM).child(platform.name))
                    .children(self.adding_words(platform, language, palette)),
            )
            .child(action)
            .into_any_element()
    }

    /// The button that opens the form a key is pasted into.
    fn paste_button(
        &mut self,
        platform: &'static PlatformInfo,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let index = self.platform_index(platform);
        let focus = self.focus.get(PASTE_FOCUS, index, cx);
        let label = text(Key::AccountsUseKeyButton, language);
        self.focusable(
            button(
                (PASTE_FOCUS, index),
                label,
                ButtonKind::Secondary,
                false,
                palette,
            ),
            &focus,
            radius::MD,
            palette,
        )
        .debug_selector(move || format!("{PASTE_FOCUS}-{}", platform.id))
        .aria_label(fill(
            Key::AccountsUseKeyName,
            language,
            &[("platform", platform.name)],
        ))
        .on_click(cx.listener(move |view, _, _, cx| view.paste_key(platform, cx)))
        .into_any_element()
    }

    fn key_page_row(
        &mut self,
        platform: &'static PlatformInfo,
        page: &'static str,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement {
        let index = self.platform_index(platform);
        let name = [("platform", platform.name)];
        let open = self.focus.get(KEY_PAGE_FOCUS, index, cx);
        let open = self
            .focusable(
                button(
                    (KEY_PAGE_FOCUS, index),
                    text(Key::AccountsOpenKeyPage, language),
                    ButtonKind::Primary,
                    false,
                    palette,
                ),
                &open,
                radius::MD,
                palette,
            )
            .aria_label(fill(Key::AccountsOpenKeyPageName, language, &name))
            .on_click(cx.listener(move |_, _, _, cx| cx.open_url(page)));
        let paste = self.paste_button(platform, language, palette, cx);
        let why = match platform.id {
            "tiktok" => Key::AccountsTikTokKey,
            _ => Key::AccountsInstagramKey,
        };
        div()
            .id(("key-page", index))
            .role(Role::ListItem)
            .aria_label(platform.name)
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(spacing::M))
            .px(px(spacing::M))
            .py(px(spacing::S))
            .child(platform_badge(platform, BADGE))
            .child(
                // With less room, the buttons go under the words.
                div()
                    .flex_1()
                    .min_w(px(WORDS_MIN))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(div().font_weight(FontWeight::MEDIUM).child(platform.name))
                    .child(
                        div()
                            .text_size(px(font_size::CAPTION))
                            .text_color(palette.text_faint)
                            .child(text(why, language)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(spacing::S))
                    .child(paste)
                    .child(open),
            )
    }
}

#[cfg(test)]
#[path = "account_channels_tests.rs"]
mod tests;
