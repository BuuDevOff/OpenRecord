//! The emoji picker over the chat's field (ADR-0444): a search over the
//! names in the interface's language and in English, one tab a category,
//! the ones used since the app started, and the emotes seen in the chat,
//! written as their code.
//!
//! One category is drawn at a time. The keyboard never leaves the search
//! field: the arrows move over the grid, Enter writes the emoji they are
//! on, Escape closes. The picker writes in the chat's field itself, and
//! stays open for the next one.

use gpui::{
    deferred, div, prelude::*, BoxShadow, Context, Div, Entity, FontWeight, KeyDownEvent, Role,
    ScrollHandle, SharedString, Stateful, Subscription, Toggled, Window,
};
use openrecord_domain::chat::Segment;

use super::model::ChatRow;
use super::{focus_next, ComposerBounds};
use crate::components::{
    floating_room, icon, kept_focus, menu_fill, tab_stop, tooltip, IconName, TextInput,
    TextInputEvent,
};
use crate::locale::emoji::{self, Emoji};
use crate::locale::{language, text, Key, Language};
use crate::theme::{Appearance, Palette};
use crate::tokens::{font_size, icon_size, px, radius, spacing};
use crate::views::production::actions::CloseDrawer;

/// Emoji on a line.
const COLUMNS: usize = 8;
/// Emote codes on a line: they are words.
const EMOTE_COLUMNS: usize = 2;
/// Side of an emoji's cell.
const CELL: f32 = 28.0;
/// Size an emoji is drawn at.
const GLYPH: f32 = 18.0;
/// Height of the picker, less where the window has no room.
const HEIGHT: f32 = 312.0;
/// Widest the picker is drawn, in a wide window.
const MAX_WIDTH: f32 = 340.0;
/// Most emoji kept as recent, and most emotes listed.
const RECENT: usize = 24;
const EMOTES: usize = 60;
/// Most results of a search: past them, one types another letter.
const FOUND: usize = 64;

/// A tab of the picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Recent,
    Emotes,
    Emoji(usize),
}

/// The categories: the emoji on the tab, its name, and what it holds.
const CATEGORIES: [(&str, Key, &[Emoji]); 7] = [
    ("😀", Key::ChatEmojiSmileys, emoji::SMILEYS),
    ("👋", Key::ChatEmojiGestures, emoji::GESTURES),
    ("🎮", Key::ChatEmojiGaming, emoji::GAMING),
    ("🐶", Key::ChatEmojiNature, emoji::NATURE),
    ("🍕", Key::ChatEmojiFood, emoji::FOOD),
    ("💡", Key::ChatEmojiObjects, emoji::OBJECTS),
    ("✅", Key::ChatEmojiSymbols, emoji::SYMBOLS),
];

/// One cell: what is written in the message, its name, and whether it is an
/// emote's code.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Cell {
    writes: SharedString,
    name: SharedString,
    emote: bool,
}

impl Cell {
    fn emoji(emoji: &Emoji, language: Language) -> Self {
        Self {
            writes: emoji.0.into(),
            name: emoji::words(emoji, language).into(),
            emote: false,
        }
    }

    fn emote(code: &SharedString) -> Self {
        Self {
            writes: code.clone(),
            name: code.clone(),
            emote: true,
        }
    }
}

/// `text` in lower case without its accents, so "epee" finds "épée".
fn folded(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).fold(
        String::with_capacity(text.len()),
        |mut out, c| {
            match c {
                'à' | 'á' | 'â' | 'ã' | 'ä' => out.push('a'),
                'ç' => out.push('c'),
                'é' | 'è' | 'ê' | 'ë' => out.push('e'),
                'í' | 'î' | 'ï' => out.push('i'),
                'ó' | 'ô' | 'õ' | 'ö' => out.push('o'),
                'ù' | 'ú' | 'û' | 'ü' => out.push('u'),
                'œ' => out.push_str("oe"),
                'ñ' => out.push('n'),
                'ß' => out.push_str("ss"),
                'ё' => out.push('е'),
                '’' => out.push('\''),
                other => out.push(other),
            }
            out
        },
    )
}

/// How well `words` answer `query`, both folded: one of the words is it,
/// then they begin with it, then one of them does, then one holds it.
fn rank(words: &str, query: &str) -> Option<u8> {
    let words = folded(words);
    let mut each = words.split([' ', '-', '\'']);
    if each.clone().any(|word| word == query) {
        Some(0)
    } else if words.starts_with(query) {
        Some(1)
    } else if each.any(|word| word.starts_with(query)) {
        Some(2)
    } else {
        words.contains(query).then_some(3)
    }
}

