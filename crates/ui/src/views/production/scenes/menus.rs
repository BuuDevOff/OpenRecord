//! The menus of the scenes rail: what each one offers, and how it is
//! drawn and driven by pointer and keyboard.
//!
//! A row's context menu opens with a right click, Shift+F10 or the Menu
//! key; the header buttons open the others. Up and Down move through the
//! available entries, Home and End jump, Enter or Space runs one, Escape
//! closes the menu and gives the focus back.

use gpui::{
    anchored, deferred, div, point, prelude::*, Anchor, AnyElement, Context, Div, FocusHandle,
    KeyDownEvent, MouseButton, Pixels, Point, SharedString, Window,
};
use openrecord_application::services::scene::EditLabel;
use openrecord_domain::alert::AlertKindTag;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::{
    find, walk, ItemContent, ScaleFilter, Scene, SceneCollection, SceneItem,
};
use openrecord_domain::source::{SourceKindTag, VideoModeChoice};
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};

use super::browser_settings::PageField;
use super::keys;
use super::media_settings::{AudioFileEdit, PlaylistEdit};
use super::model::{self, can_group, group_to_ungroup, item_step, nest_choices, placed_sources};
use super::scale_filter::scale_filter_entry;
use super::slideshow_settings::SlideshowEdit;
use super::source_settings::{settings_lines, CaptureLists, TextEdit};
use super::video_file_settings::VideoFileEdit;
use super::widget_settings::{AlertWidgetEdit, ChatWidgetEdit};
use super::words::edit_words;
use super::{Pane, ScenesRail};
use crate::components::{
    floating_room, menu_caption, menu_item, menu_panel, menu_section, menu_separator, MenuItemLook,
};
use crate::locale::{say, say_with, Key};
use crate::theme::Palette;
use crate::tokens::px;
use crate::views::production::hotkeys::{part_keys, part_keys_of, NamedKeys, DUPLICATE};
use crate::views::production::selection::ItemOn;

/// Room kept between a menu and the window's edges.
const WINDOW_MARGIN: f32 = 8.0;

/// Tallest a menu is drawn: it fits the smallest main window (600 px) with
/// its margins, and scrolls past that, as a widget's settings can. In the
/// rail's own window (ADR-0315) it is no taller than that window either.
const MAX_MENU_HEIGHT: f32 = 560.0;
/// Gap between a menu and the row or button it opens from.
const OFFSET: f32 = 4.0;

/// Which menu is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MenuKind {
    /// The context menu of a scene.
    Scene(SceneId),
    /// The context menu of an item of a canvas.
    Item(ItemOn),
    /// What can be added to both canvases or to one of them.
    AddSource(CanvasTarget),
    /// More scene actions: import, export, undo, redo.
    SceneMore,
    /// The scene collections (ADR-0129).
    Collections,
    /// The menu of a canvas of the stage where no item is: its guides, undo
    /// and redo.
    Canvas(StudioCanvas),
}

/// Where a menu opens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum MenuAnchor {
    /// At the pointer, for a right click.
    Pointer(Point<Pixels>),
    /// At this point of the main window, from a canvas of the stage.
    Canvas(Point<Pixels>),
    /// Under the row or the button it belongs to.
    Element,
}

/// An open menu.
#[derive(Debug, Clone)]
pub(super) struct OpenMenu {
    pub(super) kind: MenuKind,
    pub(super) anchor: MenuAnchor,
    /// The entry the pointer or the keyboard is on, counted among entries.
    pub(super) highlighted: Option<usize>,
    /// Where the focus goes back when the menu closes from the keyboard.
    pub(super) return_focus: FocusHandle,
}

