//! The scenes rail: the left column of Production, with the scene list
//! over the sources of the active scene (ADR-0026, TASK.md 11.4).
//!
//! Every edit goes through the one [`SceneService`] of [`UiServices`],
//! so each lands in the undo history. Edits change memory only; the rail
//! saves them a moment later on the background executor, when the
//! composition root wired a saved collection. The rail redraws when the
//! service reports a change, whoever made it.
//!
//! What the rail shows is the scene model, with the state of each source
//! as the preview reports it; the stage draws the scene.
//!
//! [`SceneService`]: openrecord_application::services::scene::SceneService

#[cfg(all(test, debug_assertions))]
mod accessible_names_tests;
mod adding;
#[cfg(test)]
mod adding_tests;
mod browser_settings;
#[cfg(all(test, debug_assertions))]
mod browser_settings_tests;
#[cfg(test)]
mod building_tests;
mod collections;
#[cfg(all(test, debug_assertions))]
mod collections_tests;
mod copying;
#[cfg(test)]
mod copying_tests;
#[cfg(debug_assertions)]
pub(super) mod demo;
mod device_settings;
mod display_picker;
mod files;
#[cfg(test)]
mod files_tests;
mod item_keys;
#[cfg(all(test, debug_assertions))]
mod keyboard_tests;
pub(super) mod keys;
mod media_settings;
#[cfg(all(test, debug_assertions))]
mod media_settings_tests;
mod menus;
mod model;
mod network_settings;
#[cfg(test)]
mod network_settings_tests;
mod plugin_settings;
mod projector_menu;
mod scale_filter;
mod scene_list;
mod slideshow_settings;
#[cfg(all(test, debug_assertions))]
mod slideshow_settings_tests;
mod sound_notes;
#[cfg(test)]
mod sound_notes_tests;
mod source_settings;
pub(super) mod source_status;
#[cfg(test)]
mod source_status_tests;
mod source_tree;
#[cfg(all(test, debug_assertions))]
mod text_edit_tests;
mod video_file_settings;
#[cfg(all(test, debug_assertions))]
mod video_file_settings_tests;
mod widget_settings;
#[cfg(test)]
mod widget_settings_tests;
mod widgets;
pub(super) mod words;

use std::collections::HashSet;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    div, prelude::*, AnyView, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable,
    MouseButton, Pixels, Point, ScrollHandle, SharedString, Subscription, Task, Window,
};
use openrecord_application::ports::browser_page::BrowserPageControl;
use openrecord_application::ports::scenes::CollectionKey;
use openrecord_application::services::scene::{EditLabel, SaveState};
use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::scene::{Scene, SceneCollection, SceneError};
use openrecord_domain::source::SourceKindTag;

use self::browser_settings::PageField;
use self::display_picker::DisplayPicker;
pub use self::item_keys::ItemShortcut;
use self::keys::{
    Cancel, Duplicate, MoveDown, MoveUp, OpenMenu as OpenMenuAction, Redo, Remove,
    Rename as RenameAction, Undo, KEY_CONTEXT,
};
use self::menus::{first_available, Command, MenuAnchor, MenuKind, OpenMenu};
use self::model::{describe, item_drop, item_step, scene_step_index, Selection};
pub(super) use self::scale_filter::filter_name;
use self::source_settings::{escape_text, unescape_text, CaptureLists};
pub(crate) use self::widget_settings::alert_phrases;
use super::hotkeys::{is_part_shortcut, RENAME};
use super::light::PanelLight;
use crate::components::{FieldState, TextInput, TextInputEvent};
use crate::locale::{say_with, Key};
use crate::services::{SceneServices, UiServices};
use crate::theme::Appearance;
use crate::tokens::{px, spacing};

/// How long the rail waits after the last edit before saving.
const SAVE_DELAY: Duration = Duration::from_millis(500);
/// Bytes a name field accepts: more than the 100 characters a name may
/// have, so an over-long paste is reported rather than cut short.
const NAME_FIELD_BYTES: usize = 1024;
/// Bytes the text field of a text source accepts: its longest text, each
/// character four bytes, every one a written line break (ADR-0139).
const TEXT_FIELD_BYTES: usize = openrecord_domain::scene::limits::MAX_TEXT_CHARS * 8;

/// The user picked a scene in the list, the active one included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScenePicked(pub SceneId);

/// A command of the canvas's menu goes on in the rail: the rail must be
/// shown first, wherever it is, then given it with
/// [`ScenesRail::go_on`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct GoesOnInRail(Command);

/// Which panel the keyboard works in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pane {
    Scenes,
    Sources,
}

/// What is being renamed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RenameTarget {
    Scene(SceneId),
    Item(SceneId, SceneItemId),
    /// The open scene collection's name (ADR-0129).
    Collection,
    /// The text of the text source an item shows (ADR-0139).
    Text(SceneId, SceneItemId),
    /// A setting of the browser source an item shows (ADR-0313).
    Page(SceneId, SceneItemId, PageField),
}

impl RenameTarget {
    /// The panel its field is drawn in.
    const fn pane(self) -> Pane {
        match self {
            Self::Scene(_) | Self::Collection => Pane::Scenes,
            Self::Item(..) | Self::Text(..) | Self::Page(..) => Pane::Sources,
        }
    }
}

/// An open rename field.
struct Rename {
    target: RenameTarget,
    input: Entity<TextInput>,
    /// Why the last name was refused.
    error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

/// A removal waiting for the user's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Removal {
    Scene(SceneId),
    Items(SceneId, Vec<SceneItemId>),
    /// A scene collection (ADR-0129).
    Collection(CollectionKey),
}

/// Focus handles of the rail.
struct RailFocus {
    /// The rail itself, focused by a press on its background.
    rail: FocusHandle,
    scenes: FocusHandle,
    sources: FocusHandle,
    add_scene: FocusHandle,
    more: FocusHandle,
    add_source: FocusHandle,
    menu: FocusHandle,
    keep: FocusHandle,
    confirm: FocusHandle,
}

impl RailFocus {
    fn new(cx: &mut Context<'_, ScenesRail>) -> Self {
        Self {
            rail: cx.focus_handle(),
            scenes: cx.focus_handle().tab_stop(true),
            sources: cx.focus_handle().tab_stop(true),
            add_scene: cx.focus_handle().tab_stop(true),
            more: cx.focus_handle().tab_stop(true),
            add_source: cx.focus_handle().tab_stop(true),
            menu: cx.focus_handle(),
            keep: cx.focus_handle().tab_stop(true),
            confirm: cx.focus_handle().tab_stop(true),
        }
    }
}

