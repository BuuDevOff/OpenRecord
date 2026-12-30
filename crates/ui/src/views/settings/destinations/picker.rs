//! Step 1 of adding a destination: a searchable grid of platforms,
//! filtered by category. Platforms that only offer sign-in are shown
//! dimmed and cannot be picked; the custom server always comes last.

use crate::views::settings::page::settings_panel;
use std::rc::Rc;

use gpui::{div, prelude::*, Context, Div, FontWeight, KeyDownEvent, Role, SharedString, Stateful};
use openrecord_domain::platform::{AuthMethod, PlatformCategory, PlatformInfo, PLUGIN};

use super::catalog::{
    auth_label, category_counts, category_label, is_custom, is_selectable, name_of, offers_plugin,
    platform_count, visible,
};
use super::Flow;
use crate::components::{button, platform_badge, segmented, ButtonKind, OnChange};
use crate::locale::{say, say_with, Key};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};
use crate::views::settings::page::{
    column, header_with_action, note, page_header, Page, MAX_WIDTH,
};
use crate::views::settings::SettingsView;

/// Gap between tiles.
const TILE_GAP: f32 = 8.0;
/// Width of a platform tile: three fill the panel of the widest page,
/// inside its 1 px border and its padding, 226 px.
const TILE_WIDTH: f32 = (MAX_WIDTH - 2.0 * (1.0 + spacing::M) - 2.0 * TILE_GAP) / 3.0;
/// Height of a platform tile.
const TILE_HEIGHT: f32 = 72.0;
/// Side of the platform badge on a tile.
const BADGE: f32 = 40.0;
/// Opacity of a platform that cannot be picked, as for disabled buttons.
const DISABLED_OPACITY: f32 = 0.45;

impl SettingsView {
    pub(super) fn render_picker(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Page {
        let Flow::Picker(picker) = &self.destinations.flow else {
            return column();
        };
        let search = picker.search.clone();
        let category = picker.category;
        let query = search.read(cx).text().trim().to_owned();
        let catalog = self.catalog;
        let mut shown = visible(catalog, &query, category);
        let counts = category_counts(catalog);

        let cancel_focus = self.focus.get("cancel-picker", 0, cx);
        let cancel = self
            .focusable(
                button(
                    "cancel-picker",
                    say(Key::DestCancel),
                    ButtonKind::Quiet,
                    false,
                    palette,
                ),
                &cancel_focus,
                radius::MD,
                palette,
            )
            .on_click(cx.listener(|view, _, _, cx| view.close_destination_flow(cx)));

        let mut panel = settings_panel(palette)
            .id("platform-picker")
            .gap(px(spacing::M))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    view.close_destination_flow(cx);
                }
            }))
            .child(search);
        #[cfg(test)]
        {
            panel = panel.debug_selector(|| "platform-picker".to_owned());
        }
        if !counts.is_empty() {
            panel = panel.child(self.category_filter(&counts, category, palette, cx));
        }
        let caption = result_caption(&query, &shown, catalog, category);
        // A plugin comes last, before the custom server.
        let plugin = offers_plugin(&query, category, crate::locale::language(cx));
        if plugin {
            shown.insert(shown.len().saturating_sub(1), &PLUGIN);
        }
        // "No platform" would be said over the plugin that was looked for.
        let only_plugin = plugin && !query.is_empty() && shown.len() == 2;
        if let Some(caption) = caption.filter(|_| !only_plugin) {
            panel = panel.child(note(caption, palette));
        }
        if shown.iter().any(|platform| !is_selectable(platform)) {
            panel = panel.child(note(say(Key::DestDimmed), palette));
        }
        let mut grid = div()
            .id("platform-grid")
            .role(Role::List)
            .aria_label(say(Key::DestPlatforms))
            .flex()
            .flex_wrap()
            .gap(px(TILE_GAP));
        for platform in shown {
            let index = catalog
                .iter()
                .position(|entry| entry.id == platform.id)
                .unwrap_or(usize::MAX);
            grid = grid.child(self.tile(index, platform, palette, cx));
        }
        column()
            .child(header_with_action(
                page_header(say(Key::DestAdd), say(Key::DestPick), palette),
                cancel,
            ))
            .child(panel.child(grid))
    }

    /// The tile of `platform`, the `index`-th entry of the catalog.
    fn tile(
        &mut self,
        index: usize,
        platform: &PlatformInfo,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let selectable = is_selectable(platform);
        let language = crate::locale::language(cx);
        let category = category_label(platform.category, language);
        let detail = if is_custom(platform) {
            "RTMP, RTMPS, SRT, WHIP"
        } else if platform.is_plugin() {
            say(Key::DestPluginDetail)
        } else if platform.auth == AuthMethod::OAuth {
            crate::locale::text(crate::locale::Key::AccountsSignInOnly, language)
        } else {
            auth_label(platform.auth, language)
        };
        let tile = div()
            .id(("platform-tile", index))
            .role(Role::ListItem)
            .aria_label(name_of(platform))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing::M))
            .w(px(TILE_WIDTH))
            .h(px(TILE_HEIGHT))
            .px(px(spacing::M))
            .rounded(px(radius::MD))
            .border_1()
            .border_color(palette.border)
            .bg(palette.raised)
            .child(platform_badge(platform, BADGE))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .child(name_of(platform)),
                    )
                    .children((!platform.is_plugin()).then(|| caption(category, palette)))
                    .child(caption(detail, palette)),
            );
        if !selectable {
            return tile
                .aria_description(say(Key::DestSignInOnly))
                .opacity(DISABLED_OPACITY);
        }
        let focus = self.focus.get(
            "platform-tile",
            u64::try_from(index).unwrap_or(u64::MAX),
            cx,
        );
        let hover = palette.raised_hover;
        let platform = *platform;
        self.focusable(tile, &focus, radius::MD, palette)
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .on_click(cx.listener(move |view, _, _, cx| view.open_add(&platform, cx)))
    }
}

