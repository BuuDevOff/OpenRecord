//! The collection menu of the scenes rail (ADR-0129): a button under the
//! Scenes header names the open scene collection and opens a menu that
//! lists the user's collections, switches to another one, makes a new
//! one, duplicates, renames and removes (after a question) the open one,
//! removes one that cannot be read, and imports and exports a collection
//! file through the system file dialog.
//!
//! Every call to [`SceneCollections`] but `service` and `open_key` may
//! block on the disk, so the rail makes them on the background executor,
//! one at a time, and lists the collections again after each. The menu
//! addresses collections by their place in the last listing.
//!
//! A switch keeps the same [`SceneService`] but swaps what it holds, and
//! identifiers are per collection: the rail closes its menu, rename field
//! and removal question, forgets its selection and folded groups, and
//! drops drags that started before the switch, so that nothing aimed at
//! the old collection reaches the new one.
//!
//! [`SceneService`]: openrecord_application::services::scene::SceneService

use std::path::Path;
use std::sync::Arc;

use gpui::{
    div, prelude::*, Anchor, AnyElement, ClickEvent, Context, Div, FocusHandle, Role, SharedString,
    Task,
};
use openrecord_application::ports::scene_report::ImportLine;
use openrecord_application::ports::scenes::{
    CollectionKey, CollectionSummary, SceneCollectionFiles,
};
use openrecord_application::services::scene::{
    sources_missing_files, CollectionError, SceneCollections,
};

use super::files::left_to_do;
use super::menus::{entry_unless, hinted, Command, MenuKind, MenuLine};
use super::model::describe_in;
use super::scene_list::plain_error;
use super::{Pane, Removal, RenameTarget, ScenesRail};
use crate::components::{chevron, focus_ring, ghost_button, FieldState};
use crate::locale::{current, fill, text, Key, Language};
use crate::native::file_dialog::{pick_path, OpenRequest, Picked};
use crate::theme::Palette;
use crate::tokens::{px, radius, spacing};
use crate::views::import_report;

/// Side of the chevron on the collection button.
const CHEVRON: f32 = 12.0;
/// Border of the collection button, for its focus ring.
const BUTTON_BORDER: f32 = 1.0;
/// Why every entry waits while a collection intent runs.
const BUSY: Key = Key::CollectionBusy;

/// What the rail knows of the user's collections.
pub(super) struct CollectionMenu {
    /// The collections as last listed; empty before the first listing.
    pub(super) listed: Vec<CollectionSummary>,
    /// The open collection's key as the rail last saw it.
    pub(super) open: Option<CollectionKey>,
    /// Grows each time another collection opens. Drags carry it, so one
    /// that started before a switch is dropped.
    pub(super) epoch: u64,
    /// The scene service's `opened()` of the collection shown: the sources
    /// of the rail are of that one.
    pub(super) opened: u64,
    /// A collection intent runs on the background executor.
    pub(super) busy: bool,
    /// The collection button.
    pub(super) focus: FocusHandle,
    /// Open the rename field on the collection once it is drawn: a new
    /// collection asks for its name.
    pub(super) rename_next: bool,
    /// A rename typed with Enter waits for the library's answer.
    renaming: bool,
    listing: Option<Task<()>>,
    action: Option<Task<()>>,
    /// The rename running, apart from `action`: neither ends the other
    /// before it says it is done.
    rename: Option<Task<()>>,
}

impl CollectionMenu {
    pub(super) fn new(cx: &mut Context<'_, ScenesRail>) -> Self {
        Self {
            listed: Vec::new(),
            open: None,
            epoch: 0,
            opened: 0,
            busy: false,
            focus: cx.focus_handle().tab_stop(true),
            rename_next: false,
            renaming: false,
            listing: None,
            action: None,
            rename: None,
        }
    }
}

