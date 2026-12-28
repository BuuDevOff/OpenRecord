//! The search field at the top of the Settings tab and its results
//! (ADR-0208), keyboard first: Ctrl+F (Command+F on macOS) anywhere in
//! the tab moves to the field, typing lists what matches in place of the
//! category rail, Up and Down pick a result, Enter opens it and Escape
//! clears the search. Opening a result shows its page, scrolls to its
//! section or setting and marks it (`components/find_mark.rs`); a
//! setting's control also takes the keyboard focus. The mark stays until
//! another page is shown or the search is cleared.

use std::cell::Cell;
use std::fmt;
use std::rc::Rc;

use gpui::{
    div, point, prelude::*, Context, Div, ElementId, Entity, FocusHandle, Focusable, FontWeight,
    KeyDownEvent, Pixels, Point, Role, ScrollAnchor, ScrollHandle, SharedString, Stateful,
    Subscription, Window,
};

use super::search::{find, Entry, Kind};
use super::SettingsView;
use crate::components::{glass_panel, FindTarget, TextInput, TextInputEvent};
use crate::locale::{self, fill, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{font_size, line_height, px, radius, spacing};

/// Longest query the field takes, in bytes.
const QUERY_MAX_BYTES: usize = 80;
/// Gap between result rows.
const ROW_GAP: f32 = 2.0;

/// The search of the Settings tab.
pub(super) struct SearchState {
    /// The field, made with the view.
    field: Entity<TextInput>,
    /// The view's subscription to the field's events.
    _events: Subscription,
    /// The language the field's placeholder and name are in.
    language: Language,
    /// The result Up and Down moved to, which Enter opens.
    pub(super) active: usize,
    /// The result opened last, marked on its page.
    opened: Option<&'static Entry>,
    /// Keep the page on the mark, until it is scrolled away from it.
    reveal: bool,
    /// Where the page was last scrolled to for the mark. A page that is
    /// shorter for now, while it reads its choices, stops before it.
    asked: Rc<Cell<Option<Point<Pixels>>>>,
    /// The scroll state of the page's scroller.
    pub(super) scroll: ScrollHandle,
    /// Where the mark is, for scrolling to it.
    anchor: ScrollAnchor,
}

impl fmt::Debug for SearchState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SearchState")
            .field("active", &self.active)
            .field("opened", &self.opened)
            .field("reveal", &self.reveal)
            .finish_non_exhaustive()
    }
}

impl SearchState {
    /// An empty search for the view `cx` makes.
    pub(super) fn new(cx: &mut Context<'_, SettingsView>) -> Self {
        let language = locale::language(cx);
        let label = text(Key::SearchField, language);
        let field = cx.new(|cx| TextInput::plain(label, label, QUERY_MAX_BYTES, cx));
        let events = cx.subscribe(&field, |view, _, event: &TextInputEvent, cx| {
            view.on_settings_search(*event, cx);
        });
        let scroll = ScrollHandle::new();
        Self {
            field,
            _events: events,
            language,
            active: 0,
            opened: None,
            reveal: false,
            asked: Rc::default(),
            anchor: ScrollAnchor::for_handle(scroll.clone()),
            scroll,
        }
    }

    /// Another page is shown: the mark goes.
    pub(super) fn forget(&mut self) {
        self.opened = None;
        self.reveal = false;
    }
}

/// The key that moves to the search field: F with Command on macOS, with
/// Control elsewhere, and no other modifier.
pub(super) fn is_find_key(event: &KeyDownEvent) -> bool {
    let modifiers = event.keystroke.modifiers;
    let command = if cfg!(target_os = "macos") {
        modifiers.platform && !modifiers.control
    } else {
        modifiers.control && !modifiers.platform
    };
    event.keystroke.key.eq_ignore_ascii_case("f") && command && !modifiers.alt && !modifiers.shift
}

/// Where a page scrolled to `offset` stops: neither above its top nor below
/// its end.
fn within(scroll: &ScrollHandle, offset: Pixels) -> Pixels {
    offset.max(-scroll.max_offset().y).min(px(0.0))
}