/// What an entry does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Command {
    RenameScene(SceneId),
    DuplicateScene(SceneId),
    MoveScene(SceneId, bool),
    RemoveScene(SceneId),
    /// Show a scene over all the others, or no more (ADR-0464).
    ShowOverAll(SceneId, bool),
    /// List the scenes that can be shown over all the others.
    AddLayer,
    Import,
    Export,
    Undo,
    Redo,
    AddSource(CanvasTarget, SourceKindTag),
    /// Place a source of the collection once more (ADR-0458).
    PlaceSource(CanvasTarget, SourceId),
    NestScene(CanvasTarget, SceneId),
    /// Show on this canvas too an item of the other one.
    PutHere(StudioCanvas, SceneItemId),
    /// Show an item, with the selection it is in, on the other canvas too.
    PutOnOther(ItemOn),
    /// Take what an item shows, with the selection it is in, off the other
    /// canvas.
    KeepHereOnly(ItemOn),
    RenameItem(ItemOn),
    DuplicateItem(ItemOn),
    /// Remember an item, with the selection it is in, for a paste.
    CopyItems(ItemOn),
    /// Place the items copied on this canvas of a scene.
    PasteItems(SceneId, StudioCanvas),
    /// Remember the filters of an item for a paste.
    CopyFilters(ItemOn),
    /// Give an item, with the selection it is in, the filters copied.
    PasteFilters(ItemOn),
    SetVisible(ItemOn, bool),
    SetLocked(ItemOn, bool),
    Group,
    Ungroup(ItemOn),
    MoveItem(ItemOn, bool),
    RemoveItems,
    /// Capture display, window or device number `usize` of the list
    /// shown.
    ChooseTarget(SourceId, usize),
    /// Run a video device source in this size and frame rate, or in
    /// Automatic for `None` (ADR-0164).
    VideoMode(SourceId, Option<VideoModeChoice>),
    /// Read the sizes and rates of a video device source's device again
    /// (ADR-0350).
    ReadFormats(SourceId),
    SetCursor(SourceId, bool),
    /// Open the display picker of a display source: its display in the
    /// arrangement and the area it keeps (ADR-0196).
    ChooseArea(SourceId),
    ChooseImage(SourceId),
    /// Set a setting of the plugin of a source, by its number, to one of its
    /// options: of a toggle, off then on; of a picture, choose one then none
    /// (ADR-0450).
    PluginSetting(SourceId, (usize, usize)),
    /// Ask the plugin of a source for one of its actions, by its number
    /// (ADR-0462).
    AskPlugin(SourceId, usize),
    SetColor(SourceId, u32),
    /// Change a setting of a text source (ADR-0139).
    Text(SourceId, TextEdit),
    /// Edit the text of the text source the item shows.
    EditText(ItemOn),
    /// Ask for a slideshow's images, or its folder when `true`
    /// (ADR-0165).
    ChooseSlides(SourceId, bool),
    /// Change a setting of a slideshow source (ADR-0165).
    Slideshow(SourceId, SlideshowEdit),
    /// Ask for the file of a video file source (ADR-0193).
    ChooseVideoFile(SourceId),
    /// Change a setting of a video file source (ADR-0193).
    VideoFile(SourceId, VideoFileEdit),
    /// Ask for videos to add to a media playlist (ADR-0274).
    AddPlaylistVideos(SourceId),
    /// Change a media playlist, or cue what it plays (ADR-0274).
    Playlist(SourceId, PlaylistEdit),
    /// Ask for the file of an audio file source (ADR-0274).
    ChooseAudioFile(SourceId),
    /// Change a setting of an audio file source (ADR-0274).
    AudioFile(SourceId, AudioFileEdit),
    /// Change a setting of a chat widget source (ADR-0232).
    ChatWidget(SourceId, ChatWidgetEdit),
    /// Change a setting of an alert widget source (ADR-0239).
    AlertWidget(SourceId, AlertWidgetEdit),
    /// Queue a test alert of this kind on an alert widget only
    /// (ADR-0239).
    TestAlert(SourceId, AlertKindTag),
    /// End the alert an alert widget shows.
    SkipAlert(SourceId),
    /// Forget the alerts an alert widget shows and keeps waiting.
    ClearAlerts(SourceId),
    /// Edit a setting of the browser source the item shows, in a field on
    /// its row (ADR-0313).
    EditPageField(ItemOn, PageField),
    /// Ask for the local page of a browser source.
    ChoosePageFile(SourceId),
    /// Take at most this many pictures of a browser source's page a second.
    PageRate(SourceId, u32),
    /// Load the page of a browser source again.
    ReloadPage(SourceId),
    /// Turn every browser source on or off.
    TurnBrowserSources(bool),
    Arrange(ItemOn, Arrangement),
    /// Sample an item's source with this filter at another size
    /// (ADR-0293).
    ScaleFilter(ItemOn, ScaleFilter),
    /// Fill what an item leaves empty of its canvas with its own picture,
    /// blurred, or no longer (ADR-0446).
    BlurredBackground(ItemOn, bool),
    /// Open the collection listed at `usize`.
    SwitchCollection(usize),
    NewCollection,
    DuplicateCollection,
    RenameCollection,
    /// Ask before removing the collection listed at `usize`.
    RemoveCollection(usize),
    ImportCollection,
    /// Show the safe areas on the canvases of the stage, or hide them.
    ShowSafeAreas(bool),
    /// Open a lost source again (ADR-0197).
    Reconnect(SourceId),
    /// Open the transform editor on the selection (ADR-0272).
    EditTransform,
    /// Open the source inspector on the item, for the settings of its plugin.
    InspectItem,
    /// Show the scene of the menu, or the Preview, fullscreen on display
    /// number `usize` of the list shown (ADR-0334).
    Project(usize),
}

impl Command {
    /// Whether the rail asks for more once the command runs: a field, a
    /// question or the display picker.
    pub(super) fn goes_on_in_the_rail(self) -> bool {
        matches!(
            self,
            Self::RenameItem(_)
                | Self::EditText(_)
                | Self::EditPageField(..)
                | Self::RemoveItems
                | Self::ChooseArea(_)
        )
    }
}

/// How the Transform section places an item on the canvas (ADR-0029).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Arrangement {
    /// As large as fits, keeping its aspect ratio, centred.
    Fit,
    /// Over the whole canvas, keeping its aspect ratio, centred: what
    /// passes the edges is not seen.
    Fill,
    /// Exactly the canvas's size.
    Stretch,
    /// Its box centred, its size kept.
    Center,
    /// At the origin, unscaled, unrotated, uncropped.
    Reset,
}

/// One entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct MenuEntry {
    pub(super) label: String,
    /// Its keys on this platform, if it has any.
    pub(super) keys: &'static [&'static str],
    /// A word where keys go, such as "In use".
    pub(super) hint: Option<&'static str>,
    /// Why it is unavailable.
    pub(super) disabled: Option<String>,
    pub(super) command: Command,
}

/// One line of a menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum MenuLine {
    Entry(MenuEntry),
    Separator,
    Section(&'static str),
    Caption(String),
}

pub(super) fn entry(
    label: impl Into<String>,
    keys: &'static [&'static str],
    command: Command,
) -> MenuLine {
    entry_unless(label, keys, command, None)
}

pub(super) fn entry_unless(
    label: impl Into<String>,
    keys: &'static [&'static str],
    command: Command,
    blocked: Option<String>,
) -> MenuLine {
    MenuLine::Entry(MenuEntry {
        label: label.into(),
        keys,
        hint: None,
        disabled: blocked,
        command,
    })
}

/// The name of `canvas`.
pub(in crate::views::production) fn canvas_name(canvas: StudioCanvas) -> &'static str {
    say(match canvas {
        StudioCanvas::Pc => Key::SelectionPc,
        StudioCanvas::Mobile => Key::SelectionMobile,
    })
}

/// `name`, and the canvas it is on.
pub(in crate::views::production) fn on_canvas(name: &str, canvas: StudioCanvas) -> String {
    say_with(
        Key::RailNameOn,
        &[("name", name), ("canvas", canvas_name(canvas))],
    )
}

/// What the button that adds to `target` says to a screen reader, and the
/// title of its menu.
pub(super) fn add_label(target: CanvasTarget) -> String {
    match target {
        CanvasTarget::Both => say(Key::RailAddOnBoth).to_owned(),
        CanvasTarget::One(canvas) => {
            say_with(Key::RailAddOnOne, &[("canvas", canvas_name(canvas))])
        }
    }
}