/// A refused collection intent, as the rail says it in `language`.
/// Library errors never carry a path or a name (ADR-0129).
pub(super) fn describe_collection(error: &CollectionError, language: Language) -> String {
    match error {
        CollectionError::Scene(error) => describe_in(error, language),
        CollectionError::NameTaken => text(Key::CollectionNameTaken, language).to_owned(),
        CollectionError::DeleteOpen => text(Key::CollectionDeleteOpen, language).to_owned(),
        CollectionError::Unknown => text(Key::CollectionUnknown, language).to_owned(),
        CollectionError::Library(error) => fill(
            Key::CollectionNotChanged,
            language,
            &[("reason", plain_error(&error.to_string(), language))],
        ),
    }
}

/// `key`'s sentence in `language` followed by why: "Collection not
/// opened. Another collection has this name."
fn failed(key: Key, error: &CollectionError, language: Language) -> String {
    fill(
        key,
        language,
        &[("reason", &describe_collection(error, language))],
    )
}

/// A file that was added.
pub(in crate::views) struct Added {
    /// What it leaves the user to do, if anything, in a sentence.
    pub(in crate::views) left: Option<String>,
    /// What became of each thing of another program's file.
    pub(in crate::views) lines: Vec<ImportLine>,
}

/// Add the collection file at `path`, ours or another program's, to
/// `library` as a new collection and open it. A refusal is a sentence.
/// Blocks on the disk.
pub(in crate::views) fn add_from_file(
    library: &SceneCollections,
    files: &dyn SceneCollectionFiles,
    path: &Path,
    language: Language,
) -> Result<Added, String> {
    let read = files.read_import(path).map_err(|error| {
        fill(
            Key::CollectionImportFailed,
            language,
            &[("reason", plain_error(&error.to_string(), language))],
        )
    })?;
    let missing = sources_missing_files(&read.document.collection, |file| files.is_there(file));
    let key = library
        .add(read.document)
        .map_err(|error| failed(Key::CollectionNotImported, &error, language))?;
    library
        .switch(&key)
        .map_err(|error| failed(Key::CollectionImportedNotOpened, &error, language))?;
    Ok(Added {
        left: left_to_do(&read.notes, &missing, language),
        lines: read.lines,
    })
}

/// The collection menu's lines.
///
/// - `listed`: the collections as last listed, `open` the open one's key
///   and `open_name` its live name;
/// - `files`: why import and export are unavailable, if they are;
/// - `export`: why export is, if it is;
/// - `busy`: a collection intent runs, so every entry waits.
pub(super) fn collection_menu(
    listed: &[CollectionSummary],
    open: Option<&CollectionKey>,
    open_name: &str,
    files: Option<String>,
    export: Option<String>,
    busy: bool,
) -> Vec<MenuLine> {
    let language = current();
    let say = |key| text(key, language);
    let wait = || busy.then(|| say(BUSY).to_owned());
    let mut lines = vec![MenuLine::Section(say(Key::CollectionSection))];
    if listed.is_empty() {
        lines.push(MenuLine::Caption(fill(
            Key::CollectionListingOthers,
            language,
            &[("name", open_name)],
        )));
    }
    for (index, summary) in listed.iter().enumerate() {
        let Some(name) = summary.name.as_deref() else {
            continue;
        };
        let is_open = open == Some(&summary.key);
        // The open collection shows its name as it is now, saved or not.
        let label = if is_open { open_name } else { name };
        let line = entry_unless(label, &[], Command::SwitchCollection(index), wait());
        lines.push(hinted(
            line,
            is_open.then_some(say(Key::CollectionOpenHint)),
        ));
    }
    let open_index = listed.iter().position(|summary| Some(&summary.key) == open);
    let others = listed
        .iter()
        .filter(|summary| summary.name.is_some() && Some(&summary.key) != open)
        .count();
    lines.push(MenuLine::Separator);
    lines.push(entry_unless(
        say(Key::CollectionNew),
        &[],
        Command::NewCollection,
        wait(),
    ));
    lines.push(entry_unless(
        say(Key::CollectionDuplicate),
        &[],
        Command::DuplicateCollection,
        wait(),
    ));
    lines.push(entry_unless(
        say(Key::CollectionRename),
        &[],
        Command::RenameCollection,
        wait(),
    ));
    let remove_blocked = wait().or_else(|| match open_index {
        None => Some(say(Key::CollectionListing).to_owned()),
        Some(_) if others == 0 => Some(say(Key::CollectionAddAnother).to_owned()),
        Some(_) => None,
    });
    lines.push(entry_unless(
        say(Key::CollectionRemove),
        &[],
        Command::RemoveCollection(open_index.unwrap_or(usize::MAX)),
        remove_blocked,
    ));
    lines.push(MenuLine::Separator);
    lines.push(entry_unless(
        say(Key::CollectionImport),
        &[],
        Command::ImportCollection,
        wait().or_else(|| files.clone()),
    ));
    lines.push(entry_unless(
        say(Key::CollectionExport),
        &[],
        Command::Export,
        files.or(export),
    ));
    let unreadable: Vec<usize> = listed
        .iter()
        .enumerate()
        .filter(|(_, summary)| summary.name.is_none())
        .map(|(index, _)| index)
        .collect();
    if !unreadable.is_empty() {
        lines.push(MenuLine::Separator);
        lines.push(MenuLine::Section(say(Key::CollectionUnreadable)));
        for (number, index) in unreadable.into_iter().enumerate() {
            lines.push(entry_unless(
                fill(
                    Key::CollectionRemoveUnreadable,
                    language,
                    &[("number", &(number + 1).to_string())],
                ),
                &[],
                Command::RemoveCollection(index),
                wait(),
            ));
        }
    }
    lines
}