/// The emotes and the emoji `query` finds, the best first.
fn found(query: &str, emotes: &[SharedString], language: Language) -> Vec<Cell> {
    let query = folded(query.trim());
    let emotes = emotes
        .iter()
        .filter_map(|code| Some((rank(code, &query)?, Cell::emote(code))));
    let emoji = CATEGORIES.iter().flat_map(|(_, _, list)| *list);
    let emoji = emoji.filter_map(|one| {
        // The English names are what other programs taught people.
        let best = [emoji::words(one, language), one.1]
            .into_iter()
            .filter_map(|words| rank(words, &query))
            .min()?;
        Some((best, Cell::emoji(one, language)))
    });
    let mut all: Vec<(u8, Cell)> = emotes.chain(emoji).collect();
    all.sort_by_key(|(rank, _)| *rank);
    all.truncate(FOUND);
    all.into_iter().map(|(_, cell)| cell).collect()
}

/// The emote codes of `rows`, the newest first, each once.
pub(super) fn emotes_of(rows: &[ChatRow]) -> Vec<SharedString> {
    let mut seen: Vec<SharedString> = Vec::new();
    let codes = rows
        .iter()
        .rev()
        .flat_map(|row| row.segments.iter())
        .filter_map(|segment| match segment {
            Segment::Emote { code, .. } => Some(code),
            Segment::Text(_) => None,
        });
    for code in codes {
        if seen.len() == EMOTES {
            break;
        }
        if !seen.iter().any(|known| known.as_ref() == code.as_str()) {
            seen.push(code.clone().into());
        }
    }
    seen
}

/// The cell an arrow leads to from `at`, on a grid of `count` cells and
/// `columns` a line.
fn moved(at: Option<usize>, key: &str, count: usize, columns: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let Some(at) = at else {
        return (key == "down").then_some(0);
    };
    match key {
        "left" => Some(at.saturating_sub(1)),
        "right" => Some((at + 1).min(last)),
        "down" if at + columns <= last => Some(at + columns),
        // The last line may be shorter.
        "down" if at / columns < last / columns => Some(last),
        "down" => Some(at),
        // Above the first line is the search field.
        "up" => at.checked_sub(columns),
        _ => None,
    }
}

/// The picker, closed until [`EmojiPicker::open`].
pub(super) struct EmojiPicker {
    open: bool,
    /// Just opened: the search takes the focus once it is drawn. Before,
    /// the tab would not know the field as its own and take it back.
    takes_focus: bool,
    tab: Tab,
    cells: Vec<Cell>,
    /// The cell the arrows or the pointer are on.
    at: Option<usize>,
    recent: Vec<Cell>,
    emotes: Vec<SharedString>,
    search: Entity<TextInput>,
    /// The chat's field, written in.
    message: Entity<TextInput>,
    /// Where the card with that field and the picker's own button is: a
    /// press there does not close the picker.
    composer: ComposerBounds,
    scroll: ScrollHandle,
    language: Language,
    _changed: Subscription,
}

impl EmojiPicker {
    pub(super) fn new(
        message: Entity<TextInput>,
        composer: ComposerBounds,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let search =
            cx.new(|cx| TextInput::named(Key::ChatEmojiSearch, Key::ChatEmojiSearch, 64, cx));
        let changed = cx.subscribe(&search, |picker: &mut Self, _, event, cx| {
            if matches!(event, TextInputEvent::Changed) {
                picker.list(cx);
            }
        });
        Self {
            open: false,
            takes_focus: false,
            tab: Tab::Emoji(0),
            cells: Vec::new(),
            at: None,
            recent: Vec::new(),
            emotes: Vec::new(),
            search,
            message,
            composer,
            scroll: ScrollHandle::new(),
            language: language(cx),
            _changed: changed,
        }
    }

    pub(super) fn is_open(&self) -> bool {
        self.open
    }

    /// Open on the recent emoji, or the first category, with the `emotes`
    /// seen in the chat; the search field takes the focus.
    pub(super) fn open(&mut self, emotes: Vec<SharedString>, cx: &mut Context<'_, Self>) {
        self.open = true;
        self.emotes = emotes;
        self.language = language(cx);
        self.tab = if self.recent.is_empty() {
            Tab::Emoji(0)
        } else {
            Tab::Recent
        };
        self.search.update(cx, |field, cx| field.set_text("", cx));
        self.list(cx);
        self.takes_focus = true;
    }

