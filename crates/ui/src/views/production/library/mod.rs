//! The recordings library (`TASK.md` 8.7, ADR-0122): the recordings
//! folder's files in the right rail's dock, newest first, each with its
//! name, when it was written, how long it lasts, its size and its
//! container, and what can be done with it: Show in folder, Convert to
//! MP4 for a finished recording a classic MP4 can hold (a copy next to it;
//! the recording stays), Export stems for a finished recording with sound (each audio
//! track to a WAV file named after it, in a folder next to the recording,
//! with its progress and a Cancel; ADR-0204), and Delete after a question
//! that names the file. Delete moves the file, with its recovery journal,
//! to the system's recycle bin, where it can be restored (ADR-0228); where
//! Open Record does not reach a recycle bin yet, Delete is disabled and
//! says so. Show in folder says when the file is no longer there.
//!
//! Above the list, Refresh reads the folder again, Open folder opens
//! it in the system's file manager and Copy name puts the folder's name
//! on the clipboard (ADR-0206). Below them, Sort cycles the order of the
//! list (newest, oldest, name, largest, longest) and Show which files it
//! shows (all, finished, repaired copies, those that need a look, those
//! being recorded), without reading the folder again. The result of a
//! conversion or an export is also kept in the notification centre, as it
//! may end while the user looks elsewhere. The list is read when the dock
//! opens, after each conversion, export or deletion, and while it is shown
//! each time Open Record writes or finishes a file there ([`follow`]), one
//! read at a time (asked for again meanwhile, the folder is read once more
//! after); the files being recorded are listed without being read, and
//! cannot be deleted. A subfolder that could not be read is said above the
//! list.
//!
//! Every action works only with its port in
//! [`crate::media::MediaServices`]: without one the button is drawn
//! disabled and says why, in its tooltip and its accessible description.
//! Each control is a Tab stop with the focus ring; the question takes the
//! focus to Keep, and Escape drops it and gives the focus back to the
//! row's Delete. Every port call runs on the background executor; the
//! folder opener hands its request to the platform. Nothing here logs a
//! path.
//!
//! The Library tab ([`crate::views::library`]) lists with the same view,
//! one kind of file at a time ([`tab_list`]).

mod clips;
pub(in crate::views) mod cut;
mod follow;
pub(in crate::views) mod glance;
mod grid;
pub(in crate::views) mod model;
pub(in crate::views) mod tab_list;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use gpui::{
    div, prelude::*, AnyElement, App, Context, Div, ElementId, FocusHandle, FontWeight, Role,
    SharedString, Stateful, Window,
};
use openrecord_application::cancellation::{cancellation_pair, Canceller};
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::recorder::RecorderStatus;
use openrecord_application::ports::recording_library::{Library, LibraryError, LibraryKind};
use openrecord_application::ports::recordings_folder::FolderSource;
use openrecord_application::ports::remux::stems::StemsExported;
use openrecord_application::ports::remux::RemuxError;
use openrecord_application::services::recording_library::{LibraryFilter, LibraryOrder};
use openrecord_application::services::remux::stems::StemFailure;
use openrecord_application::services::remux::RemuxFailure;

use self::model::{
    name_of, stems_message, Abilities, Allowed, Deletion, LibraryModel, Outcome, ReadAnswer, Row,
    CONVERT_HINT, DELETE_LABEL, KEEP_LABEL, STEMS_HINT,
};
use self::tab_list::TabList;
use super::actions::CloseDrawer;
use crate::components::{focus_ring, ghost_button, tooltip};
use crate::locale::{fill, text, Key, Language};
use crate::native::clipboard::copy_text;
use crate::native::notifications::{self, Notification, NotificationTone};
use crate::native::BackgroundEvent;
use crate::services::UiServices;
use crate::theme::{Appearance, Palette};
use crate::tokens::{font_size, line_height, px, radius, spacing};

/// The last part of `folder`: what Copy name copies. `None` for a root
/// or an empty path.
fn folder_name(folder: &Path) -> Option<String> {
    folder
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
}

/// What the library and the notification centre say of a conversion of
/// `path` (ADR-0206): how it ended, for the status line, and a
/// notification in `language` unless the user cancelled it.
fn conversion_said(
    path: &Path,
    result: &Result<openrecord_application::ports::remux::Remuxed, RemuxFailure>,
    language: Language,
) -> (Outcome, Option<Notification>) {
    match result {
        Ok(remuxed) => {
            let outcome = Outcome::Converted {
                name: name_of(&remuxed.output),
            };
            let notification = Notification::new(NotificationTone::Done, outcome.say(language))
                .with_body(text(Key::LibraryConvertedBody, language))
                .told_outside(BackgroundEvent::RemuxFinished);
            (outcome, Some(notification))
        }
        Err(RemuxFailure::Remux(RemuxError::Cancelled)) => (Outcome::Cancelled, None),
        Err(failure) => {
            let outcome = Outcome::NotConverted {
                name: name_of(path),
                failure: failure.to_string(),
            };
            let notification = Notification::new(NotificationTone::Failure, outcome.say(language))
                .with_body(text(Key::LibraryNotConvertedBody, language))
                .with_details(failure.to_string());
            (outcome, Some(notification))
        }
    }
}