/// The question before `summary` is removed. `open` says whether it is
/// the open collection, `scenes` how many scenes it holds and `next` the
/// collection opened in its place.
pub(super) fn collection_removal_question(
    summary: &CollectionSummary,
    open: bool,
    scenes: usize,
    next: Option<&str>,
) -> String {
    let language = current();
    let Some(name) = summary.name.as_deref() else {
        return text(Key::CollectionRemoveUnreadableQuestion, language).to_owned();
    };
    match (open, next) {
        (true, Some(next)) => fill(
            if scenes == 1 {
                Key::CollectionRemoveOpenQuestionOne
            } else {
                Key::CollectionRemoveOpenQuestionMany
            },
            language,
            &[
                ("name", name),
                ("count", &scenes.to_string()),
                ("next", next),
            ],
        ),
        _ => fill(Key::CollectionRemoveQuestion, language, &[("name", name)]),
    }
}

impl ScenesRail {
    /// The collections, when the composition root wired a library that
    /// edits through the rail's service.
    pub(super) fn library(&self) -> Option<Arc<SceneCollections>> {
        self.scenes.library().cloned()
    }

    /// After a change: when another collection opened, close and forget
    /// everything that named the old one, then list the collections.
    pub(super) fn follow_collection(&mut self, cx: &mut Context<'_, Self>) {
        let Some(library) = self.library() else {
            return;
        };
        let key = library.open_key();
        if self.collection.open.as_ref() == Some(&key) {
            return;
        }
        let first = self.collection.open.is_none();
        self.collection.open = Some(key);
        if !first {
            self.collection.epoch += 1;
            self.menu = None;
            self.picker = None;
            self.dismissed = None;
            self.rename = None;
            self.removal = None;
            self.selection.clear();
            self.collapsed.clear();
        }
        self.refresh_collections(cx);
    }

    /// Whether the collection opened as `opened` is still the one edited: a
    /// file chosen in a dialog goes to the source it was asked for, never
    /// to the one that has its number in another collection (ADR-0350).
    pub(super) fn still_edits(&self, opened: u64) -> bool {
        self.service().opened() == opened
    }

    /// List the collections again on the background executor.
    pub(super) fn refresh_collections(&mut self, cx: &mut Context<'_, Self>) {
        let Some(library) = self.library() else {
            return;
        };
        self.collection.listing = Some(cx.spawn(async move |this, cx| {
            let listed = cx
                .background_executor()
                .spawn(async move { library.list() })
                .await;
            this.update(cx, |rail, cx| {
                match listed {
                    Ok(listed) => rail.collection.listed = listed,
                    Err(error) => {
                        rail.notice = Some((
                            Pane::Scenes,
                            fill(
                                Key::CollectionNotListed,
                                current(),
                                &[("reason", plain_error(&error.to_string(), current()))],
                            )
                            .into(),
                        ));
                    }
                }
                rail.prune_collection_removal();
                cx.notify();
            })
            .ok();
        }));
    }

