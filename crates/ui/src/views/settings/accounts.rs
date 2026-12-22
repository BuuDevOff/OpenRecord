//! The Accounts page: the platforms of the catalog that offer sign-in.
//! Sign-in is not built yet, so every Connect button is disabled and says
//! why; platforms that also take a stream key offer that way instead.

use gpui::{div, prelude::*, AnyElement, Context, FontWeight, Role};
use openrecord_domain::platform::{AuthMethod, PlatformInfo};

use super::destinations::catalog::{auth_label, category_label, is_custom};
use super::page::{column, page_header, page_note};
use super::{SettingsCategory, SettingsView};
use crate::components::{button, glass_panel, platform_badge, section_header, ButtonKind};
use crate::locale::{self, fill, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// Height of a platform row.
const ROW_HEIGHT: f32 = 56.0;
/// Side of the platform badge in a row.
const BADGE: f32 = 32.0;

/// The platforms of `catalog` that offer sign-in, in catalog order.
pub(super) fn sign_in_platforms(catalog: &[PlatformInfo]) -> Vec<&PlatformInfo> {
    catalog
        .iter()
        .filter(|platform| !is_custom(platform))
        .filter(|platform| {
            matches!(
                platform.auth,
                AuthMethod::OAuth | AuthMethod::OAuthOrStreamKey
            )
        })
        .collect()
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
        let panel = glass_panel(palette).child(section_header(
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
            }
            panel.child(rows)
        };
        column()
            .child(page_header(
                category.label_in(language),
                category.summary_in(language),
                palette,
            ))
            .child(page_note(text(Key::AccountsUnavailable, language), palette))
            .child(panel)
            .into_any_element()
    }

    fn account_row(
        &mut self,
        index: usize,
        platform: &PlatformInfo,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement {
        let name = [("platform", platform.name)];
        let connect = button(
            ("connect-account", index),
            text(Key::AccountsConnect, language),
            ButtonKind::Secondary,
            true,
            palette,
        )
        .aria_label(fill(Key::AccountsConnectName, language, &name))
        .aria_description(text(Key::AccountsNotYet, language));
        let mut actions = div().flex().items_center().gap(px(spacing::S));
        if platform.auth == AuthMethod::OAuthOrStreamKey {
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
                            .child(fill(
                                Key::AccountsKind,
                                language,
                                &[
                                    ("category", category_label(platform.category, language)),
                                    (
                                        "auth",
                                        if platform.auth == AuthMethod::OAuth {
                                            text(Key::AccountsSignInOnly, language)
                                        } else {
                                            auth_label(platform.auth, language)
                                        },
                                    ),
                                ],
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap(px(spacing::XS))
                    .child(actions.child(connect))
                    .child(
                        div()
                            .text_size(px(font_size::CAPTION))
                            .text_color(palette.text_faint)
                            .child(text(Key::AccountsNotYet, language)),
                    ),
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
            .all(|platform| platform.id != CUSTOM_ID && platform.auth != AuthMethod::StreamKey));
        let expected = PLATFORMS
            .iter()
            .filter(|platform| platform.auth != AuthMethod::StreamKey)
            .count();
        assert_eq!(listed.len(), expected);
    }
}