/// What the library and the notification centre say of a stem export of
/// `path`, as [`conversion_said`] says it of a conversion: tracks left out
/// are said in the notification too.
fn stems_said(
    path: &Path,
    result: &Result<StemsExported, StemFailure>,
    language: Language,
) -> (Outcome, Option<Notification>) {
    let outcome = stems_message(path, result);
    let notification = match (&outcome, result) {
        (Outcome::StemsExported { skipped, .. }, _) => {
            let tone = if skipped.is_empty() {
                NotificationTone::Done
            } else {
                NotificationTone::Warning
            };
            Some(
                Notification::new(tone, outcome.say(language))
                    .with_body(text(Key::LibraryStemsExportedBody, language)),
            )
        }
        (Outcome::StemsNotExported { .. }, Err(failure)) => Some(
            Notification::new(NotificationTone::Failure, outcome.say(language))
                .with_body(text(Key::LibraryNotConvertedBody, language))
                .with_details(failure.to_string()),
        ),
        _ => None,
    };
    (outcome, notification)
}

/// What a read of `folder`, named by `source`, says when it `failed`. The
/// default folder is made by the first recording: before it, it holds
/// nothing, which is no failure.
fn not_listed(folder: PathBuf, source: FolderSource, failed: &LibraryError) -> ReadAnswer {
    if source == FolderSource::Default && *failed == LibraryError::Missing {
        return ReadAnswer::Listed(Library {
            folder,
            ..Library::default()
        });
    }
    ReadAnswer::Problem(failed.to_string())
}

/// The Tab stops of one row.
struct RowStops {
    show: FocusHandle,
    convert: FocusHandle,
    stems: FocusHandle,
    favourite: FocusHandle,
    delete: FocusHandle,
}

impl RowStops {
    fn new(cx: &App) -> Self {
        let stop = || cx.focus_handle().tab_stop(true);
        Self {
            show: stop(),
            convert: stop(),
            stems: stop(),
            favourite: stop(),
            delete: stop(),
        }
    }
}

/// How often the progress of a stem export is read.
const PROGRESS_POLL: Duration = Duration::from_millis(100);

/// The Tab stops of the library.
struct Stops {
    refresh: FocusHandle,
    open_folder: FocusHandle,
    copy_folder: FocusHandle,
    order: FocusHandle,
    filter: FocusHandle,
    /// One set per row, by the row's place in the list.
    rows: Vec<RowStops>,
    /// The file of each set, in the same order.
    files: Vec<PathBuf>,
    /// The question's Keep, then Delete.
    keep: FocusHandle,
    confirm: FocusHandle,
}

impl Stops {
    fn new(cx: &App) -> Self {
        let stop = || cx.focus_handle().tab_stop(true);
        Self {
            refresh: stop(),
            open_folder: stop(),
            copy_folder: stop(),
            order: stop(),
            filter: stop(),
            rows: Vec::new(),
            files: Vec::new(),
            keep: stop(),
            confirm: stop(),
        }
    }
}

/// The recordings library in the right rail's dock.
pub struct LibraryView {
    model: LibraryModel,
    stops: Stops,
    /// Stops the conversion or stem export that runs.
    canceller: Option<Canceller>,
    /// The part to save from a keyframe, when it could not be exact.
    offer: Option<cut::Offer>,
    /// Where the stem export that runs puts its percent, read every
    /// [`PROGRESS_POLL`] while it runs.
    stem_percent: Option<Arc<AtomicU8>>,
    /// Where the focus goes once the next frame has drawn it: the
    /// question's Keep is not drawn before it is asked.
    focus_next: Option<FocusHandle>,
    /// Whether a read of the folder runs, and whether another was asked
    /// for since it started.
    reading: bool,
    read_again: bool,
    /// What the list adds in the Library tab; none in the dock.
    tab: Option<TabList>,
    /// How often it was drawn.
    #[cfg(test)]
    draws: usize,
}

impl std::fmt::Debug for LibraryView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LibraryView")
            .field("rows", &self.model.rows.len())
            .field("listing", &self.model.listing)
            .finish_non_exhaustive()
    }
}

impl LibraryView {
    /// An empty library: [`LibraryView::reload`] reads the folder.
    pub fn new(cx: &mut Context<'_, Self>) -> Self {
        Self {
            model: LibraryModel::default(),
            stops: Stops::new(cx),
            canceller: None,
            offer: None,
            stem_percent: None,
            focus_next: None,
            reading: false,
            read_again: false,
            tab: None,
            #[cfg(test)]
            draws: 0,
        }
    }