/// `line` with `hint` shown where keys go, if it is an entry.
pub(super) fn hinted(line: MenuLine, hint: Option<&'static str>) -> MenuLine {
    match line {
        MenuLine::Entry(entry) => MenuLine::Entry(MenuEntry { hint, ..entry }),
        other => other,
    }
}

/// The context menu of `scene`.
pub(super) fn scene_menu(collection: &SceneCollection, scene: SceneId) -> Vec<MenuLine> {
    let over = collection.layer(scene).is_some();
    let index = collection.scene_index(scene).unwrap_or(0);
    let len = collection.scenes().len();
    let up = model::scene_step_index(index, len, true);
    let down = model::scene_step_index(index, len, false);
    vec![
        entry(
            say(Key::RailRename),
            keys::RENAME_KEYS,
            Command::RenameScene(scene),
        ),
        entry(
            say(Key::RailDuplicate),
            keys::DUPLICATE_KEYS,
            Command::DuplicateScene(scene),
        ),
        entry_unless(
            say(Key::RailMoveUp),
            keys::MOVE_UP_KEYS,
            Command::MoveScene(scene, true),
            up.is_none().then(|| say(Key::RailAlreadyFirst).to_owned()),
        ),
        entry_unless(
            say(Key::RailMoveDown),
            keys::MOVE_DOWN_KEYS,
            Command::MoveScene(scene, false),
            down.is_none().then(|| say(Key::RailAlreadyLast).to_owned()),
        ),
        MenuLine::Separator,
        entry(
            say(if over {
                Key::LayersRemove
            } else {
                Key::LayersShowOverAll
            }),
            &[],
            Command::ShowOverAll(scene, !over),
        ),
        MenuLine::Separator,
        entry(
            say(Key::RailRemoveAsk),
            keys::REMOVE_KEYS,
            Command::RemoveScene(scene),
        ),
    ]
}

/// The context menu of `item` of `scene`, with `selection` selected on its
/// canvas: its source's settings first, with `lists` for a display or
/// window source. With a list for each canvas, `on_both` tells whether the
/// other one shows it too.
pub(super) fn item_menu(
    collection: &SceneCollection,
    scene: &Scene,
    item: ItemOn,
    on_both: Option<bool>,
    selection: &[SceneItemId],
    lists: &CaptureLists,
) -> Vec<MenuLine> {
    let Some(found) = find(scene.items_on(item.canvas), item.id) else {
        return Vec::new();
    };
    let mut lines = settings_lines(collection, item.canvas, found, lists);
    lines.extend([
        entry(
            say(Key::RailRename),
            keys::RENAME_KEYS,
            Command::RenameItem(item),
        ),
        entry(
            // The copy of a source is the same source, opened once.
            say(match found.content {
                ItemContent::Source(_) => Key::RailDuplicateInstance,
                ItemContent::Scene(_) | ItemContent::Group(_) => Key::RailDuplicate,
            }),
            keys::DUPLICATE_KEYS,
            Command::DuplicateItem(item),
        ),
        entry(
            if found.visible {
                say(Key::RailHide)
            } else {
                say(Key::RailShow)
            },
            keys::VISIBILITY_KEYS,
            Command::SetVisible(item, !found.visible),
        ),
        entry(
            if found.locked {
                say(Key::RailUnlock)
            } else {
                say(Key::RailLock)
            },
            keys::LOCK_KEYS,
            Command::SetLocked(item, !found.locked),
        ),
    ]);
    lines.push(MenuLine::Separator);
    lines.extend(transform_section(item, found));
    lines.extend(scale_filter_entry(item, found));
    lines.push(MenuLine::Separator);
    if group_to_ungroup(scene, &[item.id]).is_some() {
        lines.push(entry(say(Key::RailUngroup), &[], Command::Ungroup(item)));
    } else {
        let blocked = if can_group(scene, selection) {
            None
        } else {
            Some(say(Key::RailSelectOutsideGroups).to_owned())
        };
        let label = if selection.len() > 1 {
            say_with(
                Key::RailGroupItems,
                &[("count", &selection.len().to_string())],
            )
        } else {
            say(Key::RailGroup).to_owned()
        };
        lines.push(entry_unless(label, &[], Command::Group, blocked));
    }
    lines.extend([
        entry_unless(
            say(Key::RailMoveUp),
            keys::MOVE_UP_KEYS,
            Command::MoveItem(item, true),
            item_step(scene, item.id, true)
                .is_none()
                .then(|| say(Key::RailAlreadyInFront).to_owned()),
        ),
        entry_unless(
            say(Key::RailMoveDown),
            keys::MOVE_DOWN_KEYS,
            Command::MoveItem(item, false),
            item_step(scene, item.id, false)
                .is_none()
                .then(|| say(Key::RailAlreadyAtTheBack).to_owned()),
        ),
        MenuLine::Separator,
    ]);
    lines.extend(canvas_lines(item, on_both, selection));
    lines
}

/// The last lines of the menu of `item`: put on the other canvas or kept
/// on this one alone, when each has a list, and removed.
fn canvas_lines(item: ItemOn, on_both: Option<bool>, selection: &[SceneItemId]) -> Vec<MenuLine> {
    let count = selection.len().to_string();
    let several = selection.len() > 1;
    let Some(on_both) = on_both else {
        let label = if several {
            say_with(Key::RailRemoveItems, &[("count", &count)])
        } else {
            say(Key::RailRemoveAsk).to_owned()
        };
        return vec![entry(label, keys::REMOVE_KEYS, Command::RemoveItems)];
    };
    let here = canvas_name(item.canvas);
    let place = if on_both {
        entry(
            say_with(Key::RailKeepOn, &[("canvas", here)]),
            &[],
            Command::KeepHereOnly(item),
        )
    } else {
        let there = canvas_name(item.canvas.other());
        entry(
            say_with(Key::RailPutOn, &[("canvas", there)]),
            &[],
            Command::PutOnOther(item),
        )
    };
    let remove = if several {
        say_with(
            Key::RailRemoveItemsFrom,
            &[("count", &count), ("canvas", here)],
        )
    } else {
        say_with(Key::RailRemoveFrom, &[("canvas", here)])
    };
    vec![
        place,
        entry(remove, keys::REMOVE_KEYS, Command::RemoveItems),
    ]
}

