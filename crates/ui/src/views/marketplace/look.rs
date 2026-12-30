//! What drawing a part of the Marketplace takes, and the small pieces its
//! parts share.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{
    div, prelude::*, AnyElement, App, Context, Div, FocusHandle, FontWeight, Hsla, Role,
    SharedString, Stateful, Window,
};

use super::MarketplaceView;
use crate::components::{button, focus_ring, ButtonKind};
use crate::locale::{fill, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{control, font_size, line_height, px, radius, spacing, with_alpha, WHITE};

/// What every part draws with.
pub(super) struct Look<'a> {
    pub palette: &'a Palette,
    pub language: Language,
    pub window: &'a Window,
    pub cx: &'a Context<'a, MarketplaceView>,
    /// The card under the pointer.
    pub near: Option<&'a SharedString>,
}

impl Look<'_> {
    pub(super) fn say(&self, key: Key) -> &'static str {
        text(key, self.language)
    }

    pub(super) fn fill(&self, key: Key, values: &[(&str, &str)]) -> String {
        fill(key, self.language, values)
    }

    /// How many times a plugin was downloaded; `None` when nobody did or
    /// nobody knows.
    pub(super) fn downloads(&self, count: Option<u64>) -> Option<SharedString> {
        match count {
            None | Some(0) => None,
            Some(1) => Some(self.say(Key::MarketplaceDownloadOne).into()),
            Some(count) => {
                let count = count.to_string();
                let said = self.fill(Key::MarketplaceDownloads, &[("count", &count)]);
                Some(said.into())
            }
        }
    }

    /// A button, ringed while the keyboard is on it.
    pub(super) fn button(
        &self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        name: impl Into<SharedString>,
        kind: ButtonKind,
        disabled: bool,
        focus: &FocusHandle,
    ) -> Stateful<Div> {
        let id: SharedString = id.into();
        let control = button(id.clone(), label.into(), kind, disabled, self.palette);
        self.ringed(control.aria_label(name.into()), id, focus)
    }

    /// A button on a picture, light on dark in either theme.
    pub(super) fn button_on_picture(
        &self,
        id: &'static str,
        label: &'static str,
        name: String,
        focus: &FocusHandle,
    ) -> Stateful<Div> {
        let control = div()
            .id(id)
            .role(Role::Button)
            .aria_label(name)
            .flex_none()
            .flex()
            .items_center()
            .h(px(control::LG))
            .px(px(spacing::L))
            .rounded(px(radius::MD))
            .border_1()
            .border_color(with_alpha(WHITE, 0.28))
            .bg(with_alpha(WHITE, 0.14))
            .hover(|style| style.bg(with_alpha(WHITE, 0.24)))
            .cursor_pointer()
            .text_size(px(font_size::BODY))
            .font_weight(FontWeight::MEDIUM)
            .text_color(with_alpha(WHITE, 1.0))
            .child(label);
        self.ringed(control, id, focus)
    }

    /// `control`, drawn as `id`, on the way of the Tab key.
    fn ringed(
        &self,
        control: Stateful<Div>,
        id: impl Into<SharedString>,
        focus: &FocusHandle,
    ) -> Stateful<Div> {
        let ringed = self.window.last_input_was_keyboard() && focus.is_focused(self.window);
        let control = control.track_focus(focus).when(ringed, |control| {
            control
                .relative()
                .child(focus_ring(radius::MD, super::BUTTON_BORDER, self.palette))
        });
        let id: SharedString = id.into();
        #[cfg(test)]
        let control = control.debug_selector(move || id.to_string());
        #[cfg(not(test))]
        drop(id);
        control
    }

    /// `words` on lines of their own, in `color`.
    pub(super) fn line(words: impl Into<SharedString>, color: Hsla) -> Div {
        div()
            .text_size(px(font_size::BODY))
            .line_height(px(line_height::BODY))
            .text_color(color)
            .child(words.into())
    }

    /// The title of a part of the page.
    pub(super) fn heading(&self, words: impl Into<SharedString>) -> Div {
        div()
            .text_size(px(font_size::HEADING))
            .line_height(px(line_height::HEADING))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(self.palette.text)
            .child(words.into())
    }

    /// Cards one beside the other, as many as fit.
    pub(super) fn grid(id: &'static str, name: &'static str, cards: Vec<AnyElement>) -> AnyElement {
        div()
            .id(id)
            .role(Role::List)
            .aria_label(name)
            .flex()
            .flex_wrap()
            .gap(px(spacing::L))
            .children(cards)
            .into_any_element()
    }
}

/// The focus of each control, by its element.
#[derive(Default)]
pub(super) struct Focuses(RefCell<HashMap<SharedString, FocusHandle>>);

impl Focuses {
    pub(super) fn of(&self, id: impl Into<SharedString>, cx: &App) -> FocusHandle {
        let mut kept = self.0.borrow_mut();
        kept.entry(id.into())
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }
}