    /// Read the recordings folder again on the background executor: now,
    /// or once the read that runs has answered. A large folder on a slow
    /// disk takes a while, and a read cannot be stopped.
    pub fn reload(&mut self, cx: &mut Context<'_, Self>) {
        let Some(services) = cx.try_global::<UiServices>() else {
            self.model.unavailable();
            cx.notify();
            return;
        };
        let lister = match self.model.kind {
            Some(LibraryKind::Screenshot) => services.media.screenshots.clone(),
            _ => services.media.library.clone(),
        };
        let Some(lister) = lister else {
            self.model.unavailable();
            cx.notify();
            return;
        };
        let folders = Arc::clone(&services.recordings_folder);
        let recorder = Arc::clone(&services.recorder);
        let outputs = services.media.in_progress.clone();
        let remux = services.media.remux.clone();
        let delete = match &services.media.files {
            None => Deletion::Unavailable,
            Some(files) if files.trash_unsupported() => Deletion::NoTrash,
            Some(_) => Deletion::ToTrash,
        };
        let stems = services.media.stems.is_some();
        let book = services.media.book.clone();
        let read = self.model.begin_read();
        cx.notify();
        if std::mem::replace(&mut self.reading, true) {
            self.read_again = true;
            return;
        }
        cx.spawn(async move |this, cx| {
            let (answer, convert, favourites) = cx
                .background_executor()
                .spawn(async move {
                    let convert =
                        remux.is_some_and(|remux| remux.targets().contains(&Container::Mp4));
                    let answer = match folders.state() {
                        Err(error) => ReadAnswer::Problem(error.to_string()),
                        Ok(state) => match state.folder {
                            None => ReadAnswer::NoFolder,
                            Some(folder) => {
                                let mut writing =
                                    outputs.map_or_else(Vec::new, |o| o.in_progress().files);
                                if let RecorderStatus::Recording { path, .. }
                                | RecorderStatus::Stopping { path } = recorder.status()
                                {
                                    if !writing.contains(&path) {
                                        writing.push(path);
                                    }
                                }
                                match lister.list(&folder, &writing) {
                                    Ok(library) => ReadAnswer::Listed(library),
                                    Err(error) => not_listed(folder, state.source, &error),
                                }
                            }
                        },
                    };
                    let favourites = book.map(|book| clips::favourites_of(&*book));
                    (answer, convert, favourites)
                })
                .await;
            this.update(cx, |view, cx| {
                view.reading = false;
                if std::mem::take(&mut view.read_again) {
                    // This answer is older than what was asked for since.
                    view.reload(cx);
                    return;
                }
                let abilities = Abilities {
                    convert,
                    delete,
                    stems,
                    favourites: favourites.is_some(),
                };
                view.model.favourites = favourites.unwrap_or_default();
                if view
                    .model
                    .apply_read(read, answer, abilities, SystemTime::now())
                {
                    view.sync_stops(cx);
                    view.keep_selection(cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// One set of Tab stops per row. A file keeps its set as the list
    /// changes, so that the focus stays on it and Enter never acts on the
    /// file that took its place.
    fn sync_stops(&mut self, cx: &App) {
        let files = std::mem::take(&mut self.stops.files).into_iter();
        let mut kept: HashMap<PathBuf, RowStops> = files.zip(self.stops.rows.drain(..)).collect();
        for row in &self.model.rows {
            let stops = kept.remove(&row.path);
            let stops = stops.unwrap_or_else(|| RowStops::new(cx));
            self.stops.rows.push(stops);
            self.stops.files.push(row.path.clone());
        }
    }

    /// Open the folder listed, once a look on the background executor found
    /// it there; one that is gone, or that nothing made yet, is said.
    fn open_folder(&self, cx: &mut Context<'_, Self>) {
        let Some(folder) = self.model.folder.clone() else {
            return;
        };
        let opener = Arc::clone(&cx.global::<UiServices>().media.opener);
        cx.spawn(async move |this, cx| {
            let (folder, there, opener) = cx
                .background_executor()
                .spawn(async move {
                    let there = opener.is_there(&folder);
                    (folder, there, opener)
                })
                .await;
            this.update(cx, |view, cx| {
                if there {
                    opener.open_folder(&folder, cx);
                } else {
                    view.model.message = Some(Outcome::FolderMissing);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Put the name of the folder listed on the clipboard (ADR-0206).
    fn copy_folder_name(&self, cx: &mut App) {
        if let Some(name) = self.model.folder.as_deref().and_then(folder_name) {
            copy_text(name, cx);
        }
    }

    /// Show `path` in its folder, once a look on the background executor
    /// found it there; a file gone is said, and the folder read again.
    fn show(path: PathBuf, cx: &mut Context<'_, Self>) {
        let opener = Arc::clone(&cx.global::<UiServices>().media.opener);
        cx.spawn(async move |this, cx| {
            let (path, there, opener) = cx
                .background_executor()
                .spawn(async move {
                    let there = opener.is_there(&path);
                    (path, there, opener)
                })
                .await;
            this.update(cx, |view, cx| {
                if there {
                    opener.show_file(&path, cx);
                } else {
                    view.model.message = Some(Outcome::Missing {
                        name: name_of(&path),
                    });
                    view.reload(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Show the rows in the next order.
    fn next_order(&mut self, cx: &mut Context<'_, Self>) {
        self.model.next_order();
        self.sync_stops(cx);
        cx.notify();
    }

    /// Show the rows of the next filter.
    fn next_filter(&mut self, cx: &mut Context<'_, Self>) {
        self.model.next_filter();
        self.sync_stops(cx);
        self.keep_selection(cx);
        cx.notify();
    }

    /// Convert `path` to a classic MP4 next to it.
    fn convert(&mut self, path: PathBuf, cx: &mut Context<'_, Self>) {
        let Some(remux) = cx.global::<UiServices>().media.remux.clone() else {
            return;
        };
        if !self.model.begin_convert(&path) {
            return;
        }
        let (canceller, token) = cancellation_pair();
        self.canceller = Some(canceller);
        cx.notify();
        let language = crate::locale::language(cx);
        cx.spawn(async move |this, cx| {
            let message = cx
                .background_executor()
                .spawn(async move {
                    let result = remux.remux(&path, Container::Mp4, &token);
                    conversion_said(&path, &result, language)
                })
                .await;
            let (message, notification) = message;
            this.update(cx, |view, cx| {
                if let Some(notification) = notification {
                    notifications::post(notification, cx);
                }
                view.canceller = None;
                view.model.finish(message);
                view.reload(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Export each audio track of `path` to a WAV file, in a new folder
    /// next to it. The export puts its progress in an atomic; a task of
    /// the view reads it every [`PROGRESS_POLL`] and redraws when the
    /// percent changed, until the export ends.
    fn export_stems(&mut self, path: PathBuf, cx: &mut Context<'_, Self>) {
        let Some(stems) = cx.global::<UiServices>().media.stems.clone() else {
            return;
        };
        if !self.model.begin_stems(&path) {
            return;
        }
        let (canceller, token) = cancellation_pair();
        self.canceller = Some(canceller);
        let percent = Arc::new(AtomicU8::new(0));
        self.watch_stems(Arc::clone(&percent), cx);
        cx.notify();
        let language = crate::locale::language(cx);
        cx.spawn(async move |this, cx| {
            let (message, notification) = cx
                .background_executor()
                .spawn(async move {
                    let result = stems.export(
                        &path,
                        &mut |step| percent.store(step.percent(), Ordering::Relaxed),
                        &token,
                    );
                    stems_said(&path, &result, language)
                })
                .await;
            this.update(cx, |view, cx| {
                if let Some(notification) = notification {
                    notifications::post(notification, cx);
                }
                view.canceller = None;
                view.stem_percent = None;
                view.model.finish(message);
                view.reload(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Read `percent` every [`PROGRESS_POLL`] into the model, redrawing
    /// when it changed, for as long as it is the export that runs.
    fn watch_stems(&mut self, percent: Arc<AtomicU8>, cx: &mut Context<'_, Self>) {
        self.stem_percent = Some(Arc::clone(&percent));
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(PROGRESS_POLL).await;
            let running = this
                .update(cx, |view, cx| {
                    let ours = view
                        .stem_percent
                        .as_ref()
                        .is_some_and(|shared| Arc::ptr_eq(shared, &percent));
                    if ours && view.model.stem_progress(percent.load(Ordering::Relaxed)) {
                        cx.notify();
                    }
                    ours
                })
                .unwrap_or(false);
            if !running {
                break;
            }
        })
        .detach();
    }

    /// Stop the conversion or stem export that runs.
    pub(in crate::views) fn cancel_step(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(canceller) = self.canceller.take() {
            canceller.cancel();
            cx.notify();
        }
    }

    /// Ask whether to delete `path`; the question takes the focus to Keep.
    fn ask_delete(&mut self, path: &Path, cx: &mut Context<'_, Self>) {
        if self.model.ask_delete(path) {
            self.focus_next = Some(self.stops.keep.clone());
            cx.notify();
        }
    }

    /// Drop the question and give the focus back to its row's Delete.
    fn keep(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(path) = self.model.keep() else {
            return;
        };
        if let Some(index) = self.model.rows.iter().position(|row| row.path == path) {
            if let Some(stops) = self.stops.rows.get(index) {
                stops.delete.focus(window, cx);
            }
        }
        cx.notify();
    }

    /// The question was answered Delete: remove the file.
    pub(in crate::views) fn confirm_delete(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(files) = cx.global::<UiServices>().media.files.clone() else {
            return;
        };
        let Some(path) = self.model.confirm_delete() else {
            return;
        };
        // The row goes: the focus waits on Refresh.
        self.stops.refresh.focus(window, cx);
        let release = self.release_for_deletion(&path, cx);
        let book = cx.global::<UiServices>().media.book.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let message = cx
                .background_executor()
                .spawn(async move {
                    let name = name_of(&path);
                    if let Some(release) = release {
                        release();
                    }
                    match files.delete(&path) {
                        Ok(()) => {
                            clips::forget(book, &path);
                            Outcome::Deleted { name }
                        }
                        Err(reason) => Outcome::NotDeleted { name, reason },
                    }
                })
                .await;
            this.update(cx, |view, cx| {
                view.model.finish(message);
                view.reload(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Escape drops the question; else the dock closes.
    fn on_close(&mut self, _: &CloseDrawer, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.model.question.is_some() {
            self.keep(window, cx);
        } else {
            cx.propagate();
        }
    }
}

/// `element` as a Tab stop tracking `focus`, with the focus ring while
/// the keyboard moved the focus to it; a press keeps the focus where it
/// is.
fn reachable(
    element: Stateful<Div>,
    focus: &FocusHandle,
    palette: &Palette,
    window: &Window,
) -> Stateful<Div> {
    let element = element.relative().track_focus(focus);
    if focus.is_focused(window) && window.last_input_was_keyboard() {
        element.child(focus_ring(radius::SM, 1.0, palette))
    } else {
        element
    }
}

/// A quiet button of the library: `label`, with `allowed` saying whether
/// it can be pressed. A disabled one says why in its tooltip and its
/// accessible description.
struct Action<'a> {
    id: ElementId,
    label: Key,
    /// Its accessible name, when the label alone does not say which file.
    name: Option<SharedString>,
    allowed: Allowed,
    focus: &'a FocusHandle,
    /// Its tooltip key, once per row.
    tip: ElementId,
    /// What it does, for assistive technologies, while it can be used.
    description: Option<Key>,
    /// The language it speaks.
    language: Language,
}

impl LibraryView {
    /// Draw `action`, with `press` on a click while it can be used.
    fn action(
        action: Action<'_>,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        press: impl Fn(&mut Self, &mut Window, &mut Context<'_, Self>) + 'static,
    ) -> Stateful<Div> {
        let language = action.language;
        let disabled = action.allowed != Allowed::Yes;
        let label = text(action.label, language);
        let element = ghost_button(action.id, false, disabled, palette)
            .role(Role::Button)
            .aria_label(action.name.unwrap_or_else(|| label.into()))
            .child(label);
        let element = reachable(element, action.focus, palette, window);
        if let Some(reason) = action.allowed.reason() {
            let reason = text(reason, language);
            return tooltip(
                element.aria_description(reason),
                action.tip,
                reason,
                action.focus,
                palette,
                window,
                cx,
            );
        }
        let element = match action.description {
            Some(description) => element.aria_description(text(description, language)),
            None => element,
        };
        element.on_click(cx.listener(move |view, _, window, cx| press(view, window, cx)))
    }

    /// Refresh and Open folder.
    pub(in crate::views) fn toolbar(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let refresh = Self::action(
            Action {
                id: "library-refresh".into(),
                label: Key::LibraryRefresh,
                name: Some(text(Key::LibraryRefreshName, language).into()),
                allowed: if self.model.can_refresh() {
                    Allowed::Yes
                } else {
                    Allowed::No(model::READING)
                },
                focus: &self.stops.refresh,
                tip: "library-refresh-tip".into(),
                description: Some(Key::LibraryRefreshHint),
                language,
            },
            palette,
            window,
            cx,
            |view, _, cx| view.reload(cx),
        )
        .debug_selector(|| "library-refresh".to_owned());
        let open = Self::action(
            Action {
                id: "library-open-folder".into(),
                label: Key::LibraryOpenFolder,
                name: Some(text(Key::LibraryOpenFolderName, language).into()),
                allowed: if self.model.folder.is_some() {
                    Allowed::Yes
                } else {
                    Allowed::No(model::NO_FOLDER_YET)
                },
                focus: &self.stops.open_folder,
                tip: "library-open-folder-tip".into(),
                description: Some(Key::LibraryOpenFolderHint),
                language,
            },
            palette,
            window,
            cx,
            |view, _, cx| view.open_folder(cx),
        )
        .debug_selector(|| "library-open-folder".to_owned());
        let named = self.model.folder.as_deref().and_then(folder_name).is_some();
        let copy = Self::action(
            Action {
                id: "library-copy-folder".into(),
                label: Key::LibraryCopyName,
                name: Some(text(Key::LibraryCopyNameName, language).into()),
                allowed: if named {
                    Allowed::Yes
                } else {
                    Allowed::No(model::NO_FOLDER_YET)
                },
                focus: &self.stops.copy_folder,
                tip: "library-copy-folder-tip".into(),
                description: Some(Key::LibraryCopyNameHint),
                language,
            },
            palette,
            window,
            cx,
            |view, _, cx| view.copy_folder_name(cx),
        )
        .debug_selector(|| "library-copy-folder".to_owned());
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing::XS))
            .child(refresh)
            .child(open)
            .child(copy)
    }

    /// Sort and Show: the order of the list and which files it shows.
    fn arrangement(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let order_label = order_key(self.model.order);
        let order = Self::action(
            Action {
                id: "library-order".into(),
                label: order_label,
                name: Some(
                    fill(
                        Key::LibraryOrderName,
                        language,
                        &[("order", text(order_label, language))],
                    )
                    .into(),
                ),
                allowed: Allowed::Yes,
                focus: &self.stops.order,
                tip: "library-order-tip".into(),
                description: Some(Key::LibraryOrderHint),
                language,
            },
            palette,
            window,
            cx,
            |view, _, cx| view.next_order(cx),
        )
        .debug_selector(|| "library-order".to_owned());
        let filter_label = filter_key(self.model.filter);
        let filter = Self::action(
            Action {
                id: "library-filter".into(),
                label: filter_label,
                name: Some(
                    fill(
                        Key::LibraryFilterName,
                        language,
                        &[("filter", text(filter_label, language))],
                    )
                    .into(),
                ),
                allowed: Allowed::Yes,
                focus: &self.stops.filter,
                tip: "library-filter-tip".into(),
                description: Some(Key::LibraryFilterHint),
                language,
            },
            palette,
            window,
            cx,
            |view, _, cx| view.next_filter(cx),
        )
        .debug_selector(|| "library-filter".to_owned());
        // Every screenshot is finished: there is nothing to choose from.
        let filtered = self.model.kind != Some(LibraryKind::Screenshot);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing::XS))
            .child(order)
            .children(filtered.then_some(filter))
    }

    /// What can be done with `row`'s file: the buttons, the progress of a
    /// stem export, and the question when it is asked about it.
    fn file_actions(
        &self,
        index: usize,
        row: &Row,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let stops = &self.stops.rows[index];
        let path = row.path.clone();
        let show = Self::action(
            Action {
                id: ElementId::NamedInteger("library-show".into(), index as u64),
                label: Key::LibraryShowInFolder,
                name: None,
                allowed: Allowed::Yes,
                focus: &stops.show,
                tip: ElementId::NamedInteger("library-show-tip".into(), index as u64),
                description: Some(Key::LibraryShowInFolderHint),
                language,
            },
            palette,
            window,
            cx,
            move |_, _, cx| Self::show(path.clone(), cx),
        )
        .debug_selector(|| format!("library-show-{index}"));
        let convert = row
            .convertible
            .then(|| self.convert_button(index, row, language, palette, window, cx));
        let stems = row
            .exportable
            .then(|| self.stems_button(index, row, language, palette, window, cx));
        let favourite = self.model.can_be_favourite(row.recording).then(|| {
            let (path, marked) = (row.path.clone(), row.favourite);
            Self::action(
                Action {
                    id: ElementId::NamedInteger("library-favourite".into(), index as u64),
                    label: if marked {
                        Key::LibraryUnmark
                    } else {
                        Key::LibraryMark
                    },
                    name: None,
                    allowed: Allowed::Yes,
                    focus: &stops.favourite,
                    tip: ElementId::NamedInteger("library-favourite-tip".into(), index as u64),
                    description: Some(Key::LibraryMarkHint),
                    language,
                },
                palette,
                window,
                cx,
                move |_, _, cx| Self::set_favourite(path.clone(), !marked, cx),
            )
            .debug_selector(|| format!("library-favourite-{index}"))
        });
        let progress = self
            .progress_of(row, language)
            .map(|text| Self::progress_line(index, text, palette));
        let path = row.path.clone();
        let delete = Self::action(
            Action {
                id: ElementId::NamedInteger("library-delete".into(), index as u64),
                label: DELETE_LABEL,
                name: None,
                allowed: self.model.delete(row),
                focus: &stops.delete,
                tip: ElementId::NamedInteger("library-delete-tip".into(), index as u64),
                description: Some(Key::LibraryDeleteHint),
                language,
            },
            palette,
            window,
            cx,
            move |view, _, cx| view.ask_delete(&path, cx),
        )
        .debug_selector(|| format!("library-delete-{index}"));
        let asked = self.model.question.as_deref() == Some(row.path.as_path());
        let question = asked.then(|| self.question(row, language, palette, window, cx));
        let buttons = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(spacing::XS))
            .children(favourite)
            .child(show)
            .children(convert)
            .children(stems)
            .child(delete);
        let mut drawn = vec![buttons.into_any_element()];
        drawn.extend(progress.map(IntoElement::into_any_element));
        drawn.extend(question.map(IntoElement::into_any_element));
        drawn
    }

    /// One recording: its name, its details, where it stands, its
    /// actions, and the question when it is asked about it.
    fn row(
        &self,
        index: usize,
        row: &Row,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let actions = self.file_actions(index, row, language, palette, window, cx);
        div()
            .id(ElementId::NamedInteger("library-row".into(), index as u64))
            .role(Role::Group)
            .aria_label(row.name.clone())
            .flex()
            .flex_col()
            .gap(px(2.0))
            .p(px(spacing::S))
            .rounded(px(radius::SM))
            .bg(palette.well)
            .debug_selector(|| format!("library-row-{index}"))
            .child(
                div()
                    .min_w(px(0.0))
                    .truncate()
                    .text_size(px(font_size::LABEL))
                    .line_height(px(line_height::LABEL))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.text)
                    .child(row.name.clone()),
            )
            .child(
                div()
                    .text_size(px(font_size::CAPTION))
                    .text_color(palette.text_muted)
                    .child(row.details.clone()),
            )
            .children(row.state.map(|state| {
                div()
                    .text_size(px(font_size::CAPTION))
                    .text_color(palette.text_muted)
                    .child(text(state, language))
            }))
            .children(actions)
    }

    /// Convert to MP4, or Cancel while `row` is being converted.
    fn convert_button(
        &self,
        index: usize,
        row: &Row,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let stops = &self.stops.rows[index];
        if self.model.is_converting(&row.path) {
            let element = ghost_button(
                ElementId::NamedInteger("library-cancel".into(), index as u64),
                false,
                false,
                palette,
            )
            .role(Role::Button)
            .aria_label(text(Key::LibraryCancelName, language))
            .child(text(Key::LibraryCancel, language))
            .on_click(cx.listener(|view, _, _, cx| view.cancel_step(cx)))
            .debug_selector(|| format!("library-cancel-{index}"));
            return reachable(element, &stops.convert, palette, window);
        }
        let path = row.path.clone();
        Self::action(
            Action {
                id: ElementId::NamedInteger("library-convert".into(), index as u64),
                label: Key::LibraryConvert,
                name: None,
                allowed: self.model.convert(),
                focus: &stops.convert,
                tip: ElementId::NamedInteger("library-convert-tip".into(), index as u64),
                description: Some(CONVERT_HINT),
                language,
            },
            palette,
            window,
            cx,
            move |view, _, cx| view.convert(path.clone(), cx),
        )
        .debug_selector(|| format!("library-convert-{index}"))
    }

    /// What runs on `row`: how far its stem export is, or that it is being
    /// converted.
    fn progress_of(&self, row: &Row, language: Language) -> Option<SharedString> {
        if self.model.is_exporting_stems(&row.path) {
            let percent = self.model.progress.unwrap_or(0).to_string();
            let said = fill(
                Key::LibraryStemsProgress,
                language,
                &[("percent", &percent)],
            );
            return Some(said.into());
        }
        self.model
            .is_converting(&row.path)
            .then(|| text(Key::LibraryConverting, language).into())
    }

    /// The line of row `index` that says `text` while a step runs on it.
    fn progress_line(index: usize, text: SharedString, palette: &Palette) -> Stateful<Div> {
        div()
            .id(ElementId::NamedInteger(
                "library-progress".into(),
                index as u64,
            ))
            .role(Role::Status)
            .aria_label(text.clone())
            .text_size(px(font_size::CAPTION))
            .text_color(palette.text_muted)
            .child(text)
            .debug_selector(move || format!("library-progress-{index}"))
    }

    /// Export stems, or Cancel while `row`'s stems are being exported.
    fn stems_button(
        &self,
        index: usize,
        row: &Row,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let stops = &self.stops.rows[index];
        if self.model.is_exporting_stems(&row.path) {
            let element = ghost_button(
                ElementId::NamedInteger("library-stems-cancel".into(), index as u64),
                false,
                false,
                palette,
            )
            .role(Role::Button)
            .aria_label(text(Key::LibraryStemsCancelName, language))
            .child(text(Key::LibraryCancel, language))
            .on_click(cx.listener(|view, _, _, cx| view.cancel_step(cx)))
            .debug_selector(|| format!("library-stems-cancel-{index}"));
            return reachable(element, &stops.stems, palette, window);
        }
        let path = row.path.clone();
        Self::action(
            Action {
                id: ElementId::NamedInteger("library-stems".into(), index as u64),
                label: Key::LibraryStems,
                name: None,
                allowed: self.model.stems(),
                focus: &stops.stems,
                tip: ElementId::NamedInteger("library-stems-tip".into(), index as u64),
                description: Some(STEMS_HINT),
                language,
            },
            palette,
            window,
            cx,
            move |view, _, cx| view.export_stems(path.clone(), cx),
        )
        .debug_selector(|| format!("library-stems-{index}"))
    }

    /// The question about deleting `row`'s file: it names the file and
    /// says it goes to the recycle bin, where it can be restored. Keep comes first and takes the focus.
    fn question(
        &self,
        row: &Row,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let question: SharedString =
            fill(Key::LibraryDeleteQuestion, language, &[("name", &row.name)]).into();
        let keep = text(KEEP_LABEL, language);
        let keep = reachable(
            ghost_button("library-keep", false, false, palette)
                .role(Role::Button)
                .aria_label(keep)
                .child(keep)
                .on_click(cx.listener(|view, _, window, cx| view.keep(window, cx))),
            &self.stops.keep,
            palette,
            window,
        )
        .debug_selector(|| "library-keep".to_owned());
        let confirm = reachable(
            ghost_button("library-confirm-delete", false, false, palette)
                .role(Role::Button)
                .aria_label(fill(
                    Key::LibraryDeleteName,
                    language,
                    &[("name", &row.name)],
                ))
                .text_color(palette.error_text)
                .child(text(DELETE_LABEL, language))
                .on_click(cx.listener(|view, _, window, cx| view.confirm_delete(window, cx))),
            &self.stops.confirm,
            palette,
            window,
        )
        .debug_selector(|| "library-confirm-delete".to_owned());
        div()
            .flex()
            .flex_col()
            .gap(px(spacing::XS))
            .pt(px(spacing::XS))
            .child(
                div()
                    .id("library-question")
                    .role(Role::Alert)
                    .aria_label(question.clone())
                    .text_size(px(font_size::CAPTION))
                    .text_color(palette.text)
                    .child(question),
            )
            .child(div().flex().gap(px(spacing::XS)).child(keep).child(confirm))
    }
}

impl LibraryView {
    /// What the list says in place of files, if anything.
    fn placeholder(&self, language: Language, palette: &Palette) -> Option<Stateful<Div>> {
        self.model.placeholder(language).map(|text| {
            div()
                .id("library-placeholder")
                .role(Role::Status)
                .aria_label(text.clone())
                .text_size(px(font_size::CAPTION))
                .text_color(palette.text_muted)
                .child(text)
                .debug_selector(|| "library-placeholder".to_owned())
        })
    }

    /// The dock's list: every file with its actions.
    fn dock_rows(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let rows: Vec<Stateful<Div>> = self
            .model
            .rows
            .iter()
            .enumerate()
            .map(|(index, row)| self.row(index, row, language, palette, window, cx))
            .collect();
        div()
            .id("library-list")
            .role(Role::List)
            .aria_label(text(Key::LibraryRecordings, language))
            .flex_1()
            .min_h(px(0.0))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(spacing::XS))
            .children(self.placeholder(language, palette))
            .children(rows)
            .into_any_element()
    }
}

impl Render for LibraryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.draws += 1;
        }
        if let Some(focus) = self.focus_next.take() {
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
        let language = crate::locale::language(cx);
        self.model.speak(language);
        let palette = cx.global::<Appearance>().settings.palette();
        // The tab draws them above the grid and the file chosen.
        let controls = self.tab.is_none().then(|| {
            [
                self.toolbar(language, &palette, window, cx),
                self.arrangement(language, &palette, window, cx),
            ]
        });
        let list = if self.tab.is_some() {
            self.tab_rows(language, &palette, window, cx)
        } else {
            self.dock_rows(language, &palette, window, cx)
        };
        let message = self.model.message(language).map(|message| {
            div()
                .id("library-message")
                .role(Role::Status)
                .aria_label(message.clone())
                .text_size(px(font_size::CAPTION))
                .text_color(palette.text_muted)
                .child(message)
                .debug_selector(|| "library-message".to_owned())
        });
        let unread = self.model.unread(language).map(|unread| {
            div()
                .id("library-unread")
                .role(Role::Status)
                .aria_label(unread.clone())
                .text_size(px(font_size::CAPTION))
                .text_color(palette.text_muted)
                .child(unread)
                .debug_selector(|| "library-unread".to_owned())
        });
        div()
            .id("library")
            .size_full()
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .on_action(cx.listener(Self::on_close))
            .children(controls.into_iter().flatten())
            .children(message)
            .children(unread)
            .child(list)
    }
}

/// The label of the Sort control showing `order`.
fn order_key(order: LibraryOrder) -> Key {
    match order {
        LibraryOrder::Newest => Key::LibraryOrderNewest,
        LibraryOrder::Oldest => Key::LibraryOrderOldest,
        LibraryOrder::Name => Key::LibraryOrderByName,
        LibraryOrder::Largest => Key::LibraryOrderLargest,
        LibraryOrder::Longest => Key::LibraryOrderLongest,
    }
}

/// The label of the Show control showing `filter`.
fn filter_key(filter: LibraryFilter) -> Key {
    match filter {
        LibraryFilter::All => Key::LibraryFilterAll,
        LibraryFilter::Finished => Key::LibraryFilterFinished,
        LibraryFilter::RepairedCopies => Key::LibraryFilterRepaired,
        LibraryFilter::NeedsAttention => Key::LibraryFilterAttention,
        LibraryFilter::InProgress => Key::LibraryFilterInProgress,
    }
}