/// A one-line caption on a tile.
fn caption(text: &'static str, palette: &Palette) -> Div {
    div()
        .text_size(px(font_size::CAPTION))
        .text_color(palette.text_faint)
        .truncate()
        .child(text)
}

impl SettingsView {
    /// The segmented control over "All" and the categories present, with
    /// their counts: one Tab stop that arrow keys move through. Its seven
    /// labels can be wider than the panel of a small window, or of the
    /// widest page, so the options wrap onto a second row rather than run
    /// past the panel's edge.
    fn category_filter(
        &mut self,
        counts: &[(PlatformCategory, usize)],
        selected: Option<PlatformCategory>,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let language = crate::locale::language(cx);
        let mut labels: Vec<SharedString> = vec![say_with(
            Key::DestAllCategories,
            &[("count", &platform_count(self.catalog).to_string())],
        )
        .into()];
        labels.extend(counts.iter().map(|(category, count)| {
            format!("{} {count}", category_label(*category, language)).into()
        }));
        let categories: Vec<PlatformCategory> =
            counts.iter().map(|(category, _)| *category).collect();
        let index = selected
            .and_then(|selected| categories.iter().position(|c| *c == selected))
            .map_or(0, |position| position + 1);
        let this = cx.entity().downgrade();
        let on_select: OnChange<usize> = Rc::new(move |index, _window, cx| {
            let category = index
                .checked_sub(1)
                .and_then(|position| categories.get(position).copied());
            // The view only goes away with its window; nothing to do then.
            let _ = this.update(cx, |view, cx| view.set_picker_category(category, cx));
        });
        let focus = self.focus.get("platform-category", 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        segmented(
            "platform-category",
            &labels,
            index,
            &focus,
            ringed,
            palette,
            &on_select,
        )
        .aria_label(say(Key::DestCategories))
        .flex_wrap()
        .max_w_full()
    }
}

/// The line saying how many platforms match the search, or that none
/// does, or that the catalog is empty.
fn result_caption(
    query: &str,
    shown: &[&PlatformInfo],
    catalog: &[PlatformInfo],
    category: Option<PlatformCategory>,
) -> Option<String> {
    let in_scope = catalog
        .iter()
        .filter(|platform| !is_custom(platform))
        .filter(|platform| category.is_none_or(|category| platform.category == category))
        .count();
    if platform_count(catalog) == 0 {
        return Some(say(Key::DestNoPlatforms).to_owned());
    }
    if query.is_empty() {
        return None;
    }
    // The custom server is always shown and never counted.
    let matched = shown.iter().filter(|platform| !is_custom(platform)).count();
    Some(if matched == 0 {
        say_with(Key::DestNoMatch, &[("query", query)])
    } else {
        say_with(
            Key::DestMatches,
            &[
                ("matched", &matched.to_string()),
                ("total", &in_scope.to_string()),
                ("query", query),
            ],
        )
    })
}

#[cfg(test)]
mod tests {
    use openrecord_domain::platform::PLATFORMS;

    use super::*;
    use crate::views::settings::test_catalog::CATALOG;

    #[test]
    fn the_caption_counts_matches_within_the_filter() {
        let shown = visible(CATALOG, "test platform 2", None);
        assert_eq!(
            result_caption("test platform 2", &shown, CATALOG, None).as_deref(),
            Some("10 of 30 platforms match “test platform 2”.")
        );
        let gaming = Some(PlatformCategory::Gaming);
        let shown = visible(CATALOG, "live", gaming);
        assert_eq!(
            result_caption("live", &shown, CATALOG, gaming).as_deref(),
            Some("3 of 8 platforms match “live”.")
        );
        let shown = visible(CATALOG, "zzz", None);
        assert_eq!(
            result_caption("zzz", &shown, CATALOG, None).as_deref(),
            Some("No platform matches “zzz”. Try a custom server.")
        );
        assert_eq!(
            result_caption("", &visible(CATALOG, "", None), CATALOG, None),
            None
        );
    }

    #[test]
    fn an_empty_catalog_says_so() {
        let only_custom = &PLATFORMS[PLATFORMS.len() - 1..];
        assert!(
            result_caption("", &visible(only_custom, "", None), only_custom, None)
                .is_some_and(|caption| caption.starts_with("No platforms listed yet"))
        );
    }
}
