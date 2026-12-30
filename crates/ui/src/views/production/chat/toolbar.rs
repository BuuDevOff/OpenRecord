//! The bar over the messages (ADR-0444): which platforms are listed, how
//! many chats are connected, and the two cards it opens, one to search and
//! filter, one for the pictures (ADR-0280).

use std::collections::BTreeSet;

use gpui::{
    div, prelude::*, App, Context, Div, ElementId, FontWeight, Role, SharedString, Stateful,
    Toggled, Window,
};
use openrecord_domain::chat::LinkFilter;

use super::draw::badge;
use super::{model, pictures, Card, ChatPanel};
use crate::components::{
    ghost_button, icon_button, kept_focus, motion, tab_stop, toggle, tooltip, IconName,
};
use crate::locale::{fill, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// Side of a platform's badge in its button.
const BADGE: f32 = 15.0;
/// Side of the mark that says a filter is on, and of the connection's dot.
const DOT: f32 = 6.0;

/// `button`, whose content is a glyph or a badge, named `label` by a
/// tooltip and to a screen reader, as a Tab stop.
pub(super) fn named(
    button: Stateful<Div>,
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    corner: f32,
    palette: &Palette,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let id = id.into();
    let label = label.into();
    let focus = kept_focus((id.clone(), "focus"), window, cx);
    let button = button.role(Role::Button).aria_label(label.clone());
    let button = tab_stop(button, id.clone(), corner, palette, window, cx);
    tooltip(button, (id, "tip"), label, &focus, palette, window, cx)
}

/// A small toggle in a row of choices.
fn chip(id: impl Into<ElementId>, on: bool, palette: &Palette) -> Stateful<Div> {
    ghost_button(id, on, false, palette)
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .text_size(px(font_size::CAPTION))
}

/// A card under the bar.
fn card(palette: &Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(spacing::S))
        .p(px(spacing::S))
        .rounded(px(radius::MD))
        .bg(palette.raised)
        .border_1()
        .border_color(palette.border)
}

impl ChatPanel {
    /// Whether something other than the platforms narrows the list.
    fn is_filtered(&self) -> bool {
        !self.filter.query().is_empty()
            || !self.filter.user().is_empty()
            || self.links != LinkFilter::Any
    }

