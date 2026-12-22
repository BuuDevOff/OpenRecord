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

use std::sync::Arc;

use gpui::{
    div, prelude::*, Anchor, AnyElement, ClickEvent, Context, Div, FocusHandle, PathPromptOptions,
    Role, SharedString, Task,
};
use openrecord_application::ports::scenes::{CollectionKey, CollectionSummary};
use openrecord_application::services::scene::{CollectionError, SceneCollections};

use super::menus::{entry_unless, hinted, Command, MenuKind, MenuLine};
use super::model::describe;
use super::scene_list::{count_label, plain_error};
use super::{Pane, Removal, RenameTarget, ScenesRail};
use crate::components::{chevron, focus_ring, ghost_button, FieldState};
use crate::theme::Palette;
use crate::tokens::{px, radius, spacing};

/// Side of the chevron on the collection button.
const CHEVRON: f32 = 12.0;
/// Border of the collection button, for its focus ring.
const BUTTON_BORDER: f32 = 1.0;
/// Why every entry waits while a collection intent runs.
const BUSY: &str = "Wait for the last change to finish";

/// What the rail knows of the user's collections.
pub(super) struct CollectionMenu {
    /// The collections as last listed; empty before the first listing.
    pub(super) listed: Vec<CollectionSummary>,
    /// The open collection's key as the rail last saw it.
    pub(super) open: Option<CollectionKey>,
    /// Grows each time another collection opens. Drags carry it, so one
    /// that started before a switch is dropped.
    pub(super) epoch: u64,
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
}

impl CollectionMenu {
    pub(super) fn new(cx: &mut Context<'_, ScenesRail>) -> Self {
        Self {
            listed: Vec::new(),
            open: None,
            epoch: 0,
            busy: false,
            focus: cx.focus_handle().tab_stop(true),
            rename_next: false,
            renaming: false,
            listing: None,
            action: None,
        }
    }
}