    /// Close; what was open is let go of.
    pub(super) fn close(&mut self, cx: &mut Context<'_, Self>) {
        if std::mem::take(&mut self.open) {
            self.cells = Vec::new();
            self.emotes = Vec::new();
            self.at = None;
            cx.notify();
        }
    }

    /// Close and go back to the message.
    fn back(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.close(cx);
        focus_next(&self.message, window, cx);
    }

    fn query(&self, cx: &gpui::App) -> String {
        self.search.read(cx).text().trim().to_owned()
    }

    /// List the cells of the search, or of the tab.
    fn list(&mut self, cx: &mut Context<'_, Self>) {
        let query = self.query(cx);
        self.cells = match self.tab {
            _ if !query.is_empty() => found(&query, &self.emotes, self.language),
            Tab::Recent => self.recent.clone(),
            Tab::Emotes => self.emotes.iter().map(Cell::emote).collect(),
            Tab::Emoji(category) => CATEGORIES[category]
                .2
                .iter()
                .map(|one| Cell::emoji(one, self.language))
                .collect(),
        };
        self.at = None;
        self.scroll.set_offset(gpui::point(px(0.0), px(0.0)));
        cx.notify();
    }

    fn select(&mut self, tab: Tab, cx: &mut Context<'_, Self>) {
        self.tab = tab;
        self.search.update(cx, |field, cx| field.set_text("", cx));
        self.list(cx);
    }

    /// Whether the cells are words: they take more room.
    fn wide(&self, cx: &gpui::App) -> bool {
        self.tab == Tab::Emotes && self.query(cx).is_empty()
    }

    fn columns(&self, cx: &gpui::App) -> usize {
        if self.wide(cx) {
            EMOTE_COLUMNS
        } else {
            COLUMNS
        }
    }

    /// Write the cell at `index` in the message.
    fn pick(&mut self, index: usize, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(cell) = self.cells.get(index).cloned() else {
            return;
        };
        self.message.update(cx, |field, cx| {
            if cell.emote {
                field.insert_word(&cell.writes, window, cx);
            } else {
                field.insert(&cell.writes, window, cx);
            }
        });
        self.recent.retain(|known| known.writes != cell.writes);
        self.recent.insert(0, cell);
        self.recent.truncate(RECENT);
        cx.notify();
    }