impl SettingsView {
    /// What is typed in the search field, trimmed.
    pub(super) fn search_query(&self, cx: &gpui::App) -> String {
        self.search.field.read(cx).text().trim().to_owned()
    }

    /// The focus handle of the search field.
    pub(super) fn search_focus(&self, cx: &gpui::App) -> FocusHandle {
        self.search.field.read(cx).focus_handle(cx)
    }

    /// The result opened last, if it is on the page shown.
    pub(super) fn opened_result(&self) -> Option<&'static Entry> {
        self.search
            .opened
            .filter(|entry| entry.category == self.category)
    }

    fn on_settings_search(&mut self, event: TextInputEvent, cx: &mut Context<'_, Self>) {
        match event {
            TextInputEvent::Changed => {
                self.search.active = 0;
                cx.notify();
            }
            TextInputEvent::Submitted => {
                let query = self.search_query(cx);
                let found = find(&query, locale::language(cx));
                if let Some(entry) = found.get(self.search.active).or(found.first()) {
                    self.open_result(entry, cx);
                }
            }
            TextInputEvent::Cancelled => self.clear_search(cx),
        }
    }

    /// Empty the field and take the mark away.
    pub(super) fn clear_search(&mut self, cx: &mut Context<'_, Self>) {
        self.search
            .field
            .update(cx, |field, cx| field.set_text("", cx));
        self.search.active = 0;
        self.search.forget();
        cx.notify();
    }

    /// Show `entry`'s page, scrolled to it and marked, with the keyboard
    /// on its control if it is a setting.
    pub(super) fn open_result(&mut self, entry: &'static Entry, cx: &mut Context<'_, Self>) {
        self.select(entry.category, cx);
        self.search.opened = Some(entry);
        if entry.kind() == Kind::Page {
            self.search.reveal = false;
            self.search.scroll.set_offset(point(px(0.0), px(0.0)));
        } else {
            self.search.reveal = true;
            self.search.asked.take();
        }
        if let Some((kind, index)) = entry.focus {
            self.pending_focus = Some(self.focus.get(kind, index, cx));
        }
        cx.notify();
    }

    /// What the page being built should mark: the section or setting
    /// opened last, on its page.
    pub(super) fn find_target(&self, palette: &Palette, language: Language) -> Option<FindTarget> {
        let entry = self.opened_result()?;
        (entry.kind() != Kind::Page).then(|| FindTarget {
            text: SharedString::new_static(entry.label.said(language)),
            anchor: self.search.anchor.clone(),
            wash: palette.selected,
            edge: palette.focus_ring,
        })
    }

    /// Whether the page is where it was scrolled to for the mark, or not
    /// scrolled for it yet: the user has not moved it since.
    fn is_on_mark(&self) -> bool {
        self.search.asked.get().is_none_or(|asked| {
            let scroll = &self.search.scroll;
            let now = scroll.offset().y;
            now == asked.y || now == within(scroll, asked.y)
        })
    }

    /// The page was built and `marked` says whether it drew the mark:
    /// scroll to it at the next frame, when its place is known. The page
    /// may still grow above the mark, so this goes on with each drawing
    /// until the user scrolls.
    pub(super) fn reveal_mark(&mut self, marked: bool, window: &mut Window, cx: &mut gpui::App) {
        if marked && self.search.reveal {
            if !self.is_on_mark() {
                self.search.reveal = false;
                return;
            }
            self.search.anchor.scroll_to(window, cx);
            let (asked, scroll) = (Rc::clone(&self.search.asked), self.search.scroll.clone());
            let before = scroll.offset().y;
            // Runs right after the scroll above.
            window.on_next_frame(move |window, _| {
                let now = scroll.offset();
                asked.set(Some(now));
                if within(&scroll, now.y) != within(&scroll, before) {
                    // Draw the frame the scroll lands in.
                    window.refresh();
                }
            });
        }
    }

    /// The field, which takes Up and Down for the results before the
    /// field's own keys see them.
    pub(super) fn search_field(
        &mut self,
        language: Language,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        if self.search.language != language {
            self.search.language = language;
            let label = text(Key::SearchField, language);
            self.search
                .field
                .update(cx, |field, cx| field.set_labels(label, label, cx));
        }
        let count = find(&self.search_query(cx), language).len();
        div()
            .id("settings-search")
            .role(Role::Search)
            .capture_key_down(cx.listener(move |view, event: &KeyDownEvent, _, cx| {
                if count == 0 || event.keystroke.modifiers.modified() {
                    return;
                }
                let active = view.search.active;
                let next = match event.keystroke.key.as_str() {
                    "down" => (active + 1).min(count - 1),
                    "up" => active.saturating_sub(1),
                    _ => return,
                };
                cx.stop_propagation();
                if next != active {
                    view.search.active = next;
                    cx.notify();
                }
            }))
            .child(self.search.field.clone())
    }

    /// The results of `query` in `language`, in place of the category
    /// rail: the active one highlighted, each opened by a click, or a line
    /// saying nothing matched.
    pub(super) fn search_results(
        &mut self,
        query: &str,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let found = find(query, language);
        let active = self.search.active.min(found.len().saturating_sub(1));
        let mut panel = glass_panel(palette)
            .id("settings-search-results")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(spacing::S))
            .p(px(spacing::S));
        if found.is_empty() {
            let none = div().id("settings-search-none");
            #[cfg(test)]
            let none = none.debug_selector(|| "settings-search-none".to_owned());
            return panel.child(
                none.role(Role::Status)
                    .p(px(spacing::S))
                    .text_size(px(font_size::BODY))
                    .text_color(palette.text_muted)
                    .child(fill(Key::SearchNone, language, &[("query", query)])),
            );
        }
        let mut list = div()
            .id("settings-search-list")
            .role(Role::ListBox)
            .aria_label(text(Key::SearchResults, language))
            .flex()
            .flex_col()
            .gap(px(ROW_GAP));
        for (index, entry) in found.into_iter().enumerate() {
            list = list.child(result_row(
                index,
                entry,
                index == active,
                language,
                palette,
                cx,
            ));
        }
        panel = panel.child(list).child(
            div()
                .px(px(spacing::S))
                .text_size(px(font_size::CAPTION))
                .line_height(px(line_height::CAPTION))
                .text_color(palette.text_faint)
                .child(text(Key::SearchKeys, language)),
        );
        panel
    }
}