/// The Transform section of the item menu of `item`, which is `found`:
/// the transform editor, which works on the PC canvas, then Fit, Fill,
/// Stretch, Center and Reset (ADR-0029, ADR-0272), and the blurred
/// background of a source (ADR-0446).
fn transform_section(item: ItemOn, found: &SceneItem) -> Vec<MenuLine> {
    let mut lines = vec![MenuLine::Section(say(Key::RailTransform))];
    lines.push(entry(
        say(Key::RailEditTransform),
        super::super::transform::EDIT_KEYS,
        Command::EditTransform,
    ));
    let arrange = |label, keys, how| {
        let locked = found.locked.then(|| say(Key::RailUnlockFirst).to_owned());
        entry_unless(say(label), keys, Command::Arrange(item, how), locked)
    };
    // Groups cannot have bounds.
    if !matches!(found.content, ItemContent::Group(_)) {
        lines.extend([
            arrange(Key::RailFit, keys::FIT_KEYS, Arrangement::Fit),
            arrange(Key::RailFill, &[], Arrangement::Fill),
            arrange(Key::RailStretch, &[], Arrangement::Stretch),
        ]);
    }
    if matches!(found.content, ItemContent::Source(_)) {
        let blurred = found.blurred_background;
        lines.push(hinted(
            entry(
                say(Key::RailBlurredBackground),
                &[],
                Command::BlurredBackground(item, !blurred),
            ),
            Some(say(if blurred {
                Key::RailBackgroundOn
            } else {
                Key::RailBackgroundOff
            })),
        ));
    }
    lines.extend([
        arrange(Key::RailCenter, &[], Arrangement::Center),
        arrange(
            Key::RailResetTransform,
            keys::RESET_TRANSFORM_KEYS,
            Arrangement::Reset,
        ),
    ]);
    lines
}

/// What can be added to `target` in `host`: the kinds of source, then the
/// other scenes, then the sources the collection has already, to place once
/// more (ADR-0458), then a note on what a source does today.
pub(super) fn add_source_menu(
    collection: &SceneCollection,
    host: SceneId,
    target: CanvasTarget,
) -> Vec<MenuLine> {
    let mut lines = vec![MenuLine::Section(say(Key::RailSource))];
    lines.extend(SourceKindTag::ALL.iter().map(|tag| {
        entry(
            model::kind_label(*tag),
            &[],
            Command::AddSource(target, *tag),
        )
    }));
    let choices = nest_choices(collection, host);
    if !choices.is_empty() {
        lines.push(MenuLine::Section(say(Key::RailScene)));
        lines.extend(choices.into_iter().map(|choice| {
            entry_unless(
                choice.name,
                &[],
                Command::NestScene(target, choice.scene),
                choice.blocked.map(str::to_owned),
            )
        }));
    }
    let sources = placed_sources(collection);
    if !sources.is_empty() {
        lines.push(MenuLine::Section(say(Key::RailInCollection)));
        lines.extend(sources.into_iter().map(|placed| {
            let place = Command::PlaceSource(target, placed.source);
            entry(placed.label, &[], place)
        }));
    }
    lines.push(MenuLine::Separator);
    lines.push(MenuLine::Caption(say(Key::RailShowInPreview).into()));
    lines
}

/// The items of `scene` that only the other canvas shows, to put on `canvas`
/// too, front-most first: each instance of a source is one.
fn already_there(
    collection: &SceneCollection,
    scene: &Scene,
    canvas: StudioCanvas,
) -> Vec<MenuLine> {
    let mut found: Vec<&SceneItem> = Vec::new();
    for item in walk(scene.items_on(canvas.other())) {
        if !item.is_group() && !scene.is_shown_on(canvas, item) {
            found.push(item);
        }
    }
    if found.is_empty() {
        return Vec::new();
    }
    let title = match canvas.other() {
        StudioCanvas::Pc => Key::RailAlreadyOnPc,
        StudioCanvas::Mobile => Key::RailAlreadyOnMobile,
    };
    let mut lines = vec![MenuLine::Section(say(title))];
    lines.extend(found.into_iter().rev().map(|item| {
        entry(
            model::item_name(collection, item),
            &[],
            Command::PutHere(canvas, item.id),
        )
    }));
    lines
}

/// Import, export, undo and redo. `import` and `export` carry why they
/// are unavailable, if they are.
pub(super) fn more_menu(
    undo: Option<EditLabel>,
    redo: Option<EditLabel>,
    import: Option<String>,
    export: Option<String>,
) -> Vec<MenuLine> {
    let mut lines = vec![
        entry_unless(say(Key::RailImport), &[], Command::Import, import),
        entry_unless(say(Key::RailExport), &[], Command::Export, export),
        MenuLine::Separator,
    ];
    lines.extend(history(undo, redo));
    lines
}

/// The menu of a canvas where no item is: the safe areas, shown
/// when `safe_areas`, then undo and redo.
pub(super) fn canvas_menu(
    safe_areas: bool,
    undo: Option<EditLabel>,
    redo: Option<EditLabel>,
) -> Vec<MenuLine> {
    let safe = if safe_areas {
        entry(
            say(Key::RailHideSafeAreas),
            &[],
            Command::ShowSafeAreas(false),
        )
    } else {
        entry(
            say(Key::RailShowSafeAreas),
            &[],
            Command::ShowSafeAreas(true),
        )
    };
    let mut lines = vec![safe, MenuLine::Separator];
    lines.extend(history(undo, redo));
    lines
}

