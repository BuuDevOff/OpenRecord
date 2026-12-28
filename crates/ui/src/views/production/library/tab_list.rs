//! The library's grid in the Library tab (ADR-0354): one kind of file at a
//! time, only those Open Record made, one card each with a thumbnail. Above
//! it, a search by name, the order, and which files are shown.
//!
//! The grid is a list box, one Tab stop: the arrows, Page Up and Page
//! Down, Home and End choose a file, Enter or a double click plays it. The
//! tab shows the file chosen beside the grid, with what can be done with
//! it ([`LibraryView::chosen_actions`]). Only the cards in view are laid
//! out, so a folder of thousands of files costs no more than a screenful;
//! thumbnails are read for those cards alone, one at a time, on the
//! background executor. The last [`KEPT_BYTES`] of them stay in memory, and
//! none once the tab is left. A video plays on its card while the pointer
//! rests there ([`glance`](super::glance)).

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui::{
    canvas, div, img, prelude::*, uniform_list, AnyElement, ClickEvent, Context, Div, Entity,
    EventEmitter, FocusHandle, FontWeight, ImageSource, KeyDownEvent, ObjectFit, RenderImage, Role,
    ScrollStrategy, SharedString, Stateful, Subscription, Task, UniformListScrollHandle, Window,
};
use openrecord_application::ports::recording_library::LibraryKind;
use openrecord_application::services::picture_fit::Fitted;
use openrecord_application::services::recording_library::{LibraryFilter, LibraryOrder};

use super::glance::{forget_image, Glance};
use super::grid::{Cells, GAP, INSET};
use super::model::{Busy, Period, Row};
use super::{filter_key, order_key, LibraryView};
use crate::components::{
    focus_ring, icon, rim, select, IconName, OnChange, TextInput, TextInputEvent,
};
use crate::locale::{fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{
    design, font_size, icon_size, line_height, px, radius, spacing, ui_scale, with_alpha, BLACK,
    WHITE,
};

/// Width and height thumbnails are made for, in logical pixels: about the
/// picture of a card.
const THUMBNAIL: (f32, f32) = (320.0, 180.0);
/// The same at most, in physical pixels.
const LARGEST_THUMBNAIL: (u32, u32) = (480, 270);
/// Bytes of thumbnails kept, but for those in view.
const KEPT_BYTES: usize = 24 << 20;
/// Thumbnails kept, those that cannot be shown included.
const KEPT: usize = 1_000;
/// The longest search, in bytes.
const SEARCH_BYTES: usize = 200;
/// The width the grid is first drawn for, before it is laid out.
const FIRST_WIDTH: f32 = 1_200.0;

/// What the list tells the tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::views) enum LibraryEvent {
    /// Another file is chosen, or none is any more.
    Chosen,
    /// The file chosen is to be played.
    Play,
    /// The file chosen is about to be deleted: nothing may hold it.
    Deleting,
}

impl EventEmitter<LibraryEvent> for LibraryView {}

/// Waits until nothing in the tab holds a file open. Called on the
/// background executor before a deletion.
pub(in crate::views) type Release = Arc<dyn Fn() + Send + Sync>;

/// The file chosen in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::views) struct Chosen {
    /// The file.
    pub path: PathBuf,
    /// Its name.
    pub name: SharedString,
    /// When, how long, how large, which container.
    pub details: SharedString,
    /// Width and height of its picture, for a screenshot.
    pub pixels: Option<(u32, u32)>,
    /// How long it plays, when the list read it.
    pub duration: Option<Duration>,
    /// Whether it is being recorded.
    pub recording: bool,
    /// Its place in the list and the length of the list.
    pub place: (usize, usize),
}

/// What the list adds in the tab.
pub(super) struct TabList {
    chosen: Option<PathBuf>,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    cells: Cells,
    thumbnails: Thumbnails,
    /// The video playing under the pointer.
    glance: Entity<Glance>,
    /// The name searched.
    search: Entity<TextInput>,
    _search: Subscription,
    order: FocusHandle,
    filter: FocusHandle,
    period: FocusHandle,
    shelf: FocusHandle,
    /// Held while a picture is read from a file.
    reading: Arc<Mutex<()>>,
    release: Release,
}