    /// The keys of the grid, before the search field sees them.
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        let key = event.keystroke.key.as_str();
        if event.keystroke.modifiers.modified() {
            return;
        }
        let in_search = gpui::Focusable::focus_handle(self.search.read(cx), cx).is_focused(window);
        match key {
            "escape" => self.back(window, cx),
            // On a tab or a cell, Enter presses it.
            "enter" if in_search => self.pick(self.at.unwrap_or(0), window, cx),
            "left" | "right" if self.at.is_none() => return,
            "up" | "down" | "left" | "right" => {
                let columns = self.columns(cx);
                self.at = moved(self.at, key, self.cells.len(), columns);
                if let Some(at) = self.at {
                    self.scroll.scroll_to_item(at / columns);
                }
                cx.notify();
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn tabs(&self, palette: &Palette, window: &mut Window, cx: &mut Context<'_, Self>) -> Div {
        let searching = !self.query(cx).is_empty();
        let recent = (!self.recent.is_empty()).then_some((Tab::Recent, Key::ChatEmojiRecent));
        let emotes = (!self.emotes.is_empty()).then_some((Tab::Emotes, Key::ChatEmojiEmotes));
        let categories = CATEGORIES
            .iter()
            .enumerate()
            .map(|(index, (_, name, _))| (Tab::Emoji(index), *name));
        let mut row = div().flex().flex_none().gap(px(1.0));
        for (index, (tab, name)) in recent
            .into_iter()
            .chain(emotes)
            .chain(categories)
            .enumerate()
        {
            let on = self.tab == tab && !searching;
            let hover = palette.raised_hover;
            let label = text(name, self.language);
            let id = ("chat-emoji-tab", index);
            let one =
                div()
                    .id(id)
                    .debug_selector(move || format!("chat-emoji-tab-{index}"))
                    .role(Role::Button)
                    .aria_label(label)
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .flex_1()
                    .h(px(CELL))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(radius::SM))
                    .cursor_pointer()
                    .text_size(px(15.0))
                    .when(on, |one| one.bg(palette.selected))
                    .hover(move |style| style.bg(hover))
                    .on_click(cx.listener(move |picker, _, _, cx| picker.select(tab, cx)))
                    .child(match tab {
                        Tab::Recent => icon(IconName::Clock, icon_size::MD, palette.text_muted)
                            .into_any_element(),
                        Tab::Emotes => icon(IconName::Chat, icon_size::MD, palette.text_muted)
                            .into_any_element(),
                        Tab::Emoji(category) => div()
                            .font_family(emoji::FONT)
                            .child(CATEGORIES[category].0)
                            .into_any_element(),
                    });
            let focus = kept_focus((gpui::ElementId::from(id), "focus"), window, cx);
            let one = tab_stop(one, id, radius::SM, palette, window, cx);
            row = row.child(tooltip(
                one,
                ("chat-emoji-tab-tip", index),
                label,
                &focus,
                palette,
                window,
                cx,
            ));
        }
        row
    }

    fn cell(
        &self,
        index: usize,
        cell: &Cell,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let on = self.at == Some(index);
        div()
            .id(("chat-emoji-cell", index))
            .debug_selector(move || format!("chat-emoji-cell-{index}"))
            .role(Role::ListBoxOption)
            .aria_label(cell.name.clone())
            .aria_selected(on)
            .flex_1()
            .min_w(px(0.0))
            .h(px(CELL))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(radius::SM))
            .cursor_pointer()
            .when(on, |cell| cell.bg(palette.selected))
            .on_hover(cx.listener(move |picker, over: &bool, _, cx| {
                let next = over.then_some(index);
                if *over && picker.at != next || !*over && picker.at == Some(index) {
                    picker.at = next;
                    cx.notify();
                }
            }))
            // The search field keeps the focus.
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                window.prevent_default();
            })
            .on_click(cx.listener(move |picker, _, window, cx| picker.pick(index, window, cx)))
            .child(if cell.emote {
                div()
                    .px(px(spacing::XS))
                    .truncate()
                    .text_size(px(font_size::LABEL))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.accent_text)
                    .child(cell.writes.clone())
            } else {
                div()
                    .font_family(emoji::FONT)
                    .text_size(px(GLYPH))
                    .line_height(px(CELL))
                    .child(cell.writes.clone())
            })
    }

    /// The cells, line after line: the arrows count the same lines.
    fn grid(&self, palette: &Palette, cx: &mut Context<'_, Self>) -> Stateful<Div> {
        let columns = self.columns(cx);
        let lines = self.cells.chunks(columns).enumerate().map(|(line, cells)| {
            let first = line * columns;
            div()
                .flex()
                .flex_none()
                .gap(px(1.0))
                .children(
                    cells
                        .iter()
                        .enumerate()
                        .map(|(at, cell)| self.cell(first + at, cell, palette, cx)),
                )
                // A short line keeps the columns of the others.
                .children((cells.len()..columns).map(|_| div().flex_1()))
                .into_any_element()
        });
        let lines: Vec<_> = lines.collect();
        div()
            .id("chat-emoji-grid")
            .debug_selector(|| "chat-emoji-grid".to_owned())
            .role(Role::ListBox)
            .aria_label(text(Key::ChatEmoji, self.language))
            .flex_1()
            .min_h(px(0.0))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .flex()
            .flex_col()
            .children(lines)
    }
}