/// Undo and redo, named after what they would undo and redo.
fn history(undo: Option<EditLabel>, redo: Option<EditLabel>) -> [MenuLine; 2] {
    let named = |alone: Key, with: Key, label: Option<EditLabel>| {
        label.map_or_else(
            || say(alone).to_owned(),
            |label| say_with(with, &[("edit", edit_words(label))]),
        )
    };
    [
        entry_unless(
            named(Key::RailUndo, Key::RailUndoEdit, undo),
            keys::UNDO_KEYS,
            Command::Undo,
            undo.is_none()
                .then(|| say(Key::RailNothingToUndo).to_owned()),
        ),
        entry_unless(
            named(Key::RailRedo, Key::RailRedoEdit, redo),
            keys::REDO_KEYS,
            Command::Redo,
            redo.is_none()
                .then(|| say(Key::RailNothingToRedo).to_owned()),
        ),
    ]
}

/// The keys `entry` names, as the user has them now (ADR-0345). Duplicate
/// has none on Windows until the user gives it some.
fn named_keys(entry: &MenuEntry, cx: &gpui::App) -> Option<NamedKeys> {
    match entry.command {
        Command::DuplicateScene(_) | Command::DuplicateItem(_) => part_keys_of(DUPLICATE(), cx),
        _ => part_keys(entry.keys, cx),
    }
}

/// The available entries of `lines`, by entry index.
fn available(lines: &[MenuLine]) -> Vec<usize> {
    lines
        .iter()
        .filter_map(|line| match line {
            MenuLine::Entry(entry) => Some(entry.disabled.is_none()),
            _ => None,
        })
        .enumerate()
        .filter_map(|(index, available)| available.then_some(index))
        .collect()
}

/// The entry a key moves the highlight to.
pub(super) fn highlight_step(
    lines: &[MenuLine],
    current: Option<usize>,
    key: &str,
) -> Option<usize> {
    model::step(&available(lines), current, key)
}

/// The first available entry, for a menu opened from the keyboard.
pub(super) fn first_available(lines: &[MenuLine]) -> Option<usize> {
    available(lines).first().copied()
}

/// The line of entry `index`, counting the separators and the titles: its
/// place among what the menu scrolls.
fn line_of(lines: &[MenuLine], index: usize) -> Option<usize> {
    lines
        .iter()
        .enumerate()
        .filter(|(_, line)| matches!(line, MenuLine::Entry(_)))
        .map(|(place, _)| place)
        .nth(index)
}

/// The entry at entry index `index`.
pub(super) fn entry_at(lines: &[MenuLine], index: usize) -> Option<&MenuEntry> {
    lines
        .iter()
        .filter_map(|line| match line {
            MenuLine::Entry(entry) => Some(entry),
            _ => None,
        })
        .nth(index)
}

impl ScenesRail {
    /// The lines of the open menu, from the current state.
    pub(super) fn menu_lines(&self, kind: MenuKind) -> Vec<MenuLine> {
        match kind {
            MenuKind::Scene(scene) => {
                let mut lines = scene_menu(&self.snapshot, scene);
                lines.extend(self.paste_line(scene, StudioCanvas::Pc));
                lines.extend(self.projector_lines());
                lines
            }
            MenuKind::Item(item) => self.scene_on(item.canvas).map_or_default(|scene| {
                let mut lines = Vec::new();
                if let (true, Some(found)) = (self.has_two_lists(), self.item_on(item)) {
                    let name = model::item_name(&self.snapshot, found);
                    lines.push(MenuLine::Caption(on_canvas(&name, item.canvas)));
                }
                lines.extend(self.status_lines(item));
                lines.extend(self.page_lines(item));
                lines.extend(self.playing_lines(item));
                lines.extend(self.sound_lines(item));
                lines.extend(item_menu(
                    &self.snapshot,
                    scene,
                    item,
                    self.has_two_lists().then(|| self.is_on_both(item)),
                    self.selected_on(item.canvas),
                    &self.captures,
                ));
                lines.extend(self.copy_lines(item));
                lines
            }),
            MenuKind::AddSource(target) => self.add_lines(target),
            MenuKind::SceneMore => {
                let files = &self.scenes.files;
                let unavailable = files.unavailable_reason();
                let export = unavailable.clone().or_else(|| {
                    self.snapshot
                        .scenes()
                        .is_empty()
                        .then(|| say(Key::CollectionNoScenes).to_owned())
                });
                let no_scene = self.snapshot.scenes().is_empty();
                let mut lines = vec![
                    entry_unless(
                        say(Key::LayersAddName),
                        &[],
                        Command::AddLayer,
                        no_scene.then(|| say(Key::CollectionNoScenes).to_owned()),
                    ),
                    MenuLine::Separator,
                ];
                lines.extend(more_menu(self.undo, self.redo, unavailable, export));
                lines
            }
            MenuKind::Collections => self.collection_lines(),
            MenuKind::Canvas(_) => {
                let mut lines = canvas_menu(self.safe_areas, self.undo, self.redo);
                lines.extend(self.projector_lines());
                lines
            }
        }
    }

    /// What the button that adds to `target` offers: for one canvas what
    /// only the other one shows first, then what was copied.
    fn add_lines(&self, target: CanvasTarget) -> Vec<MenuLine> {
        let Some((host, _)) = self.host_of(target) else {
            return Vec::new();
        };
        let mut lines = Vec::new();
        if self.has_two_lists() {
            lines.push(MenuLine::Caption(add_label(target)));
            if let CanvasTarget::One(canvas) = target {
                let scene = self.snapshot.scene(host);
                lines.extend(
                    scene.map_or_default(|scene| already_there(&self.snapshot, scene, canvas)),
                );
                lines.extend(self.paste_line(host, canvas));
            }
        } else {
            lines.extend(self.paste_line(host, StudioCanvas::Pc));
        }
        lines.extend(add_source_menu(&self.snapshot, host, target));
        lines
    }

    /// Whether the canvases of the stage show their safe areas.
    pub fn safe_areas(&self) -> bool {
        self.safe_areas
    }

    /// Whether a menu is open.
    #[cfg(test)]
    pub fn menu_open(&self) -> bool {
        self.menu.is_some()
    }