/// A refused collection intent, as the rail says it. Library errors never
/// carry a path or a name (ADR-0129).
pub(super) fn describe_collection(error: &CollectionError) -> String {
    match error {
        CollectionError::Scene(error) => describe(error),
        CollectionError::NameTaken => "Another collection has this name.".to_owned(),
        CollectionError::DeleteOpen => {
            "Open another collection before removing this one.".to_owned()
        }
        CollectionError::Unknown => {
            "That collection is gone. The list is up to date now.".to_owned()
        }
        CollectionError::Library(error) => {
            format!(
                "The collections could not be changed: {}.",
                plain_error(&error.to_string())
            )
        }
    }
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
    let wait = || busy.then(|| BUSY.to_owned());
    let mut lines = vec![MenuLine::Section("Collections")];
    if listed.is_empty() {
        lines.push(MenuLine::Caption(format!(
            "{open_name} (listing the others…)"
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
        lines.push(hinted(line, is_open.then_some("Open")));
    }
    let open_index = listed.iter().position(|summary| Some(&summary.key) == open);
    let others = listed
        .iter()
        .filter(|summary| summary.name.is_some() && Some(&summary.key) != open)
        .count();
    lines.push(MenuLine::Separator);
    lines.push(entry_unless(
        "New collection",
        &[],
        Command::NewCollection,
        wait(),
    ));
    lines.push(entry_unless(
        "Duplicate collection",
        &[],
        Command::DuplicateCollection,
        wait(),
    ));
    lines.push(entry_unless(
        "Rename collection…",
        &[],
        Command::RenameCollection,
        wait(),
    ));
    let remove_blocked = wait().or_else(|| match open_index {
        None => Some("Listing the collections".to_owned()),
        Some(_) if others == 0 => Some("Add another collection first".to_owned()),
        Some(_) => None,
    });
    lines.push(entry_unless(
        "Remove collection…",
        &[],
        Command::RemoveCollection(open_index.unwrap_or(usize::MAX)),
        remove_blocked,
    ));
    lines.push(MenuLine::Separator);
    lines.push(entry_unless(
        "Import collection…",
        &[],
        Command::ImportCollection,
        wait().or_else(|| files.clone()),
    ));
    lines.push(entry_unless(
        "Export collection…",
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
        lines.push(MenuLine::Section("Cannot be opened"));
        for (number, index) in unreadable.into_iter().enumerate() {
            lines.push(entry_unless(
                format!("Remove unreadable collection {}…", number + 1),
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
    let Some(name) = summary.name.as_deref() else {
        return "Remove this collection? It cannot be opened, and leaves the list. Its file is kept aside."
            .to_owned();
    };
    let held = count_label(scenes, "scene", "scenes");
    match (open, next) {
        (true, Some(next)) => format!(
            "Remove the collection “{name}” and its {held}? “{next}” opens in its place. Its file is kept aside."
        ),
        _ => format!("Remove the collection “{name}”? Its file is kept aside."),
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
            self.dismissed = None;
            self.rename = None;
            self.removal = None;
            self.selection.clear();
            self.selection_scene = None;
            self.collapsed.clear();
        }
        self.refresh_collections(cx);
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
                            format!(
                                "The collections could not be listed: {}.",
                                plain_error(&error.to_string())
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
            .then(|| "No scenes to export".to_owned());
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
        self.run_collection(
            move |library| {
                library.switch(&key).map_err(|error| {
                    format!("Collection not opened. {}", describe_collection(&error))
                })
            },
            |_, (), _| {},
            cx,
        );
    }

    /// Make an empty collection, open it and ask for its name.
    pub(super) fn new_collection(&mut self, cx: &mut Context<'_, Self>) {
        self.run_collection(
            |library| {
                let key = library
                    .create(None)
                    .map_err(|error| describe_collection(&error))?;
                library.switch(&key).map_err(|error| {
                    format!(
                        "Collection made but not opened. {}",
                        describe_collection(&error)
                    )
                })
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
        self.run_collection(
            |library| {
                let key = library
                    .duplicate(None)
                    .map_err(|error| describe_collection(&error))?;
                library.switch(&key).map_err(|error| {
                    format!("Copy made but not opened. {}", describe_collection(&error))
                })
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
        self.run_collection(
            move |library| {
                let failed = |error: CollectionError| {
                    format!("Collection not removed. {}", describe_collection(&error))
                };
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
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import".into()),
        });
        cx.spawn(async move |this, cx| {
            let path = match picked.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                // Cancelled, or the dialog went away with the window.
                Ok(Ok(None)) | Err(_) => None,
                Ok(Err(_)) => {
                    // Its error is not repeated: it may hold a path.
                    this.update(cx, |rail, cx| {
                        rail.notice = Some((
                            Pane::Scenes,
                            "Could not import the collection: the file dialog did not open.".into(),
                        ));
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            let Some(path) = path else {
                return;
            };
            this.update(cx, |rail, cx| {
                rail.run_collection(
                    move |library| {
                        let document = files.read(&path).map_err(|error| {
                            format!(
                                "Could not import the collection: {}.",
                                plain_error(&error.to_string())
                            )
                        })?;
                        let key = library.add(document).map_err(|error| {
                            format!("Collection not imported. {}", describe_collection(&error))
                        })?;
                        library.switch(&key).map_err(|error| {
                            format!(
                                "Collection imported but not opened. {}",
                                describe_collection(&error)
                            )
                        })
                    },
                    |_, (), _| {},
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
        self.collection.action = Some(cx.spawn(async move |this, cx| {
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
                        let message: SharedString = describe_collection(&error).into();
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
                            format!("Name not changed. {}", describe_collection(&error)).into(),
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
            .aria_label(SharedString::from(format!("Scene collection: {name}")))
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
                assert_eq!(reason, BUSY, "{label}");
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
}
