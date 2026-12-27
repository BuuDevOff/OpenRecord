//! Building blocks of the Settings pages: the page column, its header,
//! notes, lists of facts, and keyboard focus for their controls.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{
    div, prelude::*, AnyElement, App, Div, FocusHandle, FontWeight, Role, SharedString, Stateful,
};

pub(super) use super::page_grid::{column, Page};
use super::{SettingsCategory, SettingsView};
use crate::components::{focus_ring, glass_panel, icon, mark, section_header, IconName};
use crate::locale::{text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{font_size, icon_size, line_height, px, spacing};

/// Widest a line of prose grows, so it stays readable on wide windows.
pub(super) const MAX_WIDTH: f32 = 720.0;
/// Border width of the controls that take a ring.
pub(super) const CONTROL_BORDER: f32 = 1.0;

thread_local! {
    /// The line the page being built says under its title about a
    /// service this build lacks (`service_notice.rs`), taken by the first
    /// [`page_header`] of the build.
    static NOTICE: RefCell<Option<SharedString>> = const { RefCell::new(None) };
}

/// Run `build`, a page build, with `notice` to say under the page's
/// title. The pages build their headers with [`page_header`], which
/// knows nothing of the services, so the view hands the line over for
/// the time of the build; a page that draws no header says nothing.
pub(super) fn with_notice<R>(notice: Option<SharedString>, build: impl FnOnce() -> R) -> R {
    /// Puts the line set before back, even if the build panics.
    struct Restore(Option<SharedString>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let previous = self.0.take();
            NOTICE.with(|cell| *cell.borrow_mut() = previous);
        }
    }
    let previous = NOTICE.with(|cell| cell.replace(notice));
    let _restore = Restore(previous);
    build()
}

/// The title of the page of `category`, then the line about a missing
/// service if the build has one ([`with_notice`]).
pub(super) fn category_header(
    category: SettingsCategory,
    language: Language,
    palette: &Palette,
) -> Div {
    let notice = NOTICE.with(|cell| cell.borrow_mut().take());
    div()
        .flex()
        .flex_col()
        .gap(px(spacing::S))
        .child(
            div()
                .text_size(px(font_size::HEADING))
                .line_height(px(line_height::HEADING))
                .font_weight(FontWeight::SEMIBOLD)
                .child(category.label_in(language)),
        )
        .children(notice.map(|notice| notice_line(notice, palette)))
}

/// A section of a page: glass with room around its rows.
pub(super) fn settings_panel(palette: &Palette) -> Div {
    glass_panel(palette)
        .px(px(spacing::L))
        .py(px(spacing::M + 2.0))
        .gap(px(spacing::S + 2.0))
}

/// The title of a section, with what it stands at on its right. Settings
/// search marks the section it found.
pub(super) fn section_title(
    title: impl Into<SharedString>,
    meta: Option<SharedString>,
    palette: &Palette,
) -> Div {
    section_header(title, meta, palette)
        .text_size(px(font_size::TITLE))
        .line_height(px(line_height::TITLE))
        .text_color(palette.text)
}

/// Narrowest a row's label gets beside its control.
const LABEL_MIN: f32 = 180.0;

/// A setting: its title and at most a line about it on the left, its
/// control on the right, under them when the page is too narrow. A
/// hairline parts it from what is above. Settings search marks the title
/// it found.
pub(super) fn row(
    title: impl Into<SharedString>,
    about: impl Into<SharedString>,
    control: Option<AnyElement>,
    palette: &Palette,
) -> Div {
    row_from(LABEL_MIN, title, about, control, palette)
}

/// [`row`] whose label is at least `label_min` wide beside its control:
/// less for a short one with several controls.
pub(super) fn row_from(
    label_min: f32,
    title: impl Into<SharedString>,
    about: impl Into<SharedString>,
    control: Option<AnyElement>,
    palette: &Palette,
) -> Div {
    let (title, about) = (title.into(), about.into());
    let name = div()
        .font_weight(FontWeight::MEDIUM)
        .line_height(px(line_height::BODY))
        .child(title.clone());
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(spacing::L))
        .gap_y(px(spacing::S))
        .pt(px(spacing::S + 2.0))
        .border_t_1()
        .border_color(palette.border)
        .child(
            div()
                .flex_1()
                .min_w(px(label_min))
                .flex()
                .flex_col()
                .child(mark(&title, name))
                .children((!about.is_empty()).then(|| note(about, palette))),
        )
        .children(control.map(|control| div().min_w_0().max_w_full().child(control)))
}

/// The title of a page and the line that says what it covers, then the
/// line about a missing service if the build has one ([`with_notice`]).
pub(super) fn page_header(
    title: impl Into<SharedString>,
    summary: impl Into<SharedString>,
    palette: &Palette,
) -> Div {
    let notice = NOTICE.with(|cell| cell.borrow_mut().take());
    div()
        .flex()
        .flex_col()
        .gap(px(spacing::XS))
        .child(
            div()
                .text_size(px(font_size::HEADING))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.into()),
        )
        .child(
            div()
                .text_size(px(font_size::BODY))
                .max_w(px(MAX_WIDTH))
                .text_color(palette.text_muted)
                .child(summary.into()),
        )
        .children(notice.map(|notice| notice_line(notice, palette)))
}