    /// A right click on `canvas` at `position` in the window, or its menu
    /// keys: the menu of its `item`, selecting it unless it is already part of
    /// the selection, or the canvas's own menu where no item is. The
    /// focus goes back to `return_focus` when the menu closes from the
    /// keyboard.
    pub fn context_menu_from_canvas(
        &mut self,
        canvas: StudioCanvas,
        item: Option<SceneItemId>,
        position: Point<Pixels>,
        return_focus: FocusHandle,
        cx: &mut Context<'_, Self>,
    ) {
        let kind = match item {
            Some(item) => {
                let item = ItemOn::new(canvas, item);
                self.pane = Pane::Sources;
                if !self.selection.contains(item) {
                    self.selection.select_only(item);
                }
                MenuKind::Item(item)
            }
            None => MenuKind::Canvas(canvas),
        };
        self.open_menu(kind, MenuAnchor::Canvas(position), return_focus, cx);
    }

    /// The open menu of `kind` anchored to its element, ready to place
    /// under that element; `None` when another menu or none is open.
    pub(super) fn element_menu(
        &self,
        kind: MenuKind,
        corner: Anchor,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let open = self.menu.as_ref()?;
        if open.kind != kind || open.anchor != MenuAnchor::Element {
            return None;
        }
        let panel = self.menu_panel(open, palette, cx);
        let at = div().absolute().top(gpui::relative(1.0));
        let at = if corner == Anchor::TopRight {
            at.right_0()
        } else {
            at.left_0()
        };
        Some(
            at.child(
                deferred(
                    anchored()
                        .anchor(corner)
                        .offset(point(px(0.0), px(OFFSET)))
                        .snap_to_window_with_margin(px(WINDOW_MARGIN))
                        .child(panel),
                )
                .with_priority(1),
            ),
        )
    }