/// The scenes rail.
pub struct ScenesRail {
    scenes: SceneServices,
    /// Turns the browser sources on and off, and loads their pages again
    /// (ADR-0313).
    browser_pages: Option<Arc<dyn BrowserPageControl>>,
    snapshot: Arc<SceneCollection>,
    /// Revision of `snapshot`; `None` before the first sync.
    revision: Option<u64>,
    active: Option<SceneId>,
    undo: Option<EditLabel>,
    redo: Option<EditLabel>,
    save: SaveState,
    selection: Selection,
    /// The scene `selection` belongs to.
    selection_scene: Option<SceneId>,
    /// Groups whose members are hidden from the tree. UI state only.
    collapsed: HashSet<SceneItemId>,
    pane: Pane,
    rename: Option<Rename>,
    removal: Option<Removal>,
    menu: Option<OpenMenu>,
    /// The scene collections and their menu (ADR-0129).
    collection: collections::CollectionMenu,
    /// Whether the PC canvas shows its safe areas (ADR-0119). UI state
    /// only, not saved.
    safe_areas: bool,
    /// The press that last closed a menu, so the button that opened it
    /// does not reopen it on the same press.
    dismissed: Option<(MenuKind, Point<Pixels>)>,
    /// What the open menu shows fullscreen, and on which displays.
    projection: projector_menu::Projection,
    /// The displays and windows a capture source's menu lists.
    captures: CaptureLists,
    /// The listing of the displays in flight.
    displays_task: Option<Task<()>>,
    /// The listing of the windows in flight.
    windows_task: Option<Task<()>>,
    /// The listing of the cameras and capture cards in flight.
    devices_task: Option<Task<()>>,
    /// The reading of the chosen device's modes in flight.
    modes_task: Option<Task<()>>,
    /// The reading of the installed plugins in flight.
    plugins_task: Option<Task<()>>,
    /// The open display picker of a display source (ADR-0196).
    picker: Option<(Entity<DisplayPicker>, Subscription)>,
    /// The last refused edit or failed file operation.
    notice: Option<(Pane, SharedString)>,
    /// What the last command did, when nothing else on screen shows it.
    told: Option<(Pane, SharedString)>,
    focus: RailFocus,
    /// Focus to move, once the element holding it is drawn.
    pending_focus: Option<FocusHandle>,
    /// The height a menu has room for in the window it is drawn in.
    menu_room: Pixels,
    /// What Paste places.
    copied: copying::Copied,
    /// How far the open menu is scrolled.
    menu_scroll: ScrollHandle,
    /// Focus to move in the main window, for the menu the canvas opened.
    canvas_focus: Option<FocusHandle>,
    /// The focused handle while the keyboard moved the focus last.
    visible_focus: Option<FocusHandle>,
    /// The delayed save; replacing it restarts the delay.
    save_task: Option<Task<()>>,
    /// The pointer light on the scene list and on the sources.
    lights: [Entity<PanelLight>; 2],
    /// The button that opens the rail in its own window, at the end of its
    /// first header (ADR-0315).
    detach: Option<AnyView>,
    /// What each source is doing, as last read (ADR-0197).
    statuses: source_status::Statuses,
    /// Which files of the scenes are not heard, as last read (ADR-0333).
    sounds: sound_notes::SoundNotes,
    _watch: Task<()>,
    /// Reads the statuses again about once a second.
    _statuses: Task<()>,
    /// Debug builds: a state to open with the first render.
    #[cfg(debug_assertions)]
    demo_start: Option<demo::Start>,
}

impl fmt::Debug for ScenesRail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Names are the user's content: only counts and ids here.
        f.debug_struct("ScenesRail")
            .field("scenes", &self.snapshot.scenes().len())
            .field("active", &self.active)
            .field("revision", &self.revision)
            .field("selection", &self.selection.items().len())
            .field("pane", &self.pane)
            .finish_non_exhaustive()
    }
}

impl EventEmitter<ScenePicked> for ScenesRail {}
impl EventEmitter<GoesOnInRail> for ScenesRail {}

impl ScenesRail {
    /// The rail of the scene collection in [`UiServices`].
    pub fn new(cx: &mut Context<'_, Self>) -> Self {
        keys::bind_keys(cx);
        #[cfg(debug_assertions)]
        let demo = demo::from_env();
        #[cfg(debug_assertions)]
        if demo.seed {
            demo::seed(cx);
        }
        let scenes = cx.global::<UiServices>().scenes.clone();
        let mut subscription = scenes.service.subscribe();
        let watch = cx.spawn(async move |this, cx| {
            while subscription.changed().await.is_some() {
                if this.update(cx, Self::sync).is_err() {
                    break;
                }
            }
        });
        let mut rail = Self {
            snapshot: scenes.service.snapshot(),
            scenes,
            browser_pages: cx.global::<UiServices>().browser_pages.clone(),
            revision: None,
            active: None,
            undo: None,
            redo: None,
            save: SaveState::Saved,
            selection: Selection::default(),
            selection_scene: None,
            collapsed: HashSet::new(),
            pane: Pane::Scenes,
            rename: None,
            removal: None,
            menu: None,
            collection: collections::CollectionMenu::new(cx),
            safe_areas: false,
            dismissed: None,
            projection: projector_menu::Projection::default(),
            captures: CaptureLists::default(),
            displays_task: None,
            windows_task: None,
            devices_task: None,
            modes_task: None,
            plugins_task: None,
            picker: None,
            notice: None,
            told: None,
            focus: RailFocus::new(cx),
            pending_focus: None,
            menu_room: px(0.0),
            copied: copying::Copied::default(),
            menu_scroll: ScrollHandle::new(),
            canvas_focus: None,
            visible_focus: None,
            save_task: None,
            detach: None,
            lights: [
                cx.new(|_| PanelLight::default()),
                cx.new(|_| PanelLight::default()),
            ],
            statuses: source_status::Statuses::default(),
            sounds: sound_notes::follow(cx),
            _watch: watch,
            _statuses: source_status::poll(cx, Self::refresh_statuses),
            #[cfg(debug_assertions)]
            demo_start: demo.start,
        };
        rail.sync(cx);
        rail.refresh_statuses(cx);
        rail
    }