    /// Drop a removal question about a collection that left the list.
    fn prune_collection_removal(&mut self) {
        if let Some(Removal::Collection(key)) = &self.removal {
            if !self.collection.listed.iter().any(|entry| &entry.key == key) {
                self.removal = None;
                self.pending_focus = Some(self.collection.focus.clone());
            }
        }
    }

    /// The lines of the collection menu, from the current state.
    pub(super) fn collection_lines(&self) -> Vec<MenuLine> {
        let files = self.scenes.files.unavailable_reason();
        let export = self
            .snapshot
            .scenes()
            .is_empty()
            .then(|| text(Key::CollectionNoScenes, current()).to_owned());
        collection_menu(
            &self.collection.listed,
            self.collection.open.as_ref(),
            self.snapshot.name(),
            files,
            export,
            self.collection.busy,
        )
    }

    /// Run `work` on the collections on the background executor, then
    /// `done` with its result; a refusal is said in the Scenes panel.
    /// Nothing runs while another intent does.
    fn run_collection<T: Send + 'static>(
        &mut self,
        work: impl FnOnce(&SceneCollections) -> Result<T, String> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<'_, Self>) + 'static,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(library) = self.library() else {
            return;
        };
        if self.collection.busy {
            return;
        }
        self.pane = Pane::Scenes;
        self.collection.busy = true;
        self.collection.action = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { work(&library) })
                .await;
            this.update(cx, |rail, cx| {
                rail.collection.busy = false;
                // The switch, if any, is followed before `done` runs, so
                // what `done` opens is not closed by it.
                rail.sync(cx);
                match result {
                    Ok(value) => {
                        rail.notice = None;
                        done(rail, value, cx);
                    }
                    Err(message) => rail.notice = Some((Pane::Scenes, message.into())),
                }
                rail.refresh_collections(cx);
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// The listed collection at `index`.
    fn listed_key(&self, index: usize) -> Option<CollectionKey> {
        self.collection
            .listed
            .get(index)
            .map(|summary| summary.key.clone())
    }

    /// Open the collection listed at `index`.
    pub(super) fn switch_collection(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(key) = self.listed_key(index) else {
            return;
        };
        if self.collection.open.as_ref() == Some(&key) {
            return;
        }
        let language = current();
        self.run_collection(
            move |library| {
                library
                    .switch(&key)
                    .map_err(|error| failed(Key::CollectionNotOpened, &error, language))
            },
            |_, (), _| {},
            cx,
        );
    }

    /// Make an empty collection, open it and ask for its name.
    pub(super) fn new_collection(&mut self, cx: &mut Context<'_, Self>) {
        let language = current();
        self.run_collection(
            move |library| {
                let key = library
                    .create(None)
                    .map_err(|error| describe_collection(&error, language))?;
                library
                    .switch(&key)
                    .map_err(|error| failed(Key::CollectionMadeNotOpened, &error, language))
            },
            |rail, (), cx| {
                rail.collection.rename_next = true;
                cx.notify();
            },
            cx,
        );
    }

    /// Copy the open collection as it is now, and open the copy.
    pub(super) fn duplicate_collection(&mut self, cx: &mut Context<'_, Self>) {
        let language = current();
        self.run_collection(
            move |library| {
                let key = library
                    .duplicate(None)
                    .map_err(|error| describe_collection(&error, language))?;
                library
                    .switch(&key)
                    .map_err(|error| failed(Key::CollectionCopyNotOpened, &error, language))
            },
            |_, (), _| {},
            cx,
        );
    }

    /// Ask before removing the collection listed at `index`.
    pub(super) fn ask_remove_collection(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(key) = self.listed_key(index) else {
            return;
        };
        self.pane = Pane::Scenes;
        self.menu = None;
        self.rename = None;
        self.removal = Some(Removal::Collection(key));
        self.pending_focus = Some(self.focus.keep.clone());
        cx.notify();
    }

    /// The collection opened in place of the open one when it is removed:
    /// the first other one that can be read.
    fn successor(&self) -> Option<&CollectionSummary> {
        self.collection.listed.iter().find(|summary| {
            summary.name.is_some() && Some(&summary.key) != self.collection.open.as_ref()
        })
    }

    /// The question shown before the collection `key` is removed.
    pub(super) fn collection_question(&self, key: &CollectionKey) -> Option<String> {
        let summary = self
            .collection
            .listed
            .iter()
            .find(|summary| &summary.key == key)?;
        let open = self.collection.open.as_ref() == Some(key);
        Some(collection_removal_question(
            summary,
            open,
            self.snapshot.scenes().len(),
            self.successor().and_then(|next| next.name.as_deref()),
        ))
    }

    /// Remove the collection `key`, after its question. The open one is
    /// left first for another that can be read, tried in list order.
    pub(super) fn remove_collection(&mut self, key: CollectionKey, cx: &mut Context<'_, Self>) {
        let candidates: Vec<CollectionKey> = self
            .collection
            .listed
            .iter()
            .filter(|summary| summary.name.is_some() && summary.key != key)
            .map(|summary| summary.key.clone())
            .collect();
        self.pending_focus = Some(self.collection.focus.clone());
        let language = current();
        self.run_collection(
            move |library| {
                let failed =
                    |error: CollectionError| failed(Key::CollectionNotRemoved, &error, language);
                if library.open_key() == key {
                    let mut last = CollectionError::DeleteOpen;
                    let mut left = false;
                    for next in &candidates {
                        match library.switch(next) {
                            Ok(()) => {
                                left = true;
                                break;
                            }
                            Err(error) => last = error,
                        }
                    }
                    if !left {
                        return Err(failed(last));
                    }
                }
                library.delete(&key).map_err(failed)
            },
            |_, (), _| {},
            cx,
        );
    }

    /// Ask for a collection file and add it as a new collection, then
    /// open it. Merging a file into the open collection is the More
    /// menu's Import scenes.
    pub(super) fn import_collection(&mut self, cx: &mut Context<'_, Self>) {
        let files = Arc::clone(&self.scenes.files);
        if let Some(reason) = files.unavailable_reason() {
            self.notice = Some((Pane::Scenes, reason.into()));
            cx.notify();
            return;
        }
        let picked = pick_path(
            OpenRequest::file(text(Key::CollectionImportPrompt, current())),
            cx,
        );
        let language = current();
        cx.spawn(async move |this, cx| {
            let path = match picked.await {
                Picked::Chosen(path) => path,
                Picked::Cancelled => return,
                Picked::Failed => {
                    // Its error is not repeated: it may hold a path.
                    this.update(cx, |rail, cx| {
                        rail.notice = Some((
                            Pane::Scenes,
                            text(Key::CollectionImportNoDialog, language).into(),
                        ));
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            this.update(cx, |rail, cx| {
                rail.run_collection(
                    move |library| add_from_file(library, files.as_ref(), &path, language),
                    |rail, added, cx| {
                        rail.notice = added.left.map(|said| (Pane::Scenes, said.into()));
                        import_report::show(added.lines, cx);
                    },
                    cx,
                );
            })
            .ok();
        })
        .detach();
    }

    /// Open the rename field asked for by a new collection, once.
    pub(super) fn start_pending_collection_rename(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut Context<'_, Self>,
    ) {
        if std::mem::take(&mut self.collection.rename_next) {
            self.pane = Pane::Scenes;
            self.start_rename(RenameTarget::Collection, window, cx);
        }
    }

    /// Save the collection name typed. From Enter (`from_key`), a refused
    /// name keeps the field open with the reason; when the focus leaves,
    /// the field closes and a refusal is said in the panel.
    pub(super) fn commit_collection_rename(
        &mut self,
        text: String,
        from_key: bool,
        cx: &mut Context<'_, Self>,
    ) {
        let library = self.library();
        let unchanged = text == self.snapshot.name();
        let (Some(library), false) = (library, unchanged) else {
            self.rename = None;
            if from_key {
                self.pending_focus = Some(self.collection.focus.clone());
            }
            cx.notify();
            return;
        };
        if self.collection.renaming {
            return;
        }
        if !from_key {
            self.rename = None;
        }
        self.collection.renaming = true;
        let key = library.open_key();
        self.collection.rename = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { library.rename(&key, &text) })
                .await;
            this.update(cx, |rail, cx| {
                rail.collection.renaming = false;
                let still_open = rail
                    .rename
                    .as_ref()
                    .is_some_and(|rename| rename.target == RenameTarget::Collection);
                match result {
                    Ok(()) => {
                        rail.notice = None;
                        if still_open {
                            rail.rename = None;
                            rail.pending_focus = Some(rail.collection.focus.clone());
                        }
                        rail.sync(cx);
                        rail.refresh_collections(cx);
                    }
                    Err(error) if from_key && still_open => {
                        let message: SharedString = describe_collection(&error, current()).into();
                        if let Some(rename) = rail.rename.as_mut() {
                            rename.error = Some(message);
                            rename
                                .input
                                .update(cx, |input, cx| input.set_state(FieldState::Invalid, cx));
                        }
                    }
                    Err(error) => {
                        rail.notice = Some((
                            Pane::Scenes,
                            failed(Key::CollectionNameNotChanged, &error, current()).into(),
                        ));
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// The collection button under the Scenes header, its menu and the
    /// question before a removal; `None` when no library is wired.
    pub(super) fn collection_bar(
        &self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        self.library()?;
        let mut bar = div().flex().flex_none().flex_col().gap(px(spacing::S));
        if let Some(field) = self.rename_field(RenameTarget::Collection, palette) {
            bar = bar.child(field);
        } else {
            bar = bar.child(self.collection_button(palette, cx));
        }
        if let Some(Removal::Collection(key)) = &self.removal {
            if let Some(question) = self.collection_question(key) {
                bar = bar.child(self.removal_strip(question, palette, cx));
            }
        }
        Some(bar)
    }

    fn collection_button(&self, palette: &Palette, cx: &mut Context<'_, Self>) -> AnyElement {
        let open = self
            .menu
            .as_ref()
            .is_some_and(|open| open.kind == MenuKind::Collections);
        let name: SharedString = self.snapshot.name().to_owned().into();
        let opener = self.collection.focus.clone();
        let mut button = ghost_button("scene-rail-collection", open, false, palette)
            .relative()
            .justify_start()
            .min_w(px(0.0))
            .track_focus(&self.collection.focus)
            .role(Role::Button)
            .aria_label(SharedString::from(fill(
                Key::CollectionButtonName,
                current(),
                &[("name", &name)],
            )))
            .aria_expanded(open)
            .on_click(cx.listener(move |rail, event: &ClickEvent, _, cx| {
                rail.refresh_collections(cx);
                rail.toggle_header_menu(MenuKind::Collections, opener.clone(), event, cx);
            }))
            .child(div().flex_1().min_w(px(0.0)).truncate().child(name))
            .child(chevron(true, CHEVRON, palette.text_muted));
        #[cfg(test)]
        {
            button = button.debug_selector(|| "scene-rail-collection".to_owned());
        }
        if self.visible_focus.as_ref() == Some(&self.collection.focus) {
            button = button.child(focus_ring(radius::SM, BUTTON_BORDER, palette));
        }
        button
            .children(self.element_menu(MenuKind::Collections, Anchor::TopLeft, palette, cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(key: &str, name: Option<&str>) -> CollectionSummary {
        CollectionSummary {
            key: CollectionKey::new(key),
            name: name.map(str::to_owned),
        }
    }

    fn entries(lines: &[MenuLine]) -> Vec<(String, Option<String>, Option<&'static str>)> {
        lines
            .iter()
            .filter_map(|line| match line {
                MenuLine::Entry(entry) => {
                    Some((entry.label.clone(), entry.disabled.clone(), entry.hint))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_menu_lists_collections_and_marks_the_open_one() {
        let listed = [
            summary("a", Some("Talk show")),
            summary("b", None),
            summary("c", Some("Saved name")),
        ];
        let open = CollectionKey::new("c");
        let lines = collection_menu(&listed, Some(&open), "Live name", None, None, false);
        let entries = entries(&lines);
        assert_eq!(entries[0], ("Talk show".to_owned(), None, None));
        assert_eq!(entries[1], ("Live name".to_owned(), None, Some("Open")));
        assert!(entries.contains(&("Remove collection…".to_owned(), None, None)));
        assert!(entries.contains(&("Remove unreadable collection 1…".to_owned(), None, None)));
        let remove = lines.iter().find_map(|line| match line {
            MenuLine::Entry(entry) if entry.label == "Remove collection…" => Some(entry.command),
            _ => None,
        });
        assert_eq!(remove, Some(Command::RemoveCollection(2)));
    }

    #[test]
    fn the_only_readable_collection_cannot_be_removed() {
        let listed = [summary("a", Some("Only")), summary("b", None)];
        let open = CollectionKey::new("a");
        let lines = collection_menu(&listed, Some(&open), "Only", None, None, false);
        assert!(entries(&lines).contains(&(
            "Remove collection…".to_owned(),
            Some("Add another collection first".to_owned()),
            None
        )));
    }

    #[test]
    fn a_busy_menu_waits_and_files_say_why_they_are_off() {
        let listed = [summary("a", Some("One")), summary("b", Some("Two"))];
        let open = CollectionKey::new("a");
        let lines = collection_menu(
            &listed,
            Some(&open),
            "One",
            Some("Not in this build".into()),
            None,
            true,
        );
        for (label, disabled, _) in entries(&lines) {
            let reason = disabled.unwrap_or_else(|| panic!("{label} waits"));
            if label == "Export collection…" {
                assert_eq!(reason, "Not in this build");
            } else {
                assert_eq!(reason, text(BUSY, Language::English), "{label}");
            }
        }
        // Before the first listing, the open collection is named.
        let lines = collection_menu(&[], None, "One", None, None, false);
        assert!(matches!(&lines[1], MenuLine::Caption(text) if text.starts_with("One")));
    }

    #[test]
    fn the_removal_question_names_what_opens_instead() {
        let named = summary("a", Some("Talk show"));
        assert_eq!(
            collection_removal_question(&named, true, 3, Some("Game")),
            "Remove the collection “Talk show” and its 3 scenes? “Game” opens in its place. Its file is kept aside."
        );
        assert_eq!(
            collection_removal_question(&summary("b", None), false, 0, None),
            "Remove this collection? It cannot be opened, and leaves the list. Its file is kept aside."
        );
    }

    #[test]
    fn the_menu_and_the_questions_speak_french() {
        let app = gpui::TestAppContext::single();
        app.update(|cx| {
            crate::locale::choose(crate::locale::LanguageChoice::Fixed(Language::French), cx);
        });
        let listed = [summary("a", Some("Talk-show")), summary("b", None)];
        let open = CollectionKey::new("a");
        let lines = collection_menu(&listed, Some(&open), "Talk-show", None, None, true);
        assert!(matches!(lines[0], MenuLine::Section("Collections")));
        let labels = entries(&lines);
        assert_eq!(
            labels[0],
            (
                "Talk-show".to_owned(),
                Some("Attendez la fin de la dernière modification".to_owned()),
                Some("Ouverte")
            )
        );
        assert!(labels
            .iter()
            .any(|(label, _, _)| label == "Supprimer la collection illisible 1…"));
        assert_eq!(
            collection_removal_question(&listed[0], true, 1, Some("Jeu")),
            "Supprimer la collection «\u{a0}Talk-show\u{a0}» et sa scène\u{a0}? «\u{a0}Jeu\u{a0}» \
             s’ouvre à sa place. Son fichier est mis de côté."
        );
        assert_eq!(
            describe_collection(&CollectionError::NameTaken, Language::French),
            "Une autre collection porte ce nom."
        );
        // Leave the thread in English for whatever runs on it next.
        app.update(|cx| {
            crate::locale::choose(crate::locale::LanguageChoice::Fixed(Language::English), cx);
        });
    }
}