/// A thumbnail, as far as it is known.
enum Thumbnail {
    /// It is being read, or cannot be shown.
    Missing,
    Shown(Arc<RenderImage>),
}

#[derive(Default)]
struct Thumbnails {
    made: HashMap<PathBuf, Thumbnail>,
    /// The files of `made`, oldest first.
    order: VecDeque<PathBuf>,
    /// What those shown take.
    bytes: usize,
    /// The files of the cards in view.
    in_view: Vec<PathBuf>,
    /// Those without a thumbnail, first card last.
    wanted: Vec<PathBuf>,
    /// Reads those wanted, one after the other.
    task: Option<Task<()>>,
}

impl Thumbnails {
    /// Take out the oldest past what is kept, never one in view: it would
    /// be read again at once, and push out another.
    fn take_oldest(&mut self) -> Option<Thumbnail> {
        if self.bytes <= KEPT_BYTES && self.order.len() <= KEPT {
            return None;
        }
        let at = self
            .order
            .iter()
            .position(|path| !self.in_view.contains(path))?;
        let oldest = self.order.remove(at)?;
        let thumbnail = self.made.remove(&oldest)?;
        self.bytes -= thumbnail.bytes();
        Some(thumbnail)
    }
}

impl Thumbnail {
    fn bytes(&self) -> usize {
        match self {
            Self::Missing => 0,
            Self::Shown(image) => image.as_bytes(0).map_or(0, <[u8]>::len),
        }
    }
}

/// `picture` as GPUI draws it: it takes the bytes as BGRA.
pub(in crate::views) fn render_image(picture: &Fitted) -> Option<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(picture.width, picture.height, picture.bgra.to_vec())?;
    Some(Arc::new(RenderImage::new([image::Frame::new(buffer)])))
}

/// The size `logical`, in logical pixels, takes on the screen.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // A size on a screen.
pub(in crate::views) fn physical(logical: (f32, f32), scale: f32) -> (u32, u32) {
    let side = |side: f32| (side * scale).round().max(0.0) as u32;
    (side(logical.0), side(logical.1))
}

impl LibraryView {
    /// The list of the tab, showing the files of `kind`. `reading` is held
    /// while a thumbnail is read; `release` is called before a deletion.
    pub(in crate::views) fn for_tab(
        kind: LibraryKind,
        reading: Arc<Mutex<()>>,
        release: Release,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let mut view = Self::new(cx);
        view.model.show_kind(kind);
        let glance = cx.new(Glance::new);
        // Its card changes with it.
        cx.observe(&glance, |_, _, cx| cx.notify()).detach();
        let search =
            cx.new(|cx| TextInput::named(Key::LibrarySearch, Key::LibrarySearch, SEARCH_BYTES, cx));
        let searched = cx.subscribe(&search, |view, field, event: &TextInputEvent, cx| {
            match event {
                TextInputEvent::Changed => {}
                TextInputEvent::Submitted => return,
                TextInputEvent::Cancelled => field.update(cx, |field, cx| field.set_text("", cx)),
            }
            let query = field.read(cx).text().to_owned();
            view.model.search(&query);
            view.rows_changed(cx);
        });
        let stop = || cx.focus_handle().tab_stop(true);
        view.tab = Some(TabList {
            chosen: None,
            focus: stop(),
            scroll: UniformListScrollHandle::new(),
            cells: Cells::in_width(FIRST_WIDTH),
            glance,
            search,
            _search: searched,
            order: stop(),
            filter: stop(),
            period: stop(),
            shelf: stop(),
            thumbnails: Thumbnails::default(),
            reading,
            release,
        });
        view
    }

    /// List the files of `kind` instead, and read the folder.
    pub(in crate::views) fn show_kind(&mut self, kind: LibraryKind, cx: &mut Context<'_, Self>) {
        if self.model.kind == Some(kind) {
            return;
        }
        self.model.show_kind(kind);
        self.rows_changed(cx);
        self.reload(cx);
    }