    /// Draw `button` at the end of the rail's first header.
    pub(super) fn set_detach_button(&mut self, button: AnyView) {
        self.detach = Some(button);
    }

    /// The pointer moved to `at`, or left the window (`None`), while the
    /// pointer light is on. The rail is drawn again, without being
    /// notified, only when the light reaches its panels, before or after
    /// the move.
    pub(super) fn catch_light(&self, at: Option<Point<Pixels>>, cx: &mut Context<'_, Self>) {
        for light in &self.lights {
            light.update(cx, |light, cx| light.follow(at, cx));
        }
    }

    /// The rail is about to be drawn in another window (ADR-0315): save
    /// what is typed in a field, whose loss of the focus is told in the
    /// window it was opened in only, close the menu, and put out the
    /// pointer light, which follows the pointer of the main window.
    pub(super) fn change_window(&mut self, cx: &mut Context<'_, Self>) {
        self.commit_rename(false, cx);
        self.menu = None;
        self.catch_light(None, cx);
        cx.notify();
    }

    /// Whether the pointer light is drawn on a panel of the rail.
    #[cfg(test)]
    pub(super) fn is_lit(&self, cx: &gpui::App) -> bool {
        self.lights.iter().any(|light| light.read(cx).is_lit())
    }

    /// Open the menu that lists the most, as its button does.
    #[cfg(test)]
    pub(super) fn open_longest_menu(&mut self, cx: &mut Context<'_, Self>) {
        let opener = self.focus.add_source.clone();
        self.open_menu(MenuKind::AddSource, MenuAnchor::Element, opener, cx);
    }

    /// Choose the display and the area of `source`, as its menu does.
    #[cfg(test)]
    pub(super) fn choose_area(
        &mut self,
        source: openrecord_domain::ids::SourceId,
        cx: &mut Context<'_, Self>,
    ) {
        self.open_picker(source, cx);
    }

    fn service(&self) -> &Arc<openrecord_application::services::scene::SceneService> {
        &self.scenes.service
    }

    /// The active scene in the current snapshot.
    fn active_scene(&self) -> Option<&Scene> {
        self.active.and_then(|id| self.snapshot.scene(id))
    }

    /// Read the service again after a change, drop UI state that points
    /// at what no longer exists, and save a moment later.
    fn sync(&mut self, cx: &mut Context<'_, Self>) {
        let service = Arc::clone(self.service());
        let revision = service.revision();
        let save = service.save_state();
        if self.revision == Some(revision) && save == self.save {
            return;
        }
        let changed = self.revision != Some(revision);
        self.revision = Some(revision);
        self.collection.opened = service.opened();
        self.snapshot = service.snapshot();
        self.active = service.active();
        self.undo = service.undo_label();
        self.redo = service.redo_label();
        self.save = save;
        // Before the selection is checked: a switch may keep scene ids.
        self.follow_collection(cx);

        if self.selection_scene != self.active {
            self.selection.clear();
            self.selection_scene = self.active;
            self.collapsed.clear();
        }
        let snapshot = Arc::clone(&self.snapshot);
        let scene = self.active.and_then(|id| snapshot.scene(id));
        self.selection.prune(scene);
        self.collapsed
            .retain(|id| scene.is_some_and(|scene| scene.item(*id).is_some()));
        self.prune_targets(&snapshot);

        if model::save_due(changed, self.scenes.persistence, &self.save) {
            self.schedule_save(cx);
        }
        cx.notify();
    }

    /// Close the rename field, the removal question and the menu when what
    /// they act on is gone (after an undo, say).
    fn prune_targets(&mut self, snapshot: &SceneCollection) {
        let scene_exists = |id: SceneId| snapshot.scene(id).is_some();
        let item_exists = |scene: SceneId, item: SceneItemId| snapshot.item(scene, item).is_some();
        if let Some(rename) = &self.rename {
            let alive = match rename.target {
                RenameTarget::Scene(id) => scene_exists(id),
                RenameTarget::Collection => true,
                RenameTarget::Item(scene, item)
                | RenameTarget::Text(scene, item)
                | RenameTarget::Page(scene, item, _) => {
                    Some(scene) == self.active && item_exists(scene, item)
                }
            };
            if !alive {
                self.rename = None;
                self.pending_focus = Some(self.pane_focus());
            }
        }
        if let Some(removal) = &self.removal {
            let alive = match removal {
                Removal::Scene(id) => scene_exists(*id),
                // Checked against the list when it comes back.
                Removal::Collection(_) => true,
                Removal::Items(scene, items) => {
                    Some(*scene) == self.active
                        && items.iter().all(|item| item_exists(*scene, *item))
                }
            };
            if !alive {
                self.removal = None;
                self.pending_focus = Some(self.pane_focus());
            }
        }
        if let Some(open) = &self.menu {
            let alive = match open.kind {
                MenuKind::Scene(id) => scene_exists(id),
                MenuKind::Item(item) => self.active.is_some_and(|scene| item_exists(scene, item)),
                MenuKind::AddSource => self.active.is_some(),
                MenuKind::SceneMore | MenuKind::Canvas | MenuKind::Collections => true,
            };
            if !alive {
                self.menu = None;
            }
        }
    }