/// One result: its name, and under it where it is.
fn result_row(
    index: usize,
    entry: &'static Entry,
    is_active: bool,
    language: Language,
    palette: &Palette,
    cx: &mut Context<'_, SettingsView>,
) -> Stateful<Div> {
    let name = entry.label.said(language);
    let path = entry.path(language);
    let spoken = match &path {
        Some(path) => format!("{name}, {path}"),
        None => name.to_owned(),
    };
    let mut row = div()
        .id(ElementId::named_usize("settings-search-result", index))
        .role(Role::ListBoxOption)
        .aria_label(spoken)
        .aria_selected(is_active)
        .flex()
        .flex_col()
        .px(px(spacing::M))
        .py(px(spacing::XS))
        .rounded(px(radius::MD))
        .cursor_pointer()
        .on_click(cx.listener(move |view, _, _, cx| view.open_result(entry, cx)))
        .child(
            div()
                .text_size(px(font_size::BODY))
                .line_height(px(line_height::BODY))
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.text)
                .child(name),
        )
        .children(path.map(|path| {
            div()
                .text_size(px(font_size::CAPTION))
                .line_height(px(line_height::CAPTION))
                .text_color(palette.text_muted)
                .child(path)
        }));
    #[cfg(test)]
    {
        row = row.debug_selector(move || format!("settings-search-result-{index}"));
    }
    if is_active {
        row = row.bg(palette.selected);
    } else {
        let hover = palette.raised;
        row = row.hover(move |style| style.bg(hover));
    }
    row
}