    /// The open menu when it opened at the pointer.
    pub(super) fn pointer_menu(
        &self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<AnyElement> {
        let open = self.menu.as_ref()?;
        let MenuAnchor::Pointer(position) = open.anchor else {
            return None;
        };
        Some(self.menu_at(open, position, palette, cx))
    }

    /// Note the room a menu has in `window`, where it is drawn next.
    pub(super) fn measure_menu_room(&mut self, window: &Window) {
        self.menu_room = floating_room(window, WINDOW_MARGIN).height;
    }

    fn menu_at(
        &self,
        open: &OpenMenu,
        position: Point<Pixels>,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let panel = self.menu_panel(open, palette, cx);
        deferred(
            anchored()
                .position(position)
                .snap_to_window_with_margin(px(WINDOW_MARGIN))
                .child(panel),
        )
        .with_priority(1)
        .into_any_element()
    }

    /// The menu opened from a canvas of the stage. The Production view draws it,
    /// over the canvas: the rail may be folded, or in a window of its own
    /// (ADR-0315). The focus the menu asks for moves in `window`.
    pub(in crate::views::production) fn canvas_menu(
        &mut self,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<AnyElement> {
        if let Some(focus) = self.canvas_focus.take() {
            // Deferred, as in the rail: the menu is drawn by this frame.
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
        self.measure_menu_room(window);
        let open = self.menu.as_ref()?;
        let MenuAnchor::Canvas(position) = open.anchor else {
            return None;
        };
        let menu = self.menu_at(open, position, palette, cx);
        Some(
            div()
                // The rail's keys, Escape first, before the tab's.
                .key_context(keys::KEY_CONTEXT)
                .on_action(cx.listener(Self::on_cancel))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(menu)
                .into_any_element(),
        )
    }

    fn menu_panel(
        &self,
        open: &OpenMenu,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement {
        let kind = open.kind;
        let label: SharedString = match kind {
            MenuKind::Scene(_) => say(Key::RailSceneActions).into(),
            MenuKind::Item(item) if self.has_two_lists() => {
                on_canvas(say(Key::RailSourceActions), item.canvas).into()
            }
            MenuKind::Item(_) => say(Key::RailSourceActions).into(),
            MenuKind::AddSource(target) if self.has_two_lists() => add_label(target).into(),
            MenuKind::AddSource(_) => say(Key::RailAddToScene).into(),
            MenuKind::SceneMore => say(Key::RailMoreActions).into(),
            MenuKind::Collections => say(Key::RailCollections).into(),
            MenuKind::Canvas(_) => say(Key::RailCanvasActions).into(),
        };
        let lines = self.menu_lines(kind);
        let mut panel = menu_panel("scene-rail-menu", label, palette)
            .debug_selector(|| "scene-rail-menu".to_owned())
            .max_h(px(MAX_MENU_HEIGHT).min(self.menu_room))
            .overflow_y_scroll()
            .track_scroll(&self.menu_scroll)
            .track_focus(&self.focus.menu)
            .key_context(keys::MENU_CONTEXT)
            .on_key_down(cx.listener(Self::on_menu_key))
            .on_mouse_down_out(
                cx.listener(move |rail, event: &gpui::MouseDownEvent, _, cx| {
                    rail.dismiss_menu(kind, event.position, cx);
                }),
            );
        let mut index = 0;
        for line in lines {
            panel = match line {
                MenuLine::Entry(entry) => {
                    let named = named_keys(&entry, cx);
                    let look = MenuItemLook {
                        label: entry.label.clone().into(),
                        shortcut: named
                            .as_ref()
                            .map(|keys| keys.label.clone().into())
                            .or_else(|| entry.hint.map(Into::into)),
                        disabled: entry.disabled.clone().map(Into::into),
                        highlighted: open.highlighted == Some(index),
                    };
                    let mut item = menu_item(("scene-rail-menu-item", index), &look, palette);
                    #[cfg(test)]
                    {
                        let selector = format!("scene-rail-menu-item-{index}");
                        item = item.debug_selector(move || selector.clone());
                    }
                    if let Some(keys) = named {
                        item = item.aria_keyshortcuts(keys.aria);
                    }
                    if entry.disabled.is_none() {
                        let command = entry.command;
                        let hovered = index;
                        item = item
                            .on_hover(cx.listener(move |rail, hovering: &bool, _, cx| {
                                rail.hover_menu_entry(hovered, *hovering, cx);
                            }))
                            .on_click(cx.listener(move |rail, _, window, cx| {
                                rail.run_command(command, window, cx);
                            }));
                    }
                    index += 1;
                    panel.child(item)
                }
                MenuLine::Separator => panel.child(menu_separator(palette)),
                MenuLine::Section(title) => panel.child(menu_section(title, palette)),
                MenuLine::Caption(text) => panel.child(menu_caption(text, palette)),
            };
        }
        panel
    }

    fn hover_menu_entry(&mut self, index: usize, hovering: bool, cx: &mut Context<'_, Self>) {
        let Some(open) = self.menu.as_mut() else {
            return;
        };
        let next = if hovering {
            Some(index)
        } else if open.highlighted == Some(index) {
            None
        } else {
            return;
        };
        if open.highlighted != next {
            open.highlighted = next;
            cx.notify();
        }
    }

    fn on_menu_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut gpui::Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(open) = self.menu.as_ref() else {
            return;
        };
        let keystroke = &event.keystroke;
        if keystroke.modifiers.modified() && keystroke.key != "tab" {
            return;
        }
        let lines = self.menu_lines(open.kind);
        match keystroke.key.as_str() {
            "up" | "down" | "home" | "end" => {
                cx.stop_propagation();
                let next = highlight_step(&lines, open.highlighted, &keystroke.key);
                if let Some(line) = next.and_then(|index| line_of(&lines, index)) {
                    self.menu_scroll.scroll_to_item(line);
                }
                if let Some(open) = self.menu.as_mut() {
                    if next.is_some() && open.highlighted != next {
                        open.highlighted = next;
                        cx.notify();
                    }
                }
            }
            "enter" | "space" => {
                cx.stop_propagation();
                let command = open
                    .highlighted
                    .and_then(|index| entry_at(&lines, index))
                    .filter(|entry| entry.disabled.is_none())
                    .map(|entry| entry.command);
                if let Some(command) = command {
                    self.run_command(command, window, cx);
                }
            }
            "tab" => {
                // Tab leaves the menu as Escape does, back to its opener.
                cx.stop_propagation();
                self.close_menu(true, cx);
            }
            _ => {}
        }
    }

    /// A press outside the open menu closes it, and remembers where, so
    /// the press on the button that opened it does not open it again.
    fn dismiss_menu(
        &mut self,
        kind: MenuKind,
        position: Point<Pixels>,
        cx: &mut Context<'_, Self>,
    ) {
        if self.menu.as_ref().is_some_and(|open| open.kind == kind) {
            self.menu = None;
            self.dismissed = Some((kind, position));
            cx.notify();
        }
    }

    /// Move the focus to `focus` in the window the menu at `anchor` is in.
    pub(super) fn focus_from(&mut self, anchor: MenuAnchor, focus: FocusHandle) {
        match anchor {
            MenuAnchor::Canvas(_) => self.canvas_focus = Some(focus),
            MenuAnchor::Element | MenuAnchor::Pointer(_) => self.pending_focus = Some(focus),
        }
    }

    /// Close the menu; give the focus back to its opener when `refocus`.
    pub(super) fn close_menu(&mut self, refocus: bool, cx: &mut Context<'_, Self>) {
        if let Some(open) = self.menu.take() {
            if refocus {
                self.focus_from(open.anchor, open.return_focus);
            }
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::services::scene::SceneService;

    use super::*;

    fn entries(lines: &[MenuLine]) -> Vec<(String, bool)> {
        lines
            .iter()
            .filter_map(|line| match line {
                MenuLine::Entry(entry) => Some((entry.label.clone(), entry.disabled.is_none())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_first_scene_cannot_move_up() {
        let service = SceneService::in_memory();
        let first = service.add_scene(Some("A")).unwrap();
        service.add_scene(Some("B")).unwrap();
        let lines = scene_menu(&service.snapshot(), first);
        let entries = entries(&lines);
        assert!(entries.contains(&("Move up".to_owned(), false)));
        assert!(entries.contains(&("Move down".to_owned(), true)));
        assert_eq!(first_available(&lines), Some(0));
    }

    #[test]
    fn the_item_menu_offers_group_or_ungroup() {
        let service = SceneService::in_memory();
        let scene = service.add_scene(Some("Main")).unwrap();
        let add = |name| {
            service
                .add_source(scene, SourceKindTag::Text.default_kind(), Some(name))
                .unwrap()
                .1
        };
        let (a, b) = (add("A"), add("B"));
        let snapshot = service.snapshot();
        let main = snapshot.scene(scene).unwrap();
        let displays = CaptureLists::default();
        let lines = item_menu(&snapshot, main, ItemOn::pc(a), None, &[a, b], &displays);
        assert!(entries(&lines).contains(&("Group 2 items".to_owned(), true)));
        assert!(entries(&lines).contains(&("Remove 2 items…".to_owned(), true)));

        let group = service.group_items(scene, &[a, b]).unwrap();
        let snapshot = service.snapshot();
        let main = snapshot.scene(scene).unwrap();
        let lines = item_menu(
            &snapshot,
            main,
            ItemOn::pc(group),
            None,
            &[group],
            &displays,
        );
        assert!(entries(&lines).contains(&("Ungroup".to_owned(), true)));
        assert!(!entries(&lines)
            .iter()
            .any(|(label, _)| label == "Fit to canvas" || label == "Stretch to canvas"));
        assert!(entries(&lines).contains(&("Center".to_owned(), true)));
        assert!(entries(&lines).contains(&("Reset transform".to_owned(), true)));
        let lines = item_menu(&snapshot, main, ItemOn::pc(a), None, &[a], &displays);
        assert!(entries(&lines).contains(&("Group".to_owned(), false)));
        assert!(entries(&lines).contains(&("Fit to canvas".to_owned(), true)));
        assert!(entries(&lines).contains(&("Stretch to canvas".to_owned(), true)));

        service.set_item_locked(scene, a, true).unwrap();
        let snapshot = service.snapshot();
        let main = snapshot.scene(scene).unwrap();
        let lines = item_menu(&snapshot, main, ItemOn::pc(a), None, &[a], &displays);
        assert!(entries(&lines).contains(&("Center".to_owned(), false)));
    }

    /// The keys an entry lists, by label.
    fn keys_of<'a>(lines: &'a [MenuLine], label: &str) -> &'a [&'static str] {
        lines
            .iter()
            .find_map(|line| match line {
                MenuLine::Entry(entry) if entry.label == label => Some(entry.keys),
                _ => None,
            })
            .unwrap_or_else(|| panic!("an entry {label}"))
    }

    #[test]
    fn the_item_menu_offers_every_source_action_with_its_keys() {
        let service = SceneService::in_memory();
        let scene = service.add_scene(Some("Main")).unwrap();
        let add = |name| {
            service
                .add_source(scene, SourceKindTag::Color.default_kind(), Some(name))
                .unwrap()
                .1
        };
        let (a, b) = (add("A"), add("B"));
        let snapshot = service.snapshot();
        let main = snapshot.scene(scene).unwrap();
        let lines = item_menu(
            &snapshot,
            main,
            ItemOn::pc(a),
            None,
            &[a],
            &CaptureLists::default(),
        );
        let expected: [(&str, &[&str]); 10] = [
            ("Rename", keys::RENAME_KEYS),
            ("Duplicate as an instance", keys::DUPLICATE_KEYS),
            ("Hide", keys::VISIBILITY_KEYS),
            ("Lock", keys::LOCK_KEYS),
            ("Edit transform…", super::super::super::transform::EDIT_KEYS),
            ("Fit to canvas", keys::FIT_KEYS),
            ("Reset transform", keys::RESET_TRANSFORM_KEYS),
            ("Move up", keys::MOVE_UP_KEYS),
            ("Move down", keys::MOVE_DOWN_KEYS),
            ("Remove…", keys::REMOVE_KEYS),
        ];
        for (label, keys) in expected {
            assert_eq!(keys_of(&lines, label), keys, "{label}");
        }
        // Every entry but Duplicate on Windows, Stretch, Center and Group
        // names a key.
        for (label, keys) in [
            ("Hide", keys::VISIBILITY_KEYS),
            ("Lock", keys::LOCK_KEYS),
            ("Fit to canvas", keys::FIT_KEYS),
            ("Reset transform", keys::RESET_TRANSFORM_KEYS),
        ] {
            assert!(keys::label(keys).is_some(), "{label}");
        }

        // Hidden and locked, the same entries undo it, with the same keys.
        service.set_item_visible(scene, b, false).unwrap();
        service.set_item_locked(scene, b, true).unwrap();
        let snapshot = service.snapshot();
        let main = snapshot.scene(scene).unwrap();
        let lines = item_menu(
            &snapshot,
            main,
            ItemOn::pc(b),
            None,
            &[b],
            &CaptureLists::default(),
        );
        assert_eq!(keys_of(&lines, "Show"), keys::VISIBILITY_KEYS);
        assert_eq!(keys_of(&lines, "Unlock"), keys::LOCK_KEYS);
        assert!(entries(&lines).contains(&("Fit to canvas".to_owned(), false)));
        assert!(entries(&lines).contains(&("Reset transform".to_owned(), false)));
        // A locked item's numbers can still be read.
        assert!(entries(&lines).contains(&("Edit transform…".to_owned(), true)));
    }

    #[test]
    fn the_add_menu_lists_every_kind_and_blocks_cycles() {
        let service = SceneService::in_memory();
        let overlay = service.add_scene(Some("Overlay")).unwrap();
        let main = service.add_scene(Some("Main")).unwrap();
        service.add_nested_scene(main, overlay).unwrap();
        let lines = add_source_menu(&service.snapshot(), overlay, CanvasTarget::Both);
        let entries = entries(&lines);
        assert_eq!(entries.len(), SourceKindTag::ALL.len() + 1);
        assert_eq!(entries[0], ("Display".to_owned(), true));
        assert_eq!(entries.last().unwrap(), &("Main".to_owned(), false));
        assert!(matches!(lines.last(), Some(MenuLine::Caption(_))));
    }

    #[test]
    fn the_add_menu_offers_the_sources_there_already_and_says_how_used() {
        let service = SceneService::in_memory();
        let main = service.add_scene(Some("Main")).unwrap();
        let other = service.add_scene(Some("Other")).unwrap();
        let add = |name| {
            let color = SourceKindTag::Color.default_kind();
            service.add_source(main, color, Some(name)).unwrap().0
        };
        let (camera, _) = (add("Camera"), add("Backdrop"));
        service.place_source(other, camera).unwrap();
        let target = CanvasTarget::Both;
        let lines = add_source_menu(&service.snapshot(), other, target);
        let title = MenuLine::Section("Already in this collection");
        let at = lines.iter().position(|line| *line == title).unwrap();
        assert_eq!(
            entries(&lines[at..]),
            [
                ("Camera (used in 2 places)".to_owned(), true),
                ("Backdrop".to_owned(), true)
            ]
        );
        let MenuLine::Entry(entry) = &lines[at + 1] else {
            panic!("an entry");
        };
        assert_eq!(entry.command, Command::PlaceSource(target, camera));
    }

    #[test]
    fn the_more_menu_names_the_edit_to_undo() {
        let lines = more_menu(Some(EditLabel::RenameScene), None, None, None);
        let entries = entries(&lines);
        assert!(entries.contains(&("Undo rename scene".to_owned(), true)));
        assert!(entries.contains(&("Redo".to_owned(), false)));
        // Keys skip the disabled redo.
        assert_eq!(highlight_step(&lines, Some(2), "down"), Some(2));
        assert_eq!(highlight_step(&lines, Some(2), "up"), Some(1));
        let lines = more_menu(None, None, Some("Not here".into()), Some("Not here".into()));
        assert_eq!(first_available(&lines), None);
    }
}