/// The line about a missing service: an information mark and one
/// sentence, on the bare window, so in muted text (see [`page_note`]),
/// announced to screen readers as a status.
fn notice_line(notice: SharedString, palette: &Palette) -> Stateful<Div> {
    let line = div()
        .id("service-notice")
        .role(Role::Status)
        .aria_label(notice.clone())
        .flex()
        .items_start()
        .gap(px(spacing::S))
        .text_size(px(font_size::BODY))
        .line_height(px(line_height::BODY))
        .text_color(palette.text_muted)
        .child(
            // The mark sits on the first line of text.
            div()
                .flex_none()
                .h(px(line_height::BODY))
                .flex()
                .items_center()
                .child(icon(IconName::Info, icon_size::MD, palette.text_muted)),
        )
        .child(div().flex_1().min_w_0().child(notice));
    #[cfg(test)]
    let line = line.debug_selector(|| "service-notice".to_owned());
    line
}

/// A page header with the page's main action on its right.
pub(super) fn header_with_action(header: Div, action: impl IntoElement) -> Div {
    div()
        .flex()
        .items_start()
        .justify_between()
        .gap(px(spacing::L))
        .child(header.flex_1().min_w_0())
        .child(action)
}

/// A caption in faint text, inside a panel: faint text keeps 4.5:1 on
/// panels only.
pub(super) fn note(text: impl Into<SharedString>, palette: &Palette) -> Div {
    caption(text, palette.text_faint)
}

/// A caption straight on the page, outside any panel: on the bare
/// window, so in muted text, which keeps 4.5:1 there where faint text
/// does not (`tokens/contrast.rs`).
pub(super) fn page_note(text: impl Into<SharedString>, palette: &Palette) -> Div {
    caption(text, palette.text_muted)
}

/// A caption in `color`.
fn caption(text: impl Into<SharedString>, color: gpui::Hsla) -> Div {
    div()
        .text_size(px(font_size::CAPTION))
        .line_height(px(line_height::CAPTION))
        .text_color(color)
        .child(text.into())
}

/// A message saying something failed, announced to screen readers.
pub(super) fn error_note(
    id: impl Into<SharedString>,
    text: impl Into<SharedString>,
    palette: &Palette,
) -> Stateful<Div> {
    div()
        .id(id.into())
        .role(Role::Alert)
        .text_size(px(font_size::BODY))
        .text_color(palette.error_text)
        .child(text.into())
}

/// A panel titled `title` listing `facts`, one per line.
pub(super) fn fact_list(title: &'static str, facts: &[&'static str], palette: &Palette) -> Div {
    let mut list = div().flex().flex_col().gap(px(spacing::S));
    for fact in facts {
        list = list.child(
            div()
                .flex()
                .gap(px(spacing::S))
                .child(div().flex_none().text_color(palette.text_faint).child("•"))
                .child(div().flex_1().min_w_0().child(*fact)),
        );
    }
    glass_panel(palette)
        .child(section_header(title, None, palette))
        .child(list)
}

/// `facts`, catalog keys, in `language`: what [`fact_list`] lists.
pub(super) fn said(facts: &[Key], language: Language) -> Vec<&'static str> {
    facts.iter().map(|fact| text(*fact, language)).collect()
}

/// Focus handles of the controls of the Settings pages, kept between
/// frames so focus stays where it is. A handle is named by a kind and a
/// number (a destination identifier, a catalog index).
#[derive(Debug, Default)]
pub(super) struct FocusPool {
    handles: HashMap<(&'static str, u64), FocusHandle>,
}

impl FocusPool {
    /// The handle named `kind` and `index`, a tab stop, created on first
    /// use.
    pub(super) fn get(&mut self, kind: &'static str, index: u64, cx: &mut App) -> FocusHandle {
        self.handles
            .entry((kind, index))
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }

    /// The handle named `kind` and `index`, if a control has used it.
    #[cfg(debug_assertions)]
    pub(super) fn existing(&self, kind: &str, index: u64) -> Option<FocusHandle> {
        self.handles
            .iter()
            .find(|((name, number), _)| *name == kind && *number == index)
            .map(|(_, handle)| handle.clone())
    }
}

impl SettingsView {
    /// `element` reachable with Tab, ringed while the keyboard has moved
    /// focus to it. `radius` is its corner radius. GPUI turns Enter and
    /// Space on a focused element into a click, so its click handler
    /// serves the keyboard too.
    pub(super) fn focusable(
        &self,
        element: Stateful<Div>,
        focus: &FocusHandle,
        radius: f32,
        palette: &Palette,
    ) -> Stateful<Div> {
        self.ringed(
            element.track_focus(focus),
            focus,
            radius,
            CONTROL_BORDER,
            palette,
        )
    }

    /// `element` with the shared focus ring while the keyboard has moved
    /// focus to `focus`. `border` is the width of the element's own
    /// border.
    fn ringed(
        &self,
        element: Stateful<Div>,
        focus: &FocusHandle,
        radius: f32,
        border: f32,
        palette: &Palette,
    ) -> Stateful<Div> {
        if self.visible_focus.as_ref() == Some(focus) {
            element
                .relative()
                .child(focus_ring(radius, border, palette))
        } else {
            element
        }
    }
}