    /// Other files are listed, or in another order.
    pub(super) fn rows_changed(&mut self, cx: &mut Context<'_, Self>) {
        self.stop_glance(cx);
        self.sync_stops(cx);
        self.keep_selection(cx);
        self.show_chosen_card();
        cx.notify();
    }

    /// Scroll to the file chosen, or to the first one.
    fn show_chosen_card(&self) {
        let at = self.chosen_row().map_or(0, |(index, _)| index);
        if let Some(tab) = &self.tab {
            tab.scroll
                .scroll_to_item(at / tab.cells.columns, ScrollStrategy::Nearest);
        }
    }

    /// The tab is left: nothing plays and no picture stays in memory.
    pub(in crate::views) fn rest(&mut self, cx: &mut Context<'_, Self>) {
        self.stop_glance(cx);
        if let Some(tab) = &mut self.tab {
            for thumbnail in std::mem::take(&mut tab.thumbnails).made.into_values() {
                if let Thumbnail::Shown(image) = thumbnail {
                    forget_image(image, cx);
                }
            }
        }
    }

    fn stop_glance(&self, cx: &mut Context<'_, Self>) {
        if let Some(tab) = &self.tab {
            tab.glance.update(cx, Glance::stop);
        }
    }

    /// The file chosen, if any.
    pub(in crate::views) fn chosen(&self) -> Option<Chosen> {
        let (index, row) = self.chosen_row()?;
        Some(Chosen {
            path: row.path.clone(),
            name: row.name.clone(),
            details: row.details.clone(),
            pixels: row.pixels,
            duration: row.duration,
            recording: row.recording,
            place: (index, self.model.rows.len()),
        })
    }

    fn chosen_row(&self) -> Option<(usize, &Row)> {
        let chosen = self.tab.as_ref()?.chosen.as_ref()?;
        self.model
            .rows
            .iter()
            .enumerate()
            .find(|(_, row)| &row.path == chosen)
    }

    /// Choose the file of card `index`, or the last one past the end.
    pub(in crate::views) fn choose(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(last) = self.model.rows.len().checked_sub(1) else {
            return;
        };
        let index = index.min(last);
        let path = self.model.rows[index].path.clone();
        let Some(tab) = &mut self.tab else { return };
        tab.scroll
            .scroll_to_item(index / tab.cells.columns, ScrollStrategy::Nearest);
        if tab.chosen.as_ref() != Some(&path) {
            tab.chosen = Some(path);
            // A question is about the file it was asked for.
            self.model.keep();
            // It plays beside the grid from now on.
            self.stop_glance(cx);
            cx.emit(LibraryEvent::Chosen);
        }
        cx.notify();
    }

    /// Choose no file, and give the focus back to the grid. Returns whether
    /// one was chosen.
    pub(in crate::views) fn choose_none(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Some(tab) = &mut self.tab else {
            return false;
        };
        if tab.chosen.take().is_none() {
            return false;
        }
        tab.focus.focus(window, cx);
        self.model.keep();
        cx.emit(LibraryEvent::Chosen);
        cx.notify();
        true
    }

    /// Choose the file after the one chosen, or the one before.
    pub(in crate::views) fn choose_next(&mut self, forward: bool, cx: &mut Context<'_, Self>) {
        let at = self.chosen_row().map(|(index, _)| index);
        let next = match (at, forward) {
            (None, _) => 0,
            (Some(at), true) => at + 1,
            (Some(at), false) => at.saturating_sub(1),
        };
        self.choose(next, cx);
    }

    /// Drop the choice once its file is no longer listed.
    pub(super) fn keep_selection(&mut self, cx: &mut Context<'_, Self>) {
        let listed = self.chosen_row().is_some();
        if let Some(tab) = &mut self.tab {
            if !listed && tab.chosen.take().is_some() {
                cx.emit(LibraryEvent::Chosen);
            }
        }
    }