    /// The bar and the card it opened, if any.
    pub(super) fn toolbar(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let platforms = self.platform_buttons(language, palette, window, cx);
        let state = self.connection(language, palette);
        let filtered = self.is_filtered();
        let search = icon_button(
            "chat-search",
            IconName::Search,
            self.card == Some(Card::Search),
            palette,
        )
        .debug_selector(|| "chat-search".to_owned())
        .relative()
        .on_click(cx.listener(|panel, _, window, cx| panel.open_search(window, cx)))
        .when(filtered, |button| {
            button.child(
                div()
                    .absolute()
                    .top(px(2.0))
                    .right(px(2.0))
                    .size(px(DOT))
                    .rounded_full()
                    .bg(palette.accent_text),
            )
        });
        let search_label = text(
            if filtered {
                Key::ChatSearchActive
            } else {
                Key::ChatSearchOpen
            },
            language,
        );
        let search = named(
            search,
            "chat-search",
            search_label,
            radius::SM,
            palette,
            window,
            cx,
        );
        let options = icon_button(
            "chat-options",
            IconName::More,
            self.card == Some(Card::Pictures),
            palette,
        )
        .debug_selector(|| "chat-options".to_owned())
        .on_click(cx.listener(|panel, _, _, cx| panel.toggle_card(Card::Pictures, cx)));
        let options = named(
            options,
            "chat-options",
            text(Key::ChatOptions, language),
            radius::SM,
            palette,
            window,
            cx,
        );
        let card = match self.card {
            Some(Card::Search) => Some((
                "chat-search-card",
                self.search_card(language, palette, window, cx),
            )),
            Some(Card::Pictures) => Some((
                "chat-pictures-card",
                self.pictures_card(language, palette, window, cx),
            )),
            None => None,
        };
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(spacing::S))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(spacing::XS))
                    .child(platforms)
                    .children(state)
                    .child(search)
                    .child(options),
            )
            .children(card.map(|(key, card)| motion::enter(card, key)))
    }

    /// One button for every platform together, then one a platform.
    fn platform_buttons(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let row = div()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .flex_wrap()
            .gap(px(2.0));
        let every = chip(
            "chat-platform-all",
            self.selected_platforms.is_empty(),
            palette,
        )
        .debug_selector(|| "chat-platform-all".to_owned())
        .on_click(cx.listener(|panel, _, _, cx| panel.set_platforms(BTreeSet::new(), cx)))
        .child(text(Key::ChatAll, language));
        let mut row = row.child(named(
            every,
            "chat-platform-all",
            text(Key::ChatAllPlatforms, language),
            radius::SM,
            palette,
            window,
            cx,
        ));
        for (index, platform) in self.platforms.iter().enumerate() {
            let on = self.selected_platforms.contains(platform);
            let next = model::toggled(&self.selected_platforms, platform);
            let one = chip(("chat-platform", index), on, palette)
                .debug_selector(move || format!("chat-platform-{index}"))
                .px(px(5.0))
                .on_click(cx.listener(move |panel, _, _, cx| {
                    panel.set_platforms(next.clone(), cx);
                }))
                .child(badge(platform, BADGE));
            row = row.child(named(
                one,
                ("chat-platform", index),
                model::platform_name(platform),
                radius::SM,
                palette,
                window,
                cx,
            ));
        }
        row
    }

    /// How many of the chats are connected, once one is joined.
    fn connection(&self, language: Language, palette: &Palette) -> Option<Stateful<Div>> {
        let (joined, total) = self.joined;
        let shared = palette.shared;
        (total > 0).then(|| {
            let (joined_text, total_text) = (joined.to_string(), total.to_string());
            div()
                .id("chat-connection")
                .debug_selector(|| "chat-connection".to_owned())
                .role(Role::Status)
                .aria_label(SharedString::from(fill(
                    Key::ChatChannelsJoined,
                    language,
                    &[("joined", &joined_text), ("total", &total_text)],
                )))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(5.0))
                .h(px(24.0))
                .px(px(spacing::XS))
                .text_size(px(font_size::CAPTION))
                .text_color(palette.text_muted)
                .child(div().size(px(DOT)).rounded_full().bg(if joined == total {
                    shared.meter_ok
                } else {
                    shared.meter_warn
                }))
                .child(format!("{joined_text}/{total_text}"))
        })
    }

    /// The words, the author and the links the messages listed must have.
    fn search_card(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let mut links = div().flex().flex_wrap().items_center().gap(px(2.0)).child(
            div()
                .mr(px(spacing::XS))
                .text_size(px(font_size::CAPTION))
                .text_color(palette.text_muted)
                .child(text(Key::ChatLinks, language)),
        );
        for (choice, key, name, id) in [
            (
                LinkFilter::Any,
                Key::ChatAll,
                Key::ChatLinksAny,
                "chat-links-any",
            ),
            (
                LinkFilter::OnlyLinks,
                Key::ChatLinksOnly,
                Key::ChatLinksOnly,
                "chat-links-only",
            ),
            (
                LinkFilter::NoLinks,
                Key::ChatLinksNone,
                Key::ChatLinksNone,
                "chat-links-none",
            ),
        ] {
            let one = chip(id, self.links == choice, palette)
                .debug_selector(move || id.to_owned())
                .aria_label(text(name, language))
                .on_click(cx.listener(move |panel, _, _, cx| panel.set_links(choice, cx)))
                .child(text(key, language));
            links = links.child(tab_stop(one, id, radius::SM, palette, window, cx));
        }
        let clear = self.is_filtered().then(|| {
            let label = text(Key::ChatClearFilters, language);
            let clear = ghost_button("chat-clear", false, false, palette)
                .debug_selector(|| "chat-clear".to_owned())
                .aria_label(label)
                .text_size(px(font_size::CAPTION))
                .text_color(palette.accent_text)
                .on_click(cx.listener(|panel, _, _, cx| panel.clear_filters(cx)))
                .child(label);
            let clear = tab_stop(clear, "chat-clear", radius::SM, palette, window, cx);
            div().flex().child(clear)
        });
        card(palette)
            .child(self.search.clone())
            .child(self.user.clone())
            .child(links)
            .children(clear)
    }

    /// The switches of the emotes' and the authors' pictures.
    fn pictures_card(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let mut list = card(palette);
        for (id, key, on, next) in pictures::switches(self.pictures.settings()) {
            let label = text(key, language);
            let line = div()
                .id(id)
                .debug_selector(move || id.to_owned())
                .role(Role::Switch)
                .aria_label(label)
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .flex()
                .items_center()
                .gap(px(spacing::S))
                .min_h(px(24.0))
                .cursor_pointer()
                .rounded(px(radius::SM))
                .text_size(px(font_size::LABEL))
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.text)
                .on_click(cx.listener(move |panel, _, _, cx| panel.set_pictures(next, cx)))
                .child(div().flex_1().min_w(px(0.0)).child(label))
                .child(toggle((id, 0_usize), on, palette));
            list = list.child(tab_stop(line, id, radius::SM, palette, window, cx));
        }
        list.child(
            div()
                .debug_selector(|| "chat-pictures-note".to_owned())
                .text_size(px(font_size::CAPTION))
                .text_color(palette.text_muted)
                .child(text(Key::ChatPicturesNote, language)),
        )
    }
}