impl Render for EmojiPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        if !self.open {
            return div().into_any_element();
        }
        if std::mem::take(&mut self.takes_focus) {
            focus_next(&self.search, window, cx);
        }
        let palette = cx.global::<Appearance>().settings.palette();
        let searching = !self.query(cx).is_empty();
        let title = if searching {
            Key::ChatEmojiFound
        } else {
            match self.tab {
                Tab::Recent => Key::ChatEmojiRecent,
                Tab::Emotes => Key::ChatEmojiEmotes,
                Tab::Emoji(category) => CATEGORIES[category].1,
            }
        };
        // The name of the one pointed at, or of what is listed.
        let caption: SharedString = if self.cells.is_empty() {
            text(Key::ChatEmojiNone, self.language).into()
        } else {
            self.at.and_then(|at| self.cells.get(at)).map_or_else(
                || text(title, self.language).into(),
                |cell| cell.name.clone(),
            )
        };
        let tabs = self.tabs(&palette, window, cx);
        let grid = self.grid(&palette, cx);
        let composer = self.composer.clone();
        let room = floating_room(window, spacing::S);
        let lift = BoxShadow::new(px(0.0), px(8.0), palette.shared.drop).blur_radius(px(24.0));
        let panel = div()
            .id("chat-emoji-picker")
            .debug_selector(|| "chat-emoji-picker".to_owned())
            .role(Role::Dialog)
            .aria_label(text(Key::ChatEmoji, self.language))
            .occlude()
            .absolute()
            .bottom_0()
            .left_0()
            .w_full()
            .max_w(px(MAX_WIDTH))
            .h(px(HEIGHT).min(room.height))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .p(px(spacing::S))
            .rounded(px(radius::LG))
            .bg(menu_fill(&palette))
            .border_1()
            .border_color(palette.border)
            .shadow(vec![lift])
            .capture_key_down(cx.listener(Self::on_key))
            // The tab's Escape, which would close the drawer.
            .on_action(cx.listener(|picker, _: &CloseDrawer, window, cx| picker.back(window, cx)))
            .on_mouse_down_out(
                cx.listener(move |picker, event: &gpui::MouseDownEvent, _, cx| {
                    if !composer
                        .get()
                        .is_some_and(|at| at.contains(&event.position))
                    {
                        picker.close(cx);
                    }
                }),
            )
            .child(self.search.clone())
            .child(tabs)
            .child(
                div()
                    .debug_selector(|| "chat-emoji-caption".to_owned())
                    .flex_none()
                    .h(px(16.0))
                    .truncate()
                    .px(px(spacing::XS))
                    .text_size(px(font_size::CAPTION))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.text_muted)
                    .child(caption),
            )
            .child(grid);
        deferred(panel).with_priority(1).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(query: &str, language: Language) -> Vec<SharedString> {
        found(query, &["Kappa".into()], language)
            .into_iter()
            .map(|cell| cell.writes)
            .collect()
    }

    #[test]
    fn an_emoji_is_found_by_its_words_in_every_language() {
        assert_eq!(names("feu", Language::French)[0], "🔥");
        assert_eq!(names("fire", Language::French)[0], "🔥");
        assert_eq!(names("rocket", Language::English)[0], "🚀");
        assert_eq!(names("fusée", Language::English), [""; 0]);
        // Without accents or capitals, and an apostrophe of either kind.
        assert!(names("EPEES", Language::French).contains(&"⚔️".into()));
        assert!(names("coeur bleu", Language::French).contains(&"💙".into()));
        assert!(names("clin d'oeil", Language::French).contains(&"😉".into()));
        assert!(names("coracao azul", Language::Portuguese).contains(&"💙".into()));
        assert!(names("aviao", Language::Portuguese).contains(&"✈️".into()));
        assert!(names("lampada", Language::Portuguese).contains(&"💡".into()));
        for (language, [heart, plane, bulb]) in [
            (Language::Spanish, ["corazon azul", "avion", "bombilla"]),
            (Language::German, ["blaues herz", "flugzeug", "gluhbirne"]),
            (Language::Russian, ["синее сердце", "самолет", "лампочка"]),
        ] {
            assert!(names(heart, language).contains(&"💙".into()), "{heart}");
            assert!(names(plane, language).contains(&"✈️".into()), "{plane}");
            assert!(names(bulb, language).contains(&"💡".into()), "{bulb}");
        }
        assert!(names("fussball", Language::German).contains(&"⚽".into()));
        assert_eq!(names("kap", Language::English)[0], "Kappa");
        assert_eq!(names("zzzzzz", Language::English), [""; 0]);
    }

    #[test]
    fn the_arrows_stay_on_the_grid() {
        // Three lines of 8, 8 and 3.
        let go = |at, key| moved(at, key, 19, 8);
        assert_eq!(go(None, "down"), Some(0));
        assert_eq!(go(None, "up"), None);
        assert_eq!(go(Some(0), "left"), Some(0));
        assert_eq!(go(Some(18), "right"), Some(18));
        assert_eq!(go(Some(1), "down"), Some(9));
        assert_eq!(go(Some(14), "down"), Some(18));
        assert_eq!(go(Some(17), "down"), Some(17));
        assert_eq!(go(Some(3), "up"), None);
        assert_eq!(moved(None, "down", 0, 8), None);
    }

    #[test]
    fn no_emoji_is_listed_twice() {
        let mut seen = std::collections::HashSet::new();
        for emoji in CATEGORIES.iter().flat_map(|(_, _, list)| *list) {
            assert!(seen.insert(emoji.0), "{}", emoji.0);
            for language in Language::ALL {
                assert!(!emoji::words(emoji, language).is_empty(), "{}", emoji.0);
            }
        }
    }
}
