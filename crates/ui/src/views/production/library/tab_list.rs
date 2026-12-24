//! The library's list in the Library tab (ADR-0354): one kind of file at
//! a time, only those Open Record made, one line each with a thumbnail.
//!
//! The list is a list box, one Tab stop: Up and Down, Page Up and Page
//! Down, Home and End choose a file, Enter or a double click plays it. The
//! tab shows the file chosen beside the list, with what can be done with
//! it ([`LibraryView::chosen_actions`]). Only the lines in view are laid
//! out, so a folder of thousands of files costs no more than a screenful;
//! thumbnails are read for those lines alone, one at a time, on the
//! background executor, and the last [`KEPT`] stay in memory.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui::{
    div, img, prelude::*, uniform_list, AnyElement, ClickEvent, Context, Div, EventEmitter,
    FocusHandle, FontWeight, ImageSource, KeyDownEvent, ObjectFit, RenderImage, Role,
    ScrollStrategy, Stateful, Task, UniformListScrollHandle, Window,
};
use openrecord_application::ports::recording_library::LibraryKind;
use openrecord_application::services::picture_fit::Fitted;

use super::model::{Busy, Row};
use super::LibraryView;
use crate::components::focus_ring;
use crate::locale::{text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, line_height, px, radius, spacing};