    /// Save on the background executor once no edit came for
    /// [`SAVE_DELAY`].
    fn schedule_save(&mut self, cx: &mut Context<'_, Self>) {
        let service = Arc::clone(self.service());
        self.save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            // The failure, if any, is kept by the service and read back
            // as its save state.
            let _ = cx
                .background_executor()
                .spawn(async move { service.flush() })
                .await;
            this.update(cx, |rail, cx| {
                let save = rail.service().save_state();
                if save != rail.save {
                    rail.save = save;
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    /// Apply an edit's result: on success, read the service again; on a
    /// refusal, say why in the panel the keyboard works in.
    fn apply<T>(&mut self, result: Result<T, SceneError>, cx: &mut Context<'_, Self>) -> Option<T> {
        self.told = None;
        match result {
            Ok(value) => {
                self.notice = None;
                self.sync(cx);
                Some(value)
            }
            Err(error) => {
                self.notice = Some((self.pane, describe(&error).into()));
                cx.notify();
                None
            }
        }
    }

    /// The focus handle of the panel the keyboard works in.
    fn pane_focus(&self) -> FocusHandle {
        match self.pane {
            Pane::Scenes => self.focus.scenes.clone(),
            Pane::Sources => self.focus.sources.clone(),
        }
    }

    /// The panel holding the focus, else the one used last.
    fn focused_pane(&mut self, window: &Window, cx: &mut Context<'_, Self>) -> Pane {
        if self.focus.sources.contains_focused(window, cx)
            || self.focus.add_source.is_focused(window)
        {
            self.pane = Pane::Sources;
        } else if self.focus.scenes.contains_focused(window, cx)
            || self.focus.add_scene.is_focused(window)
            || self.focus.more.is_focused(window)
            || self.collection.focus.is_focused(window)
        {
            self.pane = Pane::Scenes;
        }
        self.pane
    }

    /// Whether the focus is on a list or on the rail's background, and not
    /// on one of its buttons or in the display picker.
    fn lists_have_focus(&self, window: &Window) -> bool {
        [&self.focus.scenes, &self.focus.sources, &self.focus.rail]
            .into_iter()
            .any(|focus| focus.is_focused(window))
    }

    // ----- Scenes -----

    /// The user picked `scene`: it becomes the active scene. The pick is
    /// told even when it was active already, for the studio may hold
    /// another scene on air or in the Preview.
    pub(super) fn select_scene(&mut self, scene: SceneId, cx: &mut Context<'_, Self>) {
        self.pane = Pane::Scenes;
        // Choosing a scene changes no scene. A notice about the scenes
        // stays: the click that picks a scene is often the one that
        // closed a refused rename, and its reason must still be read.
        let kept = self.notice.take().filter(|(pane, _)| *pane == Pane::Scenes);
        let result = self.service().set_active(scene);
        if self.apply(result, cx).is_some() {
            self.notice = kept;
            cx.emit(ScenePicked(scene));
        }
    }

    fn add_scene(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.pane = Pane::Scenes;
        let result = self.service().add_scene(None);
        if let Some(scene) = self.apply(result, cx) {
            let result = self.service().set_active(scene);
            self.apply(result, cx);
            self.start_rename(RenameTarget::Scene(scene), window, cx);
        }
    }

    fn duplicate_scene(&mut self, scene: SceneId, cx: &mut Context<'_, Self>) {
        self.pane = Pane::Scenes;
        let result = self.service().duplicate_scene(scene);
        if let Some(copy) = self.apply(result, cx) {
            let result = self.service().set_active(copy);
            self.apply(result, cx);
        }
    }

    fn move_scene(&mut self, scene: SceneId, up: bool, cx: &mut Context<'_, Self>) {
        self.pane = Pane::Scenes;
        let len = self.snapshot.scenes().len();
        let Some(index) = self.snapshot.scene_index(scene) else {
            return;
        };
        if let Some(to) = scene_step_index(index, len, up) {
            let result = self.service().move_scene(scene, to, None);
            self.apply(result, cx);
        }
    }

    fn drop_scene(&mut self, scene: SceneId, target: SceneId, cx: &mut Context<'_, Self>) {
        self.pane = Pane::Scenes;
        let (Some(from), Some(to)) = (
            self.snapshot.scene_index(scene),
            self.snapshot.scene_index(target),
        ) else {
            return;
        };
        if let Some(to) = model::scene_drop_index(from, to, self.snapshot.scenes().len()) {
            let result = self.service().move_scene(scene, to, None);
            self.apply(result, cx);
        }
    }

    // ----- Items -----

    fn click_item(&mut self, item: SceneItemId, event: &ClickEvent, cx: &mut Context<'_, Self>) {
        self.pane = Pane::Sources;
        let modifiers = event.modifiers();
        if modifiers.secondary(cx) {
            self.selection.toggle(item);
        } else if modifiers.shift {
            let order = self.item_order();
            self.selection.extend_to(item, &order);
        } else {
            self.selection.select_only(item);
        }
        cx.notify();
    }

    // ----- From the canvas (ADR-0029) -----

    /// The selected items of the active scene.
    pub fn selected(&self) -> &[SceneItemId] {
        self.selection.items()
    }

    /// A press on the canvas picked `item`: select it alone, unless it is
    /// selected already, and show it in the Sources list.
    pub fn select_from_canvas(&mut self, item: SceneItemId, cx: &mut Context<'_, Self>) {
        self.pane = Pane::Sources;
        if !self.selection.contains(item) {
            self.selection.select_only(item);
        }
        self.reveal(item);
        cx.notify();
    }

    /// A press on the canvas with the add-to-selection modifier picked
    /// `item`: add it to the selection, or take it out.
    pub fn toggle_from_canvas(&mut self, item: SceneItemId, cx: &mut Context<'_, Self>) {
        self.pane = Pane::Sources;
        self.selection.toggle(item);
        self.reveal(item);
        cx.notify();
    }

    /// A press on empty canvas: nothing is selected.
    pub fn clear_from_canvas(&mut self, cx: &mut Context<'_, Self>) {
        if !self.selection.items().is_empty() {
            self.selection.clear();
            cx.notify();
        }
    }

    /// Open the group holding `item`, so its row shows.
    fn reveal(&mut self, item: SceneItemId) {
        let group = self
            .active_scene()
            .and_then(|scene| scene.locate(item))
            .and_then(|location| location.group);
        if let Some(group) = group {
            self.collapsed.remove(&group);
        }
    }

    /// The items as the tree shows them.
    fn item_order(&self) -> Vec<SceneItemId> {
        self.active_scene().map_or_default(|scene| {
            model::source_rows(&self.snapshot, scene, &self.collapsed, &self.selection)
                .into_iter()
                .map(|row| row.item)
                .collect()
        })
    }

    fn add_source(
        &mut self,
        tag: SourceKindTag,
        cx: &mut Context<'_, Self>,
    ) -> Option<SceneItemId> {
        let host = self.active?;
        self.pane = Pane::Sources;
        let result = self.service().add_source(host, tag.default_kind(), None);
        let (_, item) = self.apply(result, cx)?;
        self.selection.select_only(item);
        Some(item)
    }

    fn nest_scene(&mut self, nested: SceneId, cx: &mut Context<'_, Self>) {
        let Some(host) = self.active else {
            return;
        };
        self.pane = Pane::Sources;
        let result = self.service().add_nested_scene(host, nested);
        if let Some(item) = self.apply(result, cx) {
            self.selection.select_only(item);
        }
    }

    fn duplicate_item(&mut self, item: SceneItemId, cx: &mut Context<'_, Self>) {
        let Some(scene) = self.active else {
            return;
        };
        self.pane = Pane::Sources;
        let result = self.service().duplicate_item(scene, item);
        if let Some(copy) = self.apply(result, cx) {
            self.selection.select_only(copy);
        }
    }

    fn set_visible(&mut self, item: SceneItemId, visible: bool, cx: &mut Context<'_, Self>) {
        if let Some(scene) = self.active {
            let result = self.service().set_item_visible(scene, item, visible);
            self.apply(result, cx);
        }
    }

    fn set_locked(&mut self, item: SceneItemId, locked: bool, cx: &mut Context<'_, Self>) {
        if let Some(scene) = self.active {
            let result = self.service().set_item_locked(scene, item, locked);
            self.apply(result, cx);
        }
    }

    fn group(&mut self, cx: &mut Context<'_, Self>) {
        let Some(scene) = self.active else {
            return;
        };
        self.pane = Pane::Sources;
        let items = self.selection.items().to_vec();
        let result = self.service().group_items(scene, &items);
        if let Some(group) = self.apply(result, cx) {
            self.selection.select_only(group);
        }
    }

    fn ungroup(&mut self, group: SceneItemId, cx: &mut Context<'_, Self>) {
        let Some(scene) = self.active else {
            return;
        };
        self.pane = Pane::Sources;
        let result = self.service().ungroup(scene, group);
        self.apply(result, cx);
    }

    fn move_item(&mut self, item: SceneItemId, toward_front: bool, cx: &mut Context<'_, Self>) {
        self.pane = Pane::Sources;
        let Some(scene) = self.active_scene() else {
            return;
        };
        let scene_id = scene.id;
        if let Some(to) = item_step(scene, item, toward_front) {
            let result = self.service().move_item(scene_id, item, to, None);
            self.apply(result, cx);
        }
    }

    fn drop_item(&mut self, item: SceneItemId, target: SceneItemId, cx: &mut Context<'_, Self>) {
        self.pane = Pane::Sources;
        let Some(scene) = self.active_scene() else {
            return;
        };
        let scene_id = scene.id;
        if let Some(to) = item_drop(scene, item, target) {
            let result = self.service().move_item(scene_id, item, to, None);
            if self.apply(result, cx).is_some() {
                self.selection.select_only(item);
            }
        }
    }

    fn toggle_group(&mut self, group: SceneItemId, cx: &mut Context<'_, Self>) {
        if !self.collapsed.remove(&group) {
            self.collapsed.insert(group);
            // Members leave the tree: keep the selection on what is shown.
            if let Some(scene) = self.active_scene() {
                let members: Vec<SceneItemId> = scene.item(group).map_or_default(|group| {
                    group.members().iter().map(|member| member.id).collect()
                });
                if members
                    .iter()
                    .any(|member| self.selection.contains(*member))
                {
                    self.selection.select_only(group);
                }
            }
        }
        cx.notify();
    }

    // ----- Rename -----

    fn start_rename(
        &mut self,
        target: RenameTarget,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let current = match target {
            RenameTarget::Scene(scene) => {
                self.snapshot.scene(scene).map(|scene| scene.name.clone())
            }
            RenameTarget::Item(scene, item) => self
                .snapshot
                .item(scene, item)
                .map(|found| model::item_name(&self.snapshot, found)),
            RenameTarget::Collection => self.library().map(|_| self.snapshot.name().to_owned()),
            RenameTarget::Text(scene, item) => {
                source_settings::item_text(&self.snapshot, scene, item)
                    .map(|text| escape_text(&text))
            }
            RenameTarget::Page(scene, item, field) => self.page_field_text(scene, item, field),
        };
        let Some(current) = current else {
            return;
        };
        self.menu = None;
        self.removal = None;
        let aria = match target {
            RenameTarget::Scene(_) => Key::RailSceneName,
            RenameTarget::Item(..) => Key::RailSourceName,
            RenameTarget::Collection => Key::RailCollectionName,
            RenameTarget::Text(scene, item) if self.is_network(scene, item) => Key::NetworkField,
            RenameTarget::Text(..) => Key::RailSourceText,
            RenameTarget::Page(_, _, field) => field.label(),
        };
        let (placeholder, limit) = match target {
            RenameTarget::Text(scene, item) if self.is_network(scene, item) => {
                (Key::NetworkField, TEXT_FIELD_BYTES)
            }
            RenameTarget::Text(..) => (Key::RailText, TEXT_FIELD_BYTES),
            RenameTarget::Page(_, _, field) => (field.label(), field.bytes()),
            _ => (Key::RailName, NAME_FIELD_BYTES),
        };
        let input = cx.new(|cx| {
            TextInput::named(placeholder, aria, limit, cx)
                .with_text(&current)
                .with_all_selected()
        });
        let events =
            cx.subscribe_in(
                &input,
                window,
                |rail, _, event: &TextInputEvent, _, cx| match event {
                    TextInputEvent::Submitted => rail.commit_rename(true, cx),
                    TextInputEvent::Cancelled => rail.cancel_rename(cx),
                    TextInputEvent::Changed => rail.clear_rename_error(cx),
                },
            );
        let field_focus = input.read(cx).focus_handle(cx);
        let blur = cx.on_focus_out(&field_focus, window, |rail, _, window, cx| {
            // GPUI reports a focus-out when the window goes to the
            // background. The field keeps its focus then, and stays open
            // for when the user comes back.
            if window.is_window_active() {
                rail.commit_rename(false, cx);
            }
        });
        self.rename = Some(Rename {
            target,
            input,
            error: None,
            _subscriptions: vec![events, blur],
        });
        self.pending_focus = Some(field_focus);
        cx.notify();
    }

    /// Save the name typed. From Enter (`from_key`), a refused name keeps
    /// the field open with the reason; when the focus leaves, it is
    /// dropped and the reason shown in the panel.
    fn commit_rename(&mut self, from_key: bool, cx: &mut Context<'_, Self>) {
        let Some(rename) = self.rename.as_ref() else {
            return;
        };
        let text = rename.input.read(cx).text().to_owned();
        let target = rename.target;
        if target == RenameTarget::Collection {
            self.commit_collection_rename(text, from_key, cx);
            return;
        }
        let unchanged = match target {
            RenameTarget::Scene(scene) => self
                .snapshot
                .scene(scene)
                .is_some_and(|scene| scene.name == text),
            // An item without a name of its own shows its source's name;
            // keeping that text gives it no name of its own.
            RenameTarget::Item(scene, item) => self
                .snapshot
                .item(scene, item)
                .is_some_and(|found| model::item_name(&self.snapshot, found) == text),
            RenameTarget::Collection => true,
            RenameTarget::Text(scene, item) => {
                source_settings::item_text(&self.snapshot, scene, item)
                    .is_some_and(|now| now == unescape_text(&text))
            }
            // Told apart once it is read.
            RenameTarget::Page(..) => false,
        };
        let result = if unchanged {
            Ok(())
        } else {
            match target {
                RenameTarget::Scene(scene) => self.service().rename_scene(scene, &text),
                RenameTarget::Item(scene, item) => {
                    self.service().rename_item(scene, item, Some(&text))
                }
                RenameTarget::Collection => Ok(()),
                RenameTarget::Text(scene, item) => {
                    self.set_item_text(scene, item, unescape_text(&text))
                }
                RenameTarget::Page(scene, item, field) => {
                    self.set_page_field(scene, item, field, &text)
                }
            }
        };
        match result {
            Ok(()) => {
                self.rename = None;
                self.notice = None;
                if from_key {
                    self.pending_focus = Some(self.pane_focus());
                }
                self.sync(cx);
                cx.notify();
            }
            Err(error) if from_key => {
                let message: SharedString = describe(&error).into();
                if let Some(rename) = self.rename.as_mut() {
                    rename.error = Some(message);
                    rename
                        .input
                        .update(cx, |input, cx| input.set_state(FieldState::Invalid, cx));
                }
                cx.notify();
            }
            Err(error) => {
                self.rename = None;
                self.notice = Some((
                    target.pane(),
                    say_with(
                        match target {
                            RenameTarget::Text(..) => Key::RailTextNotChanged,
                            RenameTarget::Page(..) => Key::BrowserNotChanged,
                            _ => Key::RailNameNotChanged,
                        },
                        &[("reason", &describe(&error))],
                    )
                    .into(),
                ));
                cx.notify();
            }
        }
    }

    fn cancel_rename(&mut self, cx: &mut Context<'_, Self>) {
        if self.rename.take().is_some() {
            self.pending_focus = Some(self.pane_focus());
            cx.notify();
        }
    }

    fn clear_rename_error(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(rename) = self.rename.as_mut() {
            if rename.error.take().is_some() {
                rename
                    .input
                    .update(cx, |input, cx| input.set_state(FieldState::Normal, cx));
                cx.notify();
            }
        }
    }

    // ----- Removal -----

    fn ask_remove_scene(&mut self, scene: SceneId, cx: &mut Context<'_, Self>) {
        self.pane = Pane::Scenes;
        self.menu = None;
        self.rename = None;
        self.removal = Some(Removal::Scene(scene));
        self.pending_focus = Some(self.focus.keep.clone());
        cx.notify();
    }

    fn ask_remove_items(&mut self, cx: &mut Context<'_, Self>) {
        let Some(scene) = self.active else {
            return;
        };
        let items = self.selection.items().to_vec();
        if items.is_empty() {
            return;
        }
        self.pane = Pane::Sources;
        self.menu = None;
        self.rename = None;
        self.removal = Some(Removal::Items(scene, items));
        self.pending_focus = Some(self.focus.keep.clone());
        cx.notify();
    }

    fn keep(&mut self, cx: &mut Context<'_, Self>) {
        if self.removal.take().is_some() {
            self.pending_focus = Some(self.pane_focus());
            cx.notify();
        }
    }

    fn confirm_removal(&mut self, cx: &mut Context<'_, Self>) {
        let Some(removal) = self.removal.take() else {
            return;
        };
        self.pending_focus = Some(self.pane_focus());
        let result = match removal {
            Removal::Scene(scene) => self.service().remove_scene(scene),
            Removal::Items(scene, items) => self.service().remove_items(scene, &items),
            Removal::Collection(key) => {
                self.remove_collection(key, cx);
                return;
            }
        };
        self.apply(result, cx);
        cx.notify();
    }

    // ----- Menus -----

    fn open_menu(
        &mut self,
        kind: MenuKind,
        anchor: MenuAnchor,
        return_focus: FocusHandle,
        cx: &mut Context<'_, Self>,
    ) {
        // A right click opens a menu before GPUI tells that the name or
        // text field lost the focus: what was typed is saved here.
        self.commit_rename(false, cx);
        self.rename = None;
        self.removal = None;
        let highlighted = match anchor {
            MenuAnchor::Element => first_available(&self.menu_lines(kind)),
            MenuAnchor::Pointer(_) | MenuAnchor::Canvas(_) => None,
        };
        self.menu = Some(OpenMenu {
            kind,
            anchor,
            highlighted,
            return_focus,
        });
        self.menu_scroll = ScrollHandle::new();
        self.focus_from(anchor, self.focus.menu.clone());
        self.list_displays(kind, cx);
        self.refresh_targets_for(kind, cx);
        cx.notify();
    }

    /// A header button opens its menu, or closes it when it is open.
    fn toggle_header_menu(
        &mut self,
        kind: MenuKind,
        opener: FocusHandle,
        event: &ClickEvent,
        cx: &mut Context<'_, Self>,
    ) {
        let dismissed = self.dismissed.take();
        if let Some(position) = event.mouse_position() {
            // The press that closed the menu was on this button.
            let down = match event {
                ClickEvent::Mouse(click) => click.down.position,
                _ => position,
            };
            if dismissed == Some((kind, down)) {
                return;
            }
        }
        if self.menu.as_ref().is_some_and(|open| open.kind == kind) {
            self.close_menu(true, cx);
        } else {
            self.open_menu(kind, MenuAnchor::Element, opener, cx);
            if !event.is_keyboard() {
                // Opened by the pointer: nothing highlighted until hovered.
                if let Some(open) = self.menu.as_mut() {
                    open.highlighted = None;
                }
            }
        }
    }

    /// A right click on a scene row: select it and open its menu there.
    fn scene_context_menu(
        &mut self,
        scene: SceneId,
        position: Point<Pixels>,
        cx: &mut Context<'_, Self>,
    ) {
        if self.active != Some(scene) {
            // Showing another scene closes a field on this one's sources,
            // so what was typed there is saved first; why it was refused
            // stays to be read.
            let typed = self.rename.is_some();
            self.commit_rename(false, cx);
            let refused = self.notice.clone().filter(|_| typed);
            self.select_scene(scene, cx);
            if refused.is_some() {
                self.notice = refused;
            }
        }
        let opener = self.focus.scenes.clone();
        self.open_menu(
            MenuKind::Scene(scene),
            MenuAnchor::Pointer(position),
            opener,
            cx,
        );
    }

    /// A right click on an item row: select it unless it is already part
    /// of the selection, and open its menu there.
    fn item_context_menu(
        &mut self,
        item: SceneItemId,
        position: Point<Pixels>,
        cx: &mut Context<'_, Self>,
    ) {
        self.pane = Pane::Sources;
        if !self.selection.contains(item) {
            self.selection.select_only(item);
        }
        let opener = self.focus.sources.clone();
        self.open_menu(
            MenuKind::Item(item),
            MenuAnchor::Pointer(position),
            opener,
            cx,
        );
    }

    /// Run what the canvas's menu asked for, in the `window` the rail is
    /// drawn in now.
    pub(super) fn go_on(
        &mut self,
        GoesOnInRail(command): GoesOnInRail,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.run_command(command, window, cx);
    }

    /// Open the field of what `target` names in the shown scene, in the
    /// sources; nothing without a scene.
    fn type_in_scene(
        &mut self,
        target: impl FnOnce(SceneId) -> RenameTarget,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(scene) = self.active {
            self.pane = Pane::Sources;
            self.start_rename(target(scene), window, cx);
        }
    }

    /// Run a menu command, closing the menu first.
    fn run_command(&mut self, command: Command, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Command::ReadFormats(source) = command {
            // The menu stays open to show them.
            self.read_formats_again(source, cx);
            return;
        }
        if let Some(open) = self.menu.take() {
            let canvas = matches!(open.anchor, MenuAnchor::Canvas(_));
            if canvas && command.goes_on_in_the_rail() {
                cx.emit(GoesOnInRail(command));
                cx.notify();
                return;
            }
            self.focus_from(open.anchor, open.return_focus);
        }
        self.told = None;
        match command {
            Command::RenameScene(scene) => {
                self.pane = Pane::Scenes;
                self.start_rename(RenameTarget::Scene(scene), window, cx);
            }
            Command::DuplicateScene(scene) => self.duplicate_scene(scene, cx),
            Command::MoveScene(scene, up) => self.move_scene(scene, up, cx),
            Command::RemoveScene(scene) => self.ask_remove_scene(scene, cx),
            Command::Import => self.import(cx),
            Command::Export => self.export(cx),
            Command::Undo => self.undo(cx),
            Command::Redo => self.redo(cx),
            Command::AddSource(tag) => {
                self.pending_focus = Some(self.focus.sources.clone());
                if let Some(item) = self.add_source(tag, cx) {
                    self.ask_what_it_shows(item, tag, window, cx);
                }
            }
            Command::NestScene(scene) => {
                self.nest_scene(scene, cx);
                self.pending_focus = Some(self.focus.sources.clone());
            }
            Command::RenameItem(item) => {
                self.type_in_scene(|scene| RenameTarget::Item(scene, item), window, cx);
            }
            Command::DuplicateItem(item) => self.duplicate_item(item, cx),
            Command::CopyItems(item) => self.copy_items(item, cx),
            Command::PasteItems(scene) => self.paste_items(scene, cx),
            Command::CopyFilters(item) => self.copy_filters(item, cx),
            Command::PasteFilters(item) => self.paste_filters(item, cx),
            Command::SetVisible(item, visible) => self.set_visible(item, visible, cx),
            Command::SetLocked(item, locked) => self.set_locked(item, locked, cx),
            Command::Group => self.group(cx),
            Command::Ungroup(group) => self.ungroup(group, cx),
            Command::MoveItem(item, up) => self.move_item(item, up, cx),
            Command::RemoveItems => self.ask_remove_items(cx),
            Command::ChooseTarget(source, index) => self.choose_target(source, index, cx),
            Command::VideoMode(source, mode) => self.set_video_mode(source, mode, cx),
            // Read above, with the menu still open.
            Command::ReadFormats(_) => {}
            Command::SetCursor(source, cursor) => self.set_cursor(source, cursor, cx),
            Command::ChooseArea(source) => self.open_picker(source, cx),
            Command::ChooseImage(source) => self.choose_image(source, cx),
            Command::SetColor(source, rgba) => self.set_color(source, rgba, cx),
            Command::Text(source, edit) => self.edit_text(source, edit, cx),
            Command::ChooseSlides(source, folder) => self.choose_slides(source, folder, cx),
            Command::Slideshow(source, edit) => self.edit_slideshow(source, edit, cx),
            Command::ChooseVideoFile(source) => self.choose_video_file(source, cx),
            Command::VideoFile(source, edit) => self.edit_video_file(source, edit, cx),
            Command::AddPlaylistVideos(source) => self.add_playlist_videos(source, cx),
            Command::Playlist(source, edit) => self.edit_playlist(source, edit, cx),
            Command::ChooseAudioFile(source) => self.choose_audio_file(source, cx),
            Command::AudioFile(source, edit) => self.edit_audio_file(source, edit, cx),
            Command::ChatWidget(source, edit) => self.edit_chat_widget(source, edit, cx),
            Command::AlertWidget(source, edit) => self.edit_alert_widget(source, edit, cx),
            Command::TestAlert(source, tag) => self.test_alert(source, tag, cx),
            Command::SkipAlert(source) => self.skip_alert(source, cx),
            Command::ClearAlerts(source) => self.clear_alerts(source, cx),
            Command::EditText(item) => {
                self.type_in_scene(|scene| RenameTarget::Text(scene, item), window, cx);
            }
            Command::EditPageField(item, field) => {
                self.type_in_scene(|scene| RenameTarget::Page(scene, item, field), window, cx);
            }
            Command::ChoosePageFile(source) => self.choose_page_file(source, cx),
            Command::PageRate(source, fps) => self.set_page_rate(source, fps, cx),
            Command::ReloadPage(source) => self.reload_page(source),
            Command::TurnBrowserSources(on) => self.turn_browser_sources(on, cx),
            Command::Arrange(item, how) => self.arrange_item(item, how, cx),
            Command::ScaleFilter(item, filter) => self.set_scale_filter(item, filter, cx),
            Command::SwitchCollection(index) => self.switch_collection(index, cx),
            Command::NewCollection => self.new_collection(cx),
            Command::DuplicateCollection => self.duplicate_collection(cx),
            Command::RenameCollection => {
                self.pane = Pane::Scenes;
                self.start_rename(RenameTarget::Collection, window, cx);
            }
            Command::RemoveCollection(index) => self.ask_remove_collection(index, cx),
            Command::ImportCollection => self.import_collection(cx),
            Command::ShowSafeAreas(show) => self.safe_areas = show,
            Command::Reconnect(source) => self.reconnect_source(source, cx),
            Command::Project(display) => self.project(display, cx),
            Command::EditTransform => {
                window.dispatch_action(Box::new(super::transform::EditTransform), cx);
            }
        }
        cx.notify();
    }

    // ----- History -----

    fn undo(&mut self, cx: &mut Context<'_, Self>) {
        let result = self.service().undo();
        self.apply(result, cx);
    }

    fn redo(&mut self, cx: &mut Context<'_, Self>) {
        let result = self.service().redo();
        self.apply(result, cx);
    }

    // ----- Keyboard actions -----

    fn on_rename(&mut self, _: &RenameAction, window: &mut Window, cx: &mut Context<'_, Self>) {
        // Return renames on macOS, and it also presses the button that has
        // the focus. A binding runs before the button hears the key, so on
        // anything but the lists and the rail itself it is let through.
        let renames_with_return = gpui::Keystroke::parse("enter")
            .is_ok_and(|enter| is_part_shortcut(RENAME(), &enter, cx));
        if renames_with_return && !self.lists_have_focus(window) {
            cx.propagate();
            return;
        }
        match self.focused_pane(window, cx) {
            Pane::Scenes => {
                if let Some(scene) = self.active {
                    self.start_rename(RenameTarget::Scene(scene), window, cx);
                }
            }
            Pane::Sources => {
                if let (Some(scene), Some(item)) = (self.active, self.current_item()) {
                    self.start_rename(RenameTarget::Item(scene, item), window, cx);
                }
            }
        }
    }

    /// The item the keyboard is on: the cursor if selected, else the
    /// first selected item.
    fn current_item(&self) -> Option<SceneItemId> {
        self.selection
            .cursor()
            .filter(|cursor| self.selection.contains(*cursor))
            .or_else(|| self.selection.items().first().copied())
    }

    fn on_remove(&mut self, _: &Remove, window: &mut Window, cx: &mut Context<'_, Self>) {
        match self.focused_pane(window, cx) {
            Pane::Scenes => {
                if let Some(scene) = self.active {
                    self.ask_remove_scene(scene, cx);
                }
            }
            Pane::Sources => self.ask_remove_items(cx),
        }
    }

    fn on_duplicate(&mut self, _: &Duplicate, window: &mut Window, cx: &mut Context<'_, Self>) {
        match self.focused_pane(window, cx) {
            Pane::Scenes => {
                if let Some(scene) = self.active {
                    self.duplicate_scene(scene, cx);
                }
            }
            Pane::Sources => {
                if let Some(item) = self.current_item() {
                    self.duplicate_item(item, cx);
                }
            }
        }
    }

    fn on_open_menu(
        &mut self,
        _: &OpenMenuAction,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match self.focused_pane(window, cx) {
            Pane::Scenes => {
                if let Some(scene) = self.active {
                    let opener = self.focus.scenes.clone();
                    self.open_menu(MenuKind::Scene(scene), MenuAnchor::Element, opener, cx);
                }
            }
            Pane::Sources => {
                if let Some(item) = self.current_item() {
                    let opener = self.focus.sources.clone();
                    self.open_menu(MenuKind::Item(item), MenuAnchor::Element, opener, cx);
                }
            }
        }
    }

    fn on_move(&mut self, up: bool, window: &mut Window, cx: &mut Context<'_, Self>) {
        match self.focused_pane(window, cx) {
            Pane::Scenes => {
                if let Some(scene) = self.active {
                    self.move_scene(scene, up, cx);
                }
            }
            Pane::Sources => {
                if let Some(item) = self.current_item() {
                    self.move_item(item, up, cx);
                }
            }
        }
    }

    /// Escape: close the innermost thing open, else let Escape go on.
    fn on_cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<'_, Self>) {
        if self.menu.is_some() {
            self.close_menu(true, cx);
        } else if self.picker.is_some() {
            self.close_picker(cx);
        } else if self.rename.is_some() {
            self.cancel_rename(cx);
        } else if self.removal.is_some() {
            self.keep(cx);
        } else {
            cx.propagate();
        }
    }
}

impl Render for ScenesRail {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let _probe = crate::probe::enter(crate::probe::View::ScenesRail);
        #[cfg(debug_assertions)]
        self.apply_demo_start(window, cx);
        self.start_pending_collection_rename(window, cx);
        if let Some(focus) = self.pending_focus.take() {
            // Deferred: the field or menu taking it is drawn by this frame,
            // and Production's own claim on the focus runs before this.
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
        self.visible_focus = window
            .last_input_was_keyboard()
            .then(|| window.focused(cx))
            .flatten();

        self.measure_menu_room(window);
        let palette = cx.global::<Appearance>().settings.palette();
        let scenes = self.scenes_panel(&palette, window, cx);
        let sources = self.sources_panel(&palette, window, cx);
        let pointer_menu = self.pointer_menu(&palette, cx);
        let picker = self.picker_overlay();
        let rail = div().id("scenes-rail");
        Self::with_item_shortcuts(rail, cx)
            // The workspace sizes the rail (ADR-0041); it fills that size.
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .gap(px(spacing::M))
            .min_h(px(0.0))
            .track_focus(&self.focus.rail)
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(|rail, _: &Undo, _, cx| rail.undo(cx)))
            .on_action(cx.listener(|rail, _: &Redo, _, cx| rail.redo(cx)))
            .on_action(cx.listener(Self::on_rename))
            .on_action(cx.listener(Self::on_remove))
            .on_action(cx.listener(Self::on_duplicate))
            .on_action(cx.listener(Self::on_open_menu))
            .on_action(cx.listener(|rail, _: &MoveUp, window, cx| rail.on_move(true, window, cx)))
            .on_action(cx.listener(|rail, _: &MoveDown, window, cx| {
                rail.on_move(false, window, cx);
            }))
            .on_action(cx.listener(Self::on_cancel))
            // Keep Production from taking the focus back from the rail.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|rail, _, window, cx| {
                    if !window.default_prevented() {
                        rail.focus.rail.focus(window, cx);
                    }
                    cx.stop_propagation();
                }),
            )
            .child(scenes)
            .child(sources)
            .children(pointer_menu)
            .children(picker)
    }
}
