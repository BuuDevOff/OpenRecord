//! The discovery page of the Marketplace (ADR-0453): one plugin across the
//! top, then rows of cards, what is trending, what is new, and each
//! category; or what a search or a category finds.

use std::sync::Arc;

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, AnyElement, Div, FontWeight, SharedString,
};
use openrecord_application::ports::plugin_registry::{RegistryListing, RegistryShelf};
use openrecord_application::ports::plugin_showcase::ShowcaseEntry;
use openrecord_application::services::plugin_shelf::{browse, standing};

use super::browse::{action, category_name, RegistryBrowser, MOST_SHOWN};
use super::card::{badge, card, drawn_cover, filling, logo, Face};
use super::look::Look;
use super::pictures::{Cut, Wanted};
use super::shelves::{billed, shelves, Reason};
use super::MarketplaceView;
use crate::components::{ButtonKind, IconName};
use crate::locale::Key;
use crate::tokens::{
    font_size, line_height, px, radius, spacing, with_alpha, INK_200, INK_950, WHITE,
};

/// How tall the plugin across the page is.
const TALL: f32 = 300.0;
/// How wide its words are at most.
const WORDS: f32 = 460.0;

/// What a row is called.
fn title(reason: Reason, look: &Look<'_>) -> &'static str {
    match reason {
        Reason::Trending => look.say(Key::MarketplaceTrending),
        Reason::Fresh => look.say(Key::MarketplaceFresh),
        Reason::Updated => look.say(Key::MarketplaceUpdated),
        Reason::Category(category) => category_name(category, look.language),
        Reason::All => look.say(Key::MarketplaceAllPlugins),
    }
}

impl RegistryBrowser {
    pub(super) fn entry(&self, listing: &RegistryListing) -> Option<&ShowcaseEntry> {
        self.showcase.as_ref()?.entries.get(&listing.id)
    }

    /// What the search and the category find; `None` with neither.
    pub(super) fn found(&self, shelf: &RegistryShelf, cx: &gpui::App) -> Option<Vec<usize>> {
        let query = self.field.read(cx).text();
        let searching = !query.trim().is_empty() || self.category.is_some();
        searching.then(|| browse(&shelf.listings, query, self.category))
    }

    /// The pictures the discovery page draws, the first ones first.
    pub(super) fn wanted(&self, shelf: &RegistryShelf, cx: &gpui::App) -> Vec<Wanted> {
        let mut wanted = Vec::new();
        let mut cards = Vec::new();
        if let Some(found) = self.found(shelf, cx) {
            cards = found;
        } else {
            if let Some((at, _)) = billed(&shelf.listings, self.showcase.as_deref()) {
                if let Some(entry) = self.entry(&shelf.listings[at]) {
                    let wide = entry.banner.as_ref().or_else(|| entry.images.first());
                    wanted.extend(wide.map(|picture| (picture.clone(), Cut::Wide)));
                    wanted.extend(entry.logo.clone().map(|logo| (logo, Cut::Logo)));
                }
            }
            for row in shelves(&shelf.listings, self.showcase.as_deref()) {
                cards.extend(row.plugins);
            }
        }
        for at in cards.into_iter().take(MOST_SHOWN) {
            if let Some(entry) = self.entry(&shelf.listings[at]) {
                match entry.images.first().or(entry.banner.as_ref()) {
                    Some(cover) => wanted.push((cover.clone(), Cut::Card)),
                    None => wanted.extend(entry.logo.clone().map(|logo| (logo, Cut::Logo))),
                }
            }
        }
        wanted
    }

    /// The button that installs or updates `listing`, called `id`, or what
    /// stands in its place.
    pub(super) fn control(
        &self,
        id: String,
        listing: &RegistryListing,
        expired: bool,
        look: &Look<'_>,
    ) -> AnyElement {
        let standing = standing(listing, &self.installed);
        let Some((label, name)) = action(listing, standing, look.language) else {
            return Look::line(
                look.say(Key::MarketplaceInstalled),
                look.palette.accent_text,
            )
            .font_weight(FontWeight::MEDIUM)
            .into_any_element();
        };
        let may = !self.is_busy() && !expired;
        let focus = self.focuses.of(id.clone(), look.cx);
        let wanted = listing.clone();
        look.button(id, label, name, ButtonKind::Primary, !may, &focus)
            .on_click(look.cx.listener(move |view, _, _, cx| {
                // Not a press on the card around it.
                cx.stop_propagation();
                if may {
                    view.get(&wanted, cx);
                }
            }))
            .into_any_element()
    }

    /// The card of the plugin at `at`, in the row `row`.
    fn card(&self, shelf: &RegistryShelf, at: usize, row: &str, look: &Look<'_>) -> AnyElement {
        let listing = &shelf.listings[at];
        let entry = self.entry(listing);
        let cover = entry.and_then(|entry| {
            let picture = entry.images.first().or(entry.banner.as_ref())?;
            self.pictures.get(picture, Cut::Card)
        });
        let emblem = entry.and_then(|entry| self.pictures.get(entry.logo.as_ref()?, Cut::Logo));
        let category = listing
            .category
            .map_or("", |category| category_name(category, look.language));
        let about: Vec<&str> = [listing.publisher.as_str(), category]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect();
        let get = format!("marketplace-get{row}-{}", listing.id);
        let id = SharedString::from(format!("marketplace-row{row}-{}", listing.id));
        let downloads = look.downloads(entry.and_then(|entry| entry.downloads));
        let face = Face {
            id: id.clone(),
            title: listing.name.clone().into(),
            name: look
                .fill(Key::MarketplaceDetailsName, &[("name", &listing.name)])
                .into(),
            about: about.join(" · "),
            summary: listing.summary_in(look.language.code()).to_owned().into(),
            warns: false,
            category: listing.category,
            cover,
            logo: emblem,
            badge: None,
            foot: downloads.map(|said| (IconName::Download, said)),
            control: Some(self.control(get, listing, shelf.expired, look)),
        };
        let plugin = listing.id.clone();
        let focus = self.focuses.of(id, look.cx);
        let open = move |view: &mut MarketplaceView, cx: &mut gpui::Context<'_, _>| {
            view.open(plugin.clone(), cx);
        };
        card(face, &focus, Some(Arc::new(open)), look).into_any_element()
    }

    /// The plugin across the top of the page.
    fn bill(&self, shelf: &RegistryShelf, at: usize, why: Option<Reason>, look: &Look<'_>) -> Div {
        let listing = &shelf.listings[at];
        let entry = self.entry(listing);
        let wide = entry.and_then(|entry| {
            let picture = entry.banner.as_ref().or_else(|| entry.images.first())?;
            self.pictures.get(picture, Cut::Wide)
        });
        let emblem = entry.and_then(|entry| self.pictures.get(entry.logo.as_ref()?, Cut::Logo));
        let why = why.map_or_else(
            || look.say(Key::MarketplaceFeatured),
            |why| title(why, look),
        );
        let details = self.focuses.of("marketplace-bill-details", look.cx);
        let plugin = listing.id.clone();
        let open = look
            .button_on_picture(
                "marketplace-bill-details",
                look.say(Key::MarketplaceDetails),
                look.fill(Key::MarketplaceDetailsName, &[("name", &listing.name)]),
                &details,
            )
            .on_click(
                look.cx
                    .listener(move |view, _, _, cx| view.open(plugin.clone(), cx)),
            );
        let get = self.control(
            "marketplace-bill-get".to_owned(),
            listing,
            shelf.expired,
            look,
        );
        let background = wide.map_or_else(
            || drawn_cover(&listing.name, listing.category, TALL).into_any_element(),
            |image| filling(image).into_any_element(),
        );
        on_picture(background, TALL).child(
            div()
                .relative()
                .size_full()
                .p(px(spacing::XL))
                .flex()
                .flex_col()
                .justify_end()
                .items_start()
                .gap(px(spacing::M))
                .child(badge(why.into()))
                .child(named(
                    logo(emblem, listing.category, 56.0),
                    &listing.name,
                    &listing.publisher,
                ))
                .child(
                    div()
                        .max_w(px(WORDS))
                        .line_clamp(2)
                        .text_size(px(font_size::BODY))
                        .line_height(px(line_height::BODY))
                        .text_color(with_alpha(WHITE, 0.88))
                        .child(listing.summary_in(look.language.code()).to_owned()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(spacing::S))
                        .child(get)
                        .child(open),
                ),
        )
    }

    /// The page, under its head.
    pub(super) fn discover(&self, shelf: &RegistryShelf, look: &Look<'_>) -> Vec<AnyElement> {
        let mut page = Vec::new();
        if let Some(found) = self.found(shelf, look.cx) {
            if found.is_empty() {
                let said = look.say(Key::MarketplaceNothingFound);
                page.push(Look::line(said, look.palette.text_muted).into_any_element());
                return page;
            }
            page.push(
                look.heading(look.say(Key::MarketplaceResults))
                    .into_any_element(),
            );
            self.grid(shelf, &found, look, &mut page);
            return page;
        }
        let Some((at, why)) = billed(&shelf.listings, self.showcase.as_deref()) else {
            let said = look.say(Key::MarketplaceEmpty);
            page.push(Look::line(said, look.palette.text_muted).into_any_element());
            return page;
        };
        page.push(self.bill(shelf, at, why, look).into_any_element());
        for row in shelves(&shelf.listings, self.showcase.as_deref()) {
            let name = title(row.reason, look);
            if row.reason == Reason::All {
                page.push(look.heading(name).into_any_element());
                self.grid(shelf, &row.plugins, look, &mut page);
                continue;
            }
            let key = SharedString::from(format!("marketplace-strip-{:?}", row.reason));
            let slot = format!("-{:?}", row.reason);
            let cards = row
                .plugins
                .iter()
                .map(|at| self.card(shelf, *at, &slot, look))
                .collect();
            let strip = self.strip(&key);
            page.push(strip.draw(&key, name, cards, &self.focuses, look));
        }
        page
    }

    /// The plugins `found`, at most [`MOST_SHOWN`], as cards.
    fn grid(
        &self,
        shelf: &RegistryShelf,
        found: &[usize],
        look: &Look<'_>,
        page: &mut Vec<AnyElement>,
    ) {
        let cards = found
            .iter()
            .take(MOST_SHOWN)
            .map(|at| self.card(shelf, *at, "", look))
            .collect();
        let name = look.say(Key::MarketplaceBrowseTitle);
        page.push(Look::grid("marketplace-list", name, cards));
        if found.len() > MOST_SHOWN {
            let more = (found.len() - MOST_SHOWN).to_string();
            let said = look.fill(Key::MarketplaceMore, &[("count", &more)]);
            page.push(Look::line(said, look.palette.text_muted).into_any_element());
        }
    }
}