/// Height of a line, the gap under it included.
const LINE: f32 = 68.0;
/// Gap between two lines.
const GAP: f32 = 4.0;
/// Width and height of a thumbnail.
const THUMBNAIL: (f32, f32) = (96.0, 54.0);
/// Thumbnails kept.
const KEPT: usize = 200;
/// Lines Page Up and Page Down move by.
const PAGE: usize = 8;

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
    pub name: gpui::SharedString,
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
    thumbnails: Thumbnails,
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
    /// Lines in view without a thumbnail, first line last.
    wanted: Vec<PathBuf>,
    /// Reads those wanted, one after the other.
    task: Option<Task<()>>,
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
        view.tab = Some(TabList {
            chosen: None,
            focus: cx.focus_handle().tab_stop(true),
            scroll: UniformListScrollHandle::new(),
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
        self.sync_stops(cx);
        self.keep_selection(cx);
        self.reload(cx);
    }

    /// The file chosen, if any.
    pub(in crate::views) fn chosen(&self) -> Option<Chosen> {
        let (index, row) = self.chosen_row()?;
        Some(Chosen {
            path: row.path.clone(),
            name: row.name.clone(),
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

    /// Choose the file of line `index`, or the last one past the end.
    pub(in crate::views) fn choose(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(last) = self.model.rows.len().checked_sub(1) else {
            return;
        };
        let index = index.min(last);
        let path = self.model.rows[index].path.clone();
        let Some(tab) = &mut self.tab else { return };
        tab.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
        if tab.chosen.as_ref() != Some(&path) {
            tab.chosen = Some(path);
            // A question is about the file it was asked for.
            self.model.keep();
            cx.emit(LibraryEvent::Chosen);
        }
        cx.notify();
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
        let last = self.model.rows.len().saturating_sub(1);
        let to = match event.keystroke.key.as_str() {
            "down" => at.map_or(0, |at| at + 1),
            "up" => at.map_or(0, |at| at.saturating_sub(1)),
            "pagedown" => at.map_or(0, |at| at + PAGE),
            "pageup" => at.map_or(0, |at| at.saturating_sub(PAGE)),
            "home" => 0,
            "end" => last,
            "enter" | "space" => {
                if at.is_some() && !event.is_held {
                    cx.emit(LibraryEvent::Play);
                }
                cx.stop_propagation();
                return;
            }
            _ => return,
        };
        cx.stop_propagation();
        self.choose(to, cx);
    }

    /// The tab's list: a line a file.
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
        let list = div()
            .id("library-list")
            .relative()
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .flex_col();
        if let Some(placeholder) = self.placeholder(language, palette) {
            return list.child(placeholder).into_any_element();
        }
        let ringed = tab.focus.is_focused(window) && window.last_input_was_keyboard();
        let palette = *palette;
        let lines = uniform_list(
            "library-lines",
            self.model.rows.len(),
            cx.processor(move |view, range: std::ops::Range<usize>, window, cx| {
                view.want_thumbnails(range.clone(), window, cx);
                range
                    .filter_map(|index| view.line(index, language, &palette, cx))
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

    /// The line of the file at `index`.
    fn line(
        &self,
        index: usize,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<Stateful<Div>> {
        let row = self.model.rows.get(index)?;
        let tab = self.tab.as_ref()?;
        let chosen = tab.chosen.as_ref() == Some(&row.path);
        let picture = match tab.thumbnails.made.get(&row.path) {
            Some(Thumbnail::Shown(image)) => Some(
                img(ImageSource::Render(Arc::clone(image)))
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            ),
            _ => None,
        };
        let details = match row.state {
            Some(state) => format!("{} · {}", text(state, language), row.details).into(),
            None => row.details.clone(),
        };
        let line = div()
            .h(px(LINE - GAP))
            .w_full()
            .flex()
            .items_center()
            .gap(px(spacing::S))
            .px(px(spacing::XS))
            .rounded(px(radius::MD))
            .border_1()
            .border_color(if chosen {
                palette.shared.accent_edge
            } else {
                gpui::transparent_black()
            })
            .when(chosen, |line| line.bg(palette.raised))
            .when(!chosen, |line| {
                let hover = palette.raised_hover;
                line.hover(move |style| style.bg(hover))
            })
            .child(
                div()
                    .flex_none()
                    .w(px(THUMBNAIL.0))
                    .h(px(THUMBNAIL.1))
                    .rounded(px(radius::SM))
                    .overflow_hidden()
                    .bg(gpui::black())
                    .children(picture),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(font_size::LABEL))
                            .line_height(px(line_height::LABEL))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(palette.text)
                            .child(row.name.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(font_size::CAPTION))
                            .text_color(palette.text_muted)
                            .child(details),
                    ),
            );
        Some(
            div()
                .id(("library-line", index))
                .role(Role::ListBoxOption)
                .aria_label(row.name.clone())
                .aria_selected(chosen)
                .aria_position_in_set(index + 1)
                .aria_size_of_set(self.model.rows.len())
                .h(px(LINE))
                .w_full()
                .cursor_pointer()
                .debug_selector(move || format!("library-line-{index}"))
                .on_click(cx.listener(move |view, event: &ClickEvent, _, cx| {
                    view.choose(index, cx);
                    if event.click_count() == 2 && !event.is_keyboard() {
                        cx.emit(LibraryEvent::Play);
                    }
                }))
                .child(line),
        )
    }

    /// The lines `range` are in view: read the thumbnails they lack.
    fn want_thumbnails(
        &mut self,
        range: std::ops::Range<usize>,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(tab) = &mut self.tab else { return };
        let thumbnails = &mut tab.thumbnails;
        thumbnails.wanted.clear();
        let rows = self.model.rows.get(range).unwrap_or_default();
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
        let room = physical(
            (f32::from(px(THUMBNAIL.0)), f32::from(px(THUMBNAIL.1))),
            window.scale_factor(),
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
            thumbnails.made.insert(path, Thumbnail::Shown(image));
        }
        while thumbnails.order.len() > KEPT {
            let oldest = thumbnails.order.pop_front();
            if let Some(Thumbnail::Shown(image)) =
                oldest.and_then(|oldest| thumbnails.made.remove(&oldest))
            {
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

/// What the list of `kind` is called.
pub(in crate::views) fn kind_label(kind: Option<LibraryKind>) -> Key {
    match kind {
        Some(LibraryKind::Replay) => Key::LibraryReplays,
        Some(LibraryKind::Screenshot) => Key::LibraryScreenshots,
        Some(LibraryKind::Recording) | None => Key::LibraryRecordings,
    }
}
