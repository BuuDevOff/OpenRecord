//! The page of one plugin (ADR-0453): what it looks like, what it does at
//! length, what it asks for, and its button.

use gpui::{
    div, img, prelude::*, AnyElement, Div, FontWeight, ImageSource, ObjectFit, Role, SharedString,
};
use openrecord_application::ports::plugin_registry::{RegistryListing, RegistryShelf};
use openrecord_application::ports::plugin_showcase::ShowcaseEntry;

use super::browse::{category_name, RegistryBrowser};
use super::card::{drawn_cover, filling, logo};
use super::discover::{named, on_picture};
use super::look::Look;
use super::pictures::{Cut, Wanted};
use crate::components::motion::enter;
use crate::components::{icon, ButtonKind, IconName, RING_ROOM};
use crate::locale::Key;
use crate::tokens::{font_size, icon_size, line_height, px, radius, spacing};
use crate::views::settings::asked_text;

/// How tall the picture across the page is.
const TALL: f32 = 220.0;
/// A picture of the plugin in use, 16:9.
const SHOT: (f32, f32) = (432.0, 243.0);
/// How wide the text runs at most.
const TEXT: f32 = 620.0;

/// What `entry` says at length, in the language `code`.
fn told<'a>(entry: &'a ShowcaseEntry, code: &str) -> &'a str {
    let local = &entry.local_details;
    let of_language = |tag: &str| {
        let language = tag.split(['-', '_']).next().unwrap_or(tag);
        language.eq_ignore_ascii_case(code)
    };
    local
        .get(code)
        .or_else(|| {
            let mut tagged = local.iter();
            tagged.find_map(|(tag, text)| of_language(tag).then_some(text))
        })
        .unwrap_or(&entry.details)
}

/// A line of a text: whether it is one of a list, and its words.
fn lines(text: &str) -> impl Iterator<Item = (bool, &str)> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            let of_list = line.strip_prefix("- ").or_else(|| line.strip_prefix("* "));
            of_list.map_or((false, line), |words| (true, words.trim()))
        })
}