/// A frame `tall` holding `background`, darkened where words go, in either
/// theme.
pub(super) fn on_picture(background: AnyElement, tall: f32) -> Div {
    let shade = |alpha| with_alpha(INK_950, alpha);
    div()
        .relative()
        .flex_none()
        .w_full()
        .h(px(tall))
        .overflow_hidden()
        .rounded(px(radius::LG))
        .bg(shade(1.0))
        .child(div().absolute().size_full().child(background))
        .child(
            div()
                .absolute()
                .size_full()
                .rounded(px(radius::LG))
                .bg(linear_gradient(
                    90.0,
                    linear_color_stop(shade(0.94), 0.12),
                    linear_color_stop(shade(0.0), 0.78),
                )),
        )
        .child(
            div()
                .absolute()
                .size_full()
                .rounded(px(radius::LG))
                .bg(linear_gradient(
                    0.0,
                    linear_color_stop(shade(0.72), 0.0),
                    linear_color_stop(shade(0.0), 0.6),
                )),
        )
}

/// A logo, a name and who made it, on a picture.
pub(super) fn named(logo: Div, name: &str, about: &str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(spacing::M))
        .child(logo)
        .child(
            div()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(font_size::DISPLAY))
                        .line_height(px(line_height::DISPLAY))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(with_alpha(WHITE, 1.0))
                        .child(name.to_owned()),
                )
                .child(
                    div()
                        .text_size(px(font_size::BODY))
                        .line_height(px(line_height::BODY))
                        .text_color(with_alpha(INK_200, 1.0))
                        .child(about.to_owned()),
                ),
        )
}
