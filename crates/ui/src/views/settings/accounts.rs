//! The Accounts page: the platforms of the catalog that offer sign-in.
//! When this build offers a sign-in on a platform (`account_links.rs`,
//! ADR-0253), each of its destinations can connect an account, and
//! Connect on the platform adds the account's channel where its API gives
//! the key (`account_channels.rs`, ADR-0370); otherwise
//! the platform's Connect button is disabled and says why. Platforms that
//! also take a stream key offer that way too.

use crate::views::settings::page::{category_header, section_title, settings_panel};
use std::sync::Arc;

use gpui::{div, prelude::*, AnyElement, Context, FontWeight, Role};
use openrecord_application::services::oauth::accounts::AccountLinks;
use openrecord_domain::platform::{AuthMethod, PlatformInfo};

use super::account_channels::adds_channel;
use super::account_links::{links_of, offers};
use super::destinations::catalog::{auth_label, category_label, is_custom};
use super::page::{column, page_note};
use super::{SettingsCategory, SettingsView};
use crate::components::{button, platform_badge, ButtonKind};
use crate::locale::{self, fill, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// Height of a platform row.
const ROW_HEIGHT: f32 = 56.0;
/// Side of the platform badge in a row.
pub(super) const BADGE: f32 = 32.0;

/// The platforms of `catalog` that offer sign-in, in catalog order.
pub(super) fn sign_in_platforms(catalog: &'static [PlatformInfo]) -> Vec<&'static PlatformInfo> {
    catalog
        .iter()
        .filter(|platform| !is_custom(platform))
        .filter(|platform| platform.offers_sign_in())
        .collect()
}

/// What a platform's line says under its name: its category and how it
/// signs in.
fn kind_text(platform: &PlatformInfo, language: Language) -> String {
    let auth = if platform.auth == AuthMethod::OAuth {
        text(Key::AccountsSignInOnly, language)
    } else {
        // Also a platform that streams with a key and signs in for its
        // chat (ADR-0305).
        auth_label(AuthMethod::OAuthOrStreamKey, language)
    };
    fill(
        Key::AccountsKind,
        language,
        &[
            ("category", category_label(platform.category, language)),
            ("auth", auth),
        ],
    )
}

/// Why the Connect button of `platform` is disabled, or `None` when its
/// destinations connect on their own lines because `links` offers a
/// sign-in on it.
fn why_no_connect(
    links: Option<&Arc<AccountLinks>>,
    platform: &PlatformInfo,
    language: Language,
) -> Option<&'static str> {
    if offers(links, platform) {
        None
    } else if links.is_some() {
        Some(text(Key::AccountsNotSetUp, language))
    } else {
        Some(text(Key::AccountsNotYet, language))
    }
}

/// What the page says under its title: how Connect signs in when a listed
/// platform offers a sign-in, else that none is set up, or that this
/// build has no sign-in. The browser is named only where a Connect can
/// open it.
pub(super) fn page_note_key(links: Option<&Arc<AccountLinks>>, platforms: &[&PlatformInfo]) -> Key {
    if platforms.iter().any(|platform| offers(links, platform)) {
        Key::AccountsBrowserNote
    } else if links.is_some() {
        Key::AccountsNoneSetUp
    } else {
        Key::AccountsUnavailable
    }
}

impl SettingsView {
    pub(super) fn render_accounts(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let category = SettingsCategory::Accounts;
        let language = locale::language(cx);
        let platforms = sign_in_platforms(self.catalog);
        let links = links_of(cx);
        if let Some(links) = &links {
            self.read_account_links(links, cx);
        }
        let page_says = page_note_key(links.as_ref(), &platforms);
        let panel = settings_panel(palette).child(section_title(
            text(Key::AccountsPlatforms, language),
            (!platforms.is_empty()).then(|| platforms.len().to_string().into()),
            palette,
        ));
        let panel = if platforms.is_empty() {
            panel.child(
                div()
                    .text_color(palette.text_muted)
                    .child(text(Key::AccountsNone, language)),
            )
        } else {
            let mut rows = div()
                .id("account-list")
                .role(Role::List)
                .aria_label(text(Key::AccountsPlatforms, language))
                .flex()
                .flex_col()
                .gap(px(2.0));
            for (index, platform) in platforms.into_iter().enumerate() {
                rows = rows.child(self.account_row(index, platform, language, palette, cx));
                if offers(links.as_ref(), platform) {
                    rows = rows.child(self.destination_lines(platform, language, palette, cx));
                }
            }
            panel.child(rows)
        };
        column()
            .child(category_header(category, language, palette))
            .wide(page_note(text(page_says, language), palette))
            .child(panel)
            .children(self.key_pages(language, palette, cx))
            .into_any_element()
    }

    fn account_row(
        &mut self,
        index: usize,
        platform: &'static PlatformInfo,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement {
        let name = [("platform", platform.name)];
        // Where this build offers a sign-in, each destination connects on
        // its own line; elsewhere the button says why it cannot.
        let why_not = why_no_connect(links_of(cx).as_ref(), platform, language);
        let connect = why_not.map(|why_not| {
            button(
                ("connect-account", index),
                text(Key::AccountsConnect, language),
                ButtonKind::Secondary,
                true,
                palette,
            )
            .aria_label(fill(Key::AccountsConnectName, language, &name))
            .aria_description(why_not)
        });
        let mut actions = div().flex().items_center().gap(px(spacing::S));
        if platform.auth != AuthMethod::OAuth {
            let focus = self.focus.get(
                "use-stream-key",
                u64::try_from(index).unwrap_or(u64::MAX),
                cx,
            );
            let platform = *platform;
            actions = actions.child(
                self.focusable(
                    button(
                        ("use-stream-key", index),
                        text(Key::AccountsUseKeyButton, language),
                        ButtonKind::Secondary,
                        false,
                        palette,
                    ),
                    &focus,
                    radius::MD,
                    palette,
                )
                .aria_label(fill(Key::AccountsUseKeyName, language, &name))
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.select(SettingsCategory::Destinations, cx);
                    view.open_add(&platform, cx);
                })),
            );
        }
        let links = links_of(cx);
        if adds_channel(links.as_ref(), platform) {
            actions = actions.child(self.add_channel_button(platform, language, palette, cx));
        }
        let adding = self.adding_words(platform, language, palette);
        div()
            .id(("account", index))
            .role(Role::ListItem)
            .aria_label(platform.name)
            .flex()
            .items_center()
            .gap(px(spacing::M))
            .min_h(px(ROW_HEIGHT))
            .px(px(spacing::M))
            .py(px(spacing::S))
            .child(platform_badge(platform, BADGE))
            .child(
                div()
                    .debug_selector(|| format!("platform-words-{}", platform.id))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .child(platform.name),
                    )
                    .child(
                        div()
                            .text_size(px(font_size::CAPTION))
                            .text_color(palette.text_faint)
                            .truncate()
                            .child(kind_text(platform, language)),
                    )
                    .children(adding),
            )
            .child(
                div()
                    .debug_selector(|| format!("platform-actions-{}", platform.id))
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap(px(spacing::XS))
                    .child(actions.children(connect))
                    .children(why_not.map(|why_not| {
                        div()
                            .text_size(px(font_size::CAPTION))
                            .text_color(palette.text_faint)
                            .child(why_not)
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::platform::{CUSTOM_ID, PLATFORMS};

    use super::*;
    use crate::views::settings::test_catalog::CATALOG;

    #[test]
    fn only_platforms_offering_sign_in_are_listed() {
        let ids: Vec<&str> = sign_in_platforms(CATALOG).iter().map(|p| p.id).collect();
        assert_eq!(
            ids,
            [
                "test-02",
                "test-04",
                "test-emission",
                "test-10",
                "test-12",
                "test-14",
                "test-16",
                "test-21",
                "test-23",
                "test-26"
            ]
        );
    }

    /// Holds whatever the real catalog contains, so it keeps passing when
    /// the catalog grows. With today's catalog (the custom server only)
    /// the list is empty.
    #[test]
    fn the_real_catalog_lists_sign_in_platforms_only() {
        let listed = sign_in_platforms(PLATFORMS);
        assert!(listed
            .iter()
            .all(|platform| platform.id != CUSTOM_ID && platform.offers_sign_in()));
        let expected = PLATFORMS
            .iter()
            .filter(|platform| platform.offers_sign_in())
            .count();
        assert_eq!(listed.len(), expected);
    }

    /// The line under a platform's name gives way to its buttons and is
    /// cut: the two are held, together, to a length seen whole in the
    /// narrowest column.
    #[test]
    fn what_a_platform_says_leaves_room_for_its_button() {
        const MOST: usize = 56;
        for language in Language::ALL {
            let button = text(Key::AccountsUseKeyButton, language).chars().count();
            for platform in PLATFORMS
                .iter()
                .filter(|platform| platform.offers_sign_in())
            {
                let line = kind_text(platform, language);
                let length = line.chars().count() + button;
                assert!(length <= MOST, "{language:?}, {length}: {line}");
            }
        }
    }
}