    /// `path` is about to be deleted: the tab lets it go. Returns what to
    /// wait for on the background executor first.
    pub(super) fn release_for_deletion(
        &self,
        path: &Path,
        cx: &mut Context<'_, Self>,
    ) -> Option<Release> {
        let tab = self.tab.as_ref()?;
        self.stop_glance(cx);
        if tab.chosen.as_deref() == Some(path) {
            cx.emit(LibraryEvent::Deleting);
        }
        Some(Arc::clone(&tab.release))
    }

    /// Drop the question about a deletion, if it is asked. Returns whether
    /// it was.
    pub(in crate::views) fn drop_question(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let asked = self.model.question.is_some();
        if asked {
            self.keep(window, cx);
        }
        asked
    }

    /// What can be done with the file chosen: the buttons of its line in
    /// the dock.
    pub(in crate::views) fn chosen_actions(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let (index, row) = self.chosen_row()?;
        let actions = self.file_actions(index, row, language, palette, window, cx);
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(spacing::XS))
                .children(actions),
        )
    }

    /// The Tab stop of the list.
    #[cfg(test)]
    pub(in crate::views) fn list_focus(&self) -> Option<FocusHandle> {
        self.tab.as_ref().map(|tab| tab.focus.clone())
    }

    fn on_list_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let at = self.chosen_row().map(|(index, _)| index);
        let key = event.keystroke.key.as_str();
        if key == "enter" || key == "space" {
            if at.is_some() && !event.is_held {
                cx.emit(LibraryEvent::Play);
            }
            cx.stop_propagation();
            return;
        }
        let cells = self.tab.as_ref().map(|tab| tab.cells);
        if let Some(to) = cells.and_then(|cells| cells.for_key(at, self.model.rows.len(), key)) {
            cx.stop_propagation();
            self.choose(to, cx);
        }
    }

    /// The search, the order and what is shown, above the grid.
    pub(in crate::views) fn tab_controls(
        &self,
        language: Language,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let tab = self.tab.as_ref()?;
        let order = Self::drop_down(
            ("library-order", Key::LibrarySort),
            &LibraryOrder::ALL.map(order_key),
            position(&LibraryOrder::ALL, self.model.order),
            &tab.order,
            (language, palette, window),
            cx,
            |view, index| {
                if let Some(order) = LibraryOrder::ALL.get(index) {
                    view.model.show_order(*order);
                }
            },
        );
        // Every screenshot is finished: there is nothing to choose from.
        let filtered = self.model.kind != Some(LibraryKind::Screenshot);
        let filter = filtered.then(|| {
            Self::drop_down(
                ("library-filter", Key::LibraryShow),
                &LibraryFilter::ALL.map(filter_key),
                position(&LibraryFilter::ALL, self.model.filter),
                &tab.filter,
                (language, palette, window),
                cx,
                |view, index| {
                    if let Some(filter) = LibraryFilter::ALL.get(index) {
                        view.model.show_filter(*filter);
                    }
                },
            )
        });
        let period = Self::drop_down(
            ("library-period", Key::LibraryPeriod),
            &Period::ALL.map(period_key),
            position(&Period::ALL, self.model.period),
            &tab.period,
            (language, palette, window),
            cx,
            |view, index| {
                if let Some(period) = Period::ALL.get(index) {
                    view.model.show_period(*period);
                }
            },
        );
        let (shown, total) = (self.model.rows.len(), self.model.total());
        let count = if shown == total {
            total.to_string()
        } else {
            fill(
                Key::LibraryPlace,
                language,
                &[("index", &shown.to_string()), ("count", &total.to_string())],
            )
        };
        Some(
            div()
                .flex()
                .flex_none()
                .flex_wrap()
                .items_center()
                .gap(px(spacing::S))
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w(px(200.0))
                        .max_w(px(360.0))
                        .items_center()
                        .gap(px(spacing::S))
                        .child(icon(IconName::Search, icon_size::MD, palette.text_muted))
                        .child(div().flex_1().min_w(px(0.0)).child(tab.search.clone()))
                        .debug_selector(|| "library-search".to_owned()),
                )
                .children(self.shelf_control(&tab.shelf, language, palette, window, cx))
                .child(order)
                .children(filter)
                .child(period)
                .child(
                    div()
                        .flex_none()
                        .px(px(spacing::XS))
                        .text_size(px(font_size::LABEL))
                        .text_color(palette.text_muted)
                        .child(count)
                        .debug_selector(|| "library-count".to_owned()),
                ),
        )
    }

    /// A drop-down over `options`, `selected` chosen: another one chosen is
    /// handed to `pick`, then the grid drawn again.
    fn drop_down(
        names: (&'static str, Key),
        options: &[Key],
        selected: usize,
        focus: &FocusHandle,
        look: (Language, &Palette, &Window),
        cx: &mut Context<'_, Self>,
        pick: impl Fn(&mut Self, usize) + 'static,
    ) -> Div {
        let options: Vec<SharedString> = options
            .iter()
            .map(|option| SharedString::new_static(text(*option, look.0)))
            .collect();
        Self::drop_down_of(names, &options, selected, focus, look, cx, pick)
    }

    /// [`Self::drop_down`] over options already said.
    pub(super) fn drop_down_of(
        (id, name): (&'static str, Key),
        options: &[SharedString],
        selected: usize,
        focus: &FocusHandle,
        (language, palette, window): (Language, &Palette, &Window),
        cx: &mut Context<'_, Self>,
        pick: impl Fn(&mut Self, usize) + 'static,
    ) -> Div {
        let this = cx.entity().downgrade();
        let on_select: OnChange<usize> = Rc::new(move |index, _, cx| {
            let _ = this.update(cx, |view, cx| {
                pick(view, index);
                view.rows_changed(cx);
            });
        });
        let ringed = focus.is_focused(window) && window.last_input_was_keyboard();
        div()
            .flex_none()
            .child(
                select(id, options, selected, focus, ringed, palette, &on_select)
                    .aria_label(text(name, language)),
            )
            .debug_selector(move || id.to_owned())
    }

    /// The tab's grid: a card a file.
    pub(super) fn tab_rows(
        &self,
        language: Language,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let Some(tab) = &self.tab else {
            return gpui::Empty.into_any_element();
        };
        tab.glance.read(cx).forget_place();
        let this = cx.entity().downgrade();
        let drawn = tab.cells;
        let measure = canvas(
            move |bounds, window, cx| {
                let cells = Cells::in_width(design(bounds.size.width));
                if cells != drawn {
                    // Drawn again once this frame is over.
                    window.defer(cx, move |_, cx| {
                        let _ = this.update(cx, |view, cx| view.lay_out(cells, cx));
                    });
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full();
        let list = div()
            .id("library-list")
            .relative()
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .child(measure);
        if let Some(placeholder) = self.placeholder(language, palette) {
            return list
                .items_center()
                .justify_center()
                .child(
                    placeholder
                        .max_w(px(420.0))
                        .text_center()
                        .text_size(px(font_size::BODY)),
                )
                .into_any_element();
        }
        let ringed = tab.focus.is_focused(window) && window.last_input_was_keyboard();
        let palette = *palette;
        let count = self.model.rows.len();
        let cells = tab.cells;
        let lines = uniform_list(
            "library-rows",
            cells.rows(count),
            cx.processor(move |view, range: std::ops::Range<usize>, window, cx| {
                let first = range.start * cells.columns;
                let end = (range.end * cells.columns).min(view.model.rows.len());
                view.want_thumbnails(first..end, window, cx);
                range
                    .map(|row| {
                        let first = row * cells.columns;
                        div()
                            .h(px(cells.height() + GAP))
                            .w_full()
                            .flex()
                            .gap(px(GAP))
                            .children(
                                (first..first + cells.columns)
                                    .filter_map(|index| view.card(index, language, &palette, cx)),
                            )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&tab.scroll)
        .size_full();
        list.track_focus(&tab.focus)
            .role(Role::ListBox)
            .aria_label(text(kind_label(self.model.kind), language))
            .on_key_down(cx.listener(Self::on_list_key))
            .child(lines)
            .when(ringed, |list| {
                list.child(focus_ring(radius::MD, 0.0, &palette))
            })
            .debug_selector(|| "library-list".to_owned())
            .into_any_element()
    }

    /// The grid has another width: the card chosen stays in view.
    fn lay_out(&mut self, cells: Cells, cx: &mut Context<'_, Self>) {
        let Some(tab) = &mut self.tab else { return };
        let moved = tab.cells.columns != cells.columns;
        tab.cells = cells;
        if moved && self.chosen_row().is_some() {
            self.show_chosen_card();
        }
        cx.notify();
    }

    /// The card of the file at `index`.
    fn card(
        &self,
        index: usize,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<Stateful<Div>> {
        let row = self.model.rows.get(index)?;
        let tab = self.tab.as_ref()?;
        let chosen = tab.chosen.as_ref() == Some(&row.path);
        let words = div()
            .flex()
            .flex_col()
            .px(px(spacing::XS))
            .child(
                div()
                    .truncate()
                    .text_size(px(font_size::BODY))
                    .line_height(px(line_height::BODY))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.text)
                    .child(row.name.clone()),
            )
            .child(
                div()
                    .truncate()
                    .text_size(px(font_size::CAPTION))
                    .line_height(px(line_height::CAPTION))
                    .text_color(palette.text_muted)
                    .child(row.summary.clone()),
            );
        let accent = palette.shared.accent_edge;
        let path = row.path.clone();
        Some(
            div()
                .id(("library-line", index))
                .role(Role::ListBoxOption)
                .aria_label(if row.favourite {
                    fill(Key::LibraryFavouriteName, language, &[("name", &row.name)]).into()
                } else {
                    row.name.clone()
                })
                .aria_selected(chosen)
                .aria_position_in_set(index + 1)
                .aria_size_of_set(self.model.rows.len())
                .flex_none()
                .w(px(tab.cells.width))
                .h(px(tab.cells.height()))
                .flex()
                .flex_col()
                .gap(px(spacing::S))
                .p(px(INSET))
                .rounded(px(radius::LG))
                .border_1()
                .shadow(vec![rim(palette.specular)])
                .cursor_pointer()
                .map(|card| {
                    if chosen {
                        card.bg(palette.selected).border_color(accent)
                    } else {
                        let hover = palette.raised_hover;
                        card.bg(palette.raised)
                            .border_color(palette.border)
                            .hover(move |style| style.bg(hover).border_color(accent))
                    }
                })
                .debug_selector(move || format!("library-line-{index}"))
                .on_hover(cx.listener(move |view, inside: &bool, window, cx| {
                    view.point_at(&path, *inside, window, cx);
                }))
                .on_click(cx.listener(move |view, event: &ClickEvent, _, cx| {
                    if event.click_count() == 2 && !event.is_keyboard() {
                        // The first click chose the file, and may have moved
                        // another card under the pointer.
                        cx.emit(LibraryEvent::Play);
                    } else {
                        view.choose(index, cx);
                    }
                }))
                .child(self.card_picture(index, row, tab, language, cx))
                .child(words),
        )
    }

    /// The picture of a card: the thumbnail, or the video under the
    /// pointer, with how long it is and where it stands.
    fn card_picture(
        &self,
        index: usize,
        row: &Row,
        tab: &TabList,
        language: Language,
        cx: &Context<'_, Self>,
    ) -> Div {
        let thumbnail = match tab.thumbnails.made.get(&row.path) {
            Some(Thumbnail::Shown(image)) => Some(
                img(ImageSource::Render(Arc::clone(image)))
                    .size_full()
                    .rounded(px(radius::SM))
                    .object_fit(ObjectFit::Contain),
            ),
            _ => None,
        };
        let photo = self.model.kind == Some(LibraryKind::Screenshot);
        let blank = thumbnail.is_none().then(|| {
            let name = match (row.recording, photo) {
                (true, _) => IconName::Record,
                (false, true) => IconName::Screenshot,
                (false, false) => IconName::Play,
            };
            icon(name, icon_size::LG, with_alpha(WHITE, 0.35))
        });
        let label = |words: SharedString| {
            div()
                .absolute()
                .px(px(6.0))
                .rounded(px(radius::SM))
                .bg(with_alpha(BLACK, 0.72))
                .text_size(px(font_size::CAPTION))
                .line_height(px(line_height::CAPTION + 2.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(with_alpha(WHITE, 1.0))
                .child(words)
        };
        let glance = tab.glance.read(cx);
        let under_pointer = glance.is_of(&row.path);
        // What plays covers the picture but not what is written on it.
        let plays = under_pointer && glance.is_shown();
        div()
            .relative()
            .flex_none()
            .w_full()
            .h(px(tab.cells.picture().1))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(radius::SM))
            .overflow_hidden()
            .bg(gpui::black())
            .children(thumbnail.filter(|_| !plays))
            .children(blank.filter(|_| !plays))
            .children(under_pointer.then(|| tab.glance.clone()))
            .children(row.state.map(|state| {
                label(SharedString::new_static(text(state, language)))
                    .top(px(6.0))
                    .left(px(6.0))
                    .max_w(px(tab.cells.picture().0 - 12.0))
                    .truncate()
                    .debug_selector(move || format!("library-state-{index}"))
            }))
            .children(row.favourite.then(|| {
                div()
                    .absolute()
                    .top(px(6.0))
                    .right(px(6.0))
                    .p(px(3.0))
                    .rounded(px(radius::SM))
                    .bg(with_alpha(BLACK, 0.72))
                    .child(icon(IconName::Star, icon_size::SM, with_alpha(WHITE, 1.0)))
                    .debug_selector(move || format!("library-star-{index}"))
            }))
            .children(
                row.badge
                    .clone()
                    .map(|badge| label(badge).right(px(6.0)).bottom(px(6.0))),
            )
    }

    /// The pointer came on the card of `path`, or left it.
    fn point_at(&self, path: &Path, inside: bool, window: &Window, cx: &mut Context<'_, Self>) {
        let Some(tab) = &self.tab else { return };
        if !inside {
            tab.glance.update(cx, |glance, cx| glance.end(path, cx));
            return;
        }
        let deleting = matches!(self.model.busy, Some(Busy::Deleting(_)));
        let photo = self.model.kind == Some(LibraryKind::Screenshot);
        let recorded = self.model.row(path).is_none_or(|row| row.recording);
        // The one chosen plays beside the grid.
        if deleting || photo || recorded || tab.chosen.as_deref() == Some(path) {
            return;
        }
        let room = physical(tab.cells.picture(), window.scale_factor() * ui_scale());
        tab.glance.update(cx, |glance, cx| {
            glance.begin(path.to_path_buf(), room, window, cx);
        });
    }

    /// The cards `range` are in view: read the thumbnails they lack.
    fn want_thumbnails(
        &mut self,
        range: std::ops::Range<usize>,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(tab) = &mut self.tab else { return };
        let thumbnails = &mut tab.thumbnails;
        let rows = self.model.rows.get(range).unwrap_or_default();
        thumbnails.in_view.clear();
        thumbnails
            .in_view
            .extend(rows.iter().map(|row| row.path.clone()));
        thumbnails.wanted.clear();
        thumbnails.wanted.extend(
            rows.iter()
                .rev()
                .filter(|row| !row.recording && !thumbnails.made.contains_key(&row.path))
                .map(|row| row.path.clone()),
        );
        if thumbnails.wanted.is_empty() || thumbnails.task.is_some() {
            return;
        }
        let Some(pictures) = cx
            .try_global::<UiServices>()
            .and_then(|services| services.media.pictures.clone())
        else {
            return;
        };
        let reading = Arc::clone(&tab.reading);
        let room = physical(THUMBNAIL, window.scale_factor() * ui_scale());
        let room = (
            room.0.min(LARGEST_THUMBNAIL.0),
            room.1.min(LARGEST_THUMBNAIL.1),
        );
        tab.thumbnails.task = Some(cx.spawn_in(window, async move |this, cx| {
            while let Ok(Some((path, photo))) = this.update(cx, |view, _| view.next_wanted()) {
                let (pictures, reading) = (Arc::clone(&pictures), Arc::clone(&reading));
                let (path, image) = cx
                    .background_executor()
                    .spawn(async move {
                        let _reading = reading.lock().unwrap_or_else(PoisonError::into_inner);
                        let read = if photo {
                            pictures.photo(&path, room)
                        } else {
                            pictures.first_picture(&path, room)
                        };
                        let image = read.ok().as_ref().and_then(render_image);
                        (path, image)
                    })
                    .await;
                let kept = this.update_in(cx, |view, window, cx| {
                    view.keep_thumbnail(path, image, window);
                    cx.notify();
                });
                if kept.is_err() {
                    return;
                }
            }
        }));
    }

    /// The next thumbnail to read, and whether it is of a screenshot;
    /// `None` ends the task that reads them. None is read while a file is
    /// being deleted.
    fn next_wanted(&mut self) -> Option<(PathBuf, bool)> {
        let deleting = matches!(self.model.busy, Some(Busy::Deleting(_)));
        let photo = self.model.kind == Some(LibraryKind::Screenshot);
        let thumbnails = &mut self.tab.as_mut()?.thumbnails;
        let next = if deleting {
            None
        } else {
            thumbnails.wanted.pop()
        };
        let Some(path) = next else {
            thumbnails.task = None;
            return None;
        };
        thumbnails.made.insert(path.clone(), Thumbnail::Missing);
        thumbnails.order.push_back(path.clone());
        Some((path, photo))
    }

    /// Keep the thumbnail of `path`, and forget the oldest past [`KEPT`].
    fn keep_thumbnail(
        &mut self,
        path: PathBuf,
        image: Option<Arc<RenderImage>>,
        window: &mut Window,
    ) {
        let Some(tab) = &mut self.tab else { return };
        let thumbnails = &mut tab.thumbnails;
        if let Some(image) = image {
            let thumbnail = Thumbnail::Shown(image);
            thumbnails.bytes += thumbnail.bytes();
            thumbnails.made.insert(path, thumbnail);
        }
        while let Some(oldest) = thumbnails.take_oldest() {
            if let Thumbnail::Shown(image) = oldest {
                let _ = window.drop_image(image);
            }
        }
    }

    /// The names of the files listed.
    #[cfg(test)]
    pub(in crate::views) fn listed(&self) -> Vec<String> {
        self.model
            .rows
            .iter()
            .map(|row| row.name.to_string())
            .collect()
    }

    /// How many thumbnails are shown.
    #[cfg(test)]
    pub(in crate::views) fn thumbnails_shown(&self) -> usize {
        self.tab.as_ref().map_or(0, |tab| {
            tab.thumbnails
                .made
                .values()
                .filter(|thumbnail| matches!(thumbnail, Thumbnail::Shown(_)))
                .count()
        })
    }
}

/// Where `chosen` is among `all`.
fn position<T: PartialEq + Copy>(all: &[T], chosen: T) -> usize {
    all.iter()
        .position(|one| *one == chosen)
        .unwrap_or_default()
}

/// The label of `period`.
fn period_key(period: Period) -> Key {
    match period {
        Period::Any => Key::LibraryPeriodAny,
        Period::Day => Key::LibraryPeriodDay,
        Period::Week => Key::LibraryPeriodWeek,
        Period::Month => Key::LibraryPeriodMonth,
    }
}

/// What the list of `kind` is called.
pub(in crate::views) fn kind_label(kind: Option<LibraryKind>) -> Key {
    match kind {
        Some(LibraryKind::Replay) => Key::LibraryReplays,
        Some(LibraryKind::Screenshot) => Key::LibraryScreenshots,
        Some(LibraryKind::Recording) | None => Key::LibraryRecordings,
    }
}
