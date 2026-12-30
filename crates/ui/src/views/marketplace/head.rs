//! What is above every page of the Marketplace tab: its name, its two
//! pages, the search, the button that reads the list, and what is under
//! way; and which page is under it.

use gpui::{div, prelude::*, AnyElement, Context, Div, FontWeight, Role, Stateful, Window};

use super::browse::{Page, RegistryBrowser};
use super::card::drawn_cover;
use super::discover::on_picture;
use super::look::Look;
use super::pictures::Wanted;
use super::MarketplaceView;
use crate::components::{focus_ring, ButtonKind};
use crate::locale::{self, Key};
use crate::theme::Palette;
use crate::tokens::{
    control, font_size, line_height, px, radius, spacing, with_alpha, INK_200, WHITE,
};

/// How wide the search is.
const SEARCH: f32 = 260.0;

impl RegistryBrowser {
    /// The name of a page, that shows it.
    fn tab(&self, page: Page, look: &Look<'_>) -> Stateful<Div> {
        let palette = look.palette;
        let (id, key) = match page {
            Page::Discover => ("marketplace-discover", Key::MarketplaceDiscover),
            Page::Mine => ("marketplace-to-mine", Key::MarketplaceMine),
        };
        let label = look.say(key);
        let shown = self.page == page;
        let focus = self.focuses.of(id, look.cx);
        let ringed = look.window.last_input_was_keyboard() && focus.is_focused(look.window);
        let tab = div()
            .id(id)
            .role(Role::Tab)
            .aria_label(label)
            .aria_selected(shown)
            .track_focus(&focus)
            .relative()
            .flex_none()
            .h(px(control::LG))
            .px(px(spacing::M))
            .flex()
            .items_center()
            .rounded(px(radius::MD))
            .cursor_pointer()
            .text_size(px(font_size::TITLE))
            .line_height(px(line_height::TITLE))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(if shown {
                palette.text
            } else {
                palette.text_muted
            })
            .hover(|style| style.bg(palette.raised_hover))
            .child(label)
            .when(shown, |tab| {
                tab.child(
                    div()
                        .absolute()
                        .left(px(spacing::M))
                        .right(px(spacing::M))
                        .bottom_0()
                        .h(px(2.0))
                        .rounded_full()
                        .bg(palette.shared.accent),
                )
            })
            .when(ringed, |tab| {
                tab.child(focus_ring(radius::MD, 0.0, palette))
            })
            .on_click(
                look.cx
                    .listener(move |view, _, _, cx| view.turn_to(Some(page), None, cx)),
            );
        #[cfg(test)]
        let tab = tab.debug_selector(|| id.to_owned());
        tab
    }

    /// The button that reads the list, called `id`.
    fn read_button(&self, id: &'static str, kind: ButtonKind, look: &Look<'_>) -> Stateful<Div> {
        let label = look.say(if self.shelf.is_some() {
            Key::MarketplaceRefresh
        } else {
            Key::MarketplaceRead
        });
        let busy = self.is_busy();
        let focus = self.focuses.of(id, look.cx);
        look.button(id, label, label, kind, busy, &focus)
            .when(!busy, |read| {
                read.on_click(look.cx.listener(|view, _, _, cx| view.refresh(cx)))
            })
    }

    fn head(&self, look: &Look<'_>) -> Div {
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(spacing::S))
            .child(
                look.heading(look.say(Key::MarketplaceTitle))
                    .mr(px(spacing::M)),
            )
            .child(self.tab(Page::Discover, look))
            .child(self.tab(Page::Mine, look))
            .child(div().flex_1())
            .when(self.shelf.is_some(), |head| {
                head.child(div().w(px(SEARCH)).child(self.field.clone()))
                    .child(self.read_button("marketplace-refresh", ButtonKind::Secondary, look))
            })
    }

    /// The page before the list was ever read: what it is, and its button.
    fn start(&self, look: &Look<'_>) -> Div {
        let title = look.say(Key::MarketplaceStart);
        on_picture(drawn_cover(title, None, 340.0).into_any_element(), 340.0).child(
            div()
                .relative()
                .size_full()
                .p(px(spacing::XL))
                .flex()
                .flex_col()
                .justify_center()
                .items_start()
                .gap(px(spacing::L))
                .child(
                    div()
                        .max_w(px(420.0))
                        .text_size(px(font_size::DISPLAY))
                        .line_height(px(line_height::DISPLAY))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(with_alpha(WHITE, 1.0))
                        .child(title),
                )
                .child(
                    Look::line(
                        look.say(Key::MarketplaceNeverRead),
                        with_alpha(INK_200, 1.0),
                    )
                    .max_w(px(420.0)),
                )
                .child(self.read_button("marketplace-refresh", ButtonKind::Primary, look)),
        )
    }

    /// The pictures the page shown draws.
    fn wanted_now(&self, cx: &gpui::App) -> Vec<Wanted> {
        let Some(shelf) = &self.shelf else {
            return self.wanted_by_mine();
        };
        match (self.opened(shelf), self.page) {
            (Some(listing), _) => self.wanted_by_page(listing),
            (None, Page::Discover) => self.wanted(shelf, cx),
            (None, Page::Mine) => self.wanted_by_mine(),
        }
    }
}

impl MarketplaceView {
    /// The registry's pages; `None` without a registry to browse.
    pub(super) fn pages(
        &mut self,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<Vec<AnyElement>> {
        let language = locale::language(cx);
        let browse = self.browse.as_mut()?;
        browse.speak(language, cx);
        let wanted = browse.wanted_now(cx);
        self.want_pictures(wanted, cx);
        let browse = self.browse.as_ref()?;
        let look = Look {
            palette,
            language,
            window,
            cx,
            near: browse.near.as_ref(),
        };
        let mut page = vec![browse.head(&look).into_any_element()];
        page.extend(
            browse
                .status(language)
                .map(|said| said.draw(palette).into_any_element()),
        );
        page.extend(browse.news_lines(language, palette));
        if browse.page == Page::Mine && browse.opened.is_none() {
            page.extend(browse.mine(&look));
            return Some(page);
        }
        let Some(shelf) = browse.shelf.clone() else {
            page.push(browse.start(&look).into_any_element());
            return Some(page);
        };
        if shelf.expired {
            let said = look.say(Key::MarketplaceExpired);
            page.push(Look::line(said, palette.text_muted).into_any_element());
        }
        if let Some(listing) = browse.opened(&shelf) {
            page.push(browse.page_of(listing, shelf.expired, &look));
            return Some(page);
        }
        page.push(
            div()
                .flex()
                .child(Self::category_bar(browse, language, palette, window, cx))
                .into_any_element(),
        );
        page.extend(browse.discover(&shelf, &look));
        Some(page)
    }
}