impl RegistryBrowser {
    /// The plugin whose page is open, while the list still holds it.
    pub(super) fn opened<'a>(&self, shelf: &'a RegistryShelf) -> Option<&'a RegistryListing> {
        let opened = self.opened.as_ref()?;
        shelf.listings.iter().find(|listing| listing.id == *opened)
    }

    /// The pictures of the page of `listing`.
    pub(super) fn wanted_by_page(&self, listing: &RegistryListing) -> Vec<Wanted> {
        let Some(entry) = self.entry(listing) else {
            return Vec::new();
        };
        let wide = entry.banner.as_ref().or_else(|| entry.images.first());
        wide.map(|picture| (picture.clone(), Cut::Wide))
            .into_iter()
            .chain(entry.logo.clone().map(|logo| (logo, Cut::Logo)))
            .chain(entry.images.iter().map(|shot| (shot.clone(), Cut::Shot)))
            .collect()
    }

    /// The picture across the page, the name on it, and the way back.
    fn top(&self, listing: &RegistryListing) -> Div {
        let entry = self.entry(listing);
        let wide = entry.and_then(|entry| {
            let picture = entry.banner.as_ref().or_else(|| entry.images.first())?;
            self.pictures.get(picture, Cut::Wide)
        });
        let emblem = entry.and_then(|entry| self.pictures.get(entry.logo.as_ref()?, Cut::Logo));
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
                .items_end()
                .child(named(
                    logo(emblem, listing.category, 72.0),
                    &listing.name,
                    &listing.publisher,
                )),
        )
    }

    /// The pictures of the plugin in use, that can be read.
    fn shots(&self, listing: &RegistryListing, look: &Look<'_>) -> Option<AnyElement> {
        let entry = self.entry(listing)?;
        let shots: Vec<Div> = entry
            .images
            .iter()
            .filter_map(|shot| self.pictures.get(shot, Cut::Shot))
            .map(|image| {
                div()
                    .flex_none()
                    .w(px(SHOT.0))
                    .h(px(SHOT.1))
                    .rounded(px(radius::LG))
                    .overflow_hidden()
                    .border_1()
                    .border_color(look.palette.border)
                    .bg(look.palette.canvas)
                    .child(
                        img(ImageSource::Render(image))
                            .size_full()
                            .rounded(px(radius::LG - 1.0))
                            .object_fit(ObjectFit::Contain),
                    )
            })
            .collect();
        (!shots.is_empty()).then(|| {
            div()
                .id("marketplace-shots")
                .role(Role::Group)
                .aria_label(look.say(Key::MarketplacePictures))
                .flex()
                .gap(px(spacing::M))
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                .children(shots)
                .into_any_element()
        })
    }

    /// The facts beside the text: its version, how often it was
    /// downloaded, and what it asks for.
    fn facts(&self, listing: &RegistryListing, look: &Look<'_>) -> Div {
        let palette = look.palette;
        let fact = |glyph: IconName, said: SharedString| {
            div()
                .flex()
                .items_start()
                .gap(px(spacing::S))
                .child(
                    div()
                        .pt(px(2.0))
                        .child(icon(glyph, icon_size::MD, palette.text_muted)),
                )
                .child(Look::line(said, palette.text).flex_1().min_w_0())
        };
        let version = listing.version.to_string();
        let version = look.fill(Key::MarketplaceVersion, &[("version", &version)]);
        let downloads = self.entry(listing).and_then(|entry| entry.downloads);
        let mut facts = div()
            .w(px(300.0))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .child(fact(IconName::Info, version.into()))
            .children(listing.category.map(|of| {
                fact(
                    super::card::mark_of(Some(of)),
                    category_name(of, look.language).into(),
                )
            }))
            .children(
                look.downloads(downloads)
                    .map(|said| fact(IconName::Download, said)),
            );
        if !listing.asks.is_empty() {
            facts = facts
                .child(
                    Look::line(look.say(Key::MarketplacePermissions), palette.text)
                        .mt(px(spacing::M))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .children(
                    listing
                        .asks
                        .iter()
                        .map(|ask| fact(IconName::Shield, asked_text(ask, look.language).into())),
                );
        }
        facts
    }

    /// The page of `listing`.
    pub(super) fn page_of(
        &self,
        listing: &RegistryListing,
        expired: bool,
        look: &Look<'_>,
    ) -> AnyElement {
        let palette = look.palette;
        let code = look.language.code();
        let text = self.entry(listing).map_or("", |entry| told(entry, code));
        let focus = self.focuses.of("marketplace-back", look.cx);
        let label = look.say(Key::MarketplaceBack);
        let back = look
            .button(
                "marketplace-back",
                label,
                label,
                ButtonKind::Quiet,
                false,
                &focus,
            )
            .on_click(look.cx.listener(|view, _, _, cx| view.close_page(cx)));
        let get = self.control("marketplace-page-get".to_owned(), listing, expired, look);
        let words = div()
            .flex_1()
            .min_w(px(280.0))
            .max_w(px(TEXT))
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .child(
                div()
                    .text_size(px(font_size::TITLE))
                    .line_height(px(line_height::TITLE))
                    .text_color(palette.text)
                    .child(listing.summary_in(code).to_owned()),
            )
            .children(lines(text).map(|(of_list, words)| {
                let line = Look::line(words.to_owned(), palette.text_muted);
                if of_list {
                    div()
                        .flex()
                        .gap(px(spacing::S))
                        .child(Look::line("•", palette.accent_text))
                        .child(line.flex_1().min_w_0())
                } else {
                    line
                }
            }));
        let page = div()
            .flex()
            .flex_col()
            .gap(px(spacing::L))
            .child(self.top(listing))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing::S))
                    .child(get)
                    .child(back),
            )
            .children(self.shots(listing, look))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(spacing::XL))
                    .p(px(RING_ROOM))
                    .child(words)
                    .child(self.facts(listing, look)),
            );
        let key = SharedString::from(format!("marketplace-page-{}", listing.id));
        #[cfg(test)]
        let page = page.debug_selector(|| "marketplace-page".to_owned());
        enter(page, key).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_long_text_comes_in_the_language_of_the_interface() {
        let entry = ShowcaseEntry {
            details: "Notes.".into(),
            local_details: [("fr-FR".to_owned(), "Des notes.".to_owned())].into(),
            ..ShowcaseEntry::default()
        };
        assert_eq!(told(&entry, "fr"), "Des notes.");
        assert_eq!(told(&entry, "en"), "Notes.");
    }

    #[test]
    fn a_text_is_lines_and_lists() {
        let read: Vec<_> = lines("Add it.\n\n- One\n * Two\n-three").collect();
        assert_eq!(
            read,
            [
                (false, "Add it."),
                (true, "One"),
                (true, "Two"),
                (false, "-three")
            ]
        );
    }
}
