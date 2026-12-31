//! The pure view model of the scenes rail: rows, captions,
//! keyboard steps, drop targets and the rules that enable commands.
//!
//! A scene lists its items back to front (draw order); the Sources panel
//! shows them front-most first, as a layer list does. Every function
//! here that maps between the two says which order it takes.

use std::collections::HashSet;

use openrecord_application::services::scene::SaveState;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::limits::{MAX_NAME_CHARS, MAX_NESTING_DEPTH};
use openrecord_domain::scene::{
    ItemContent, ItemLocation, NameProblem, Scene, SceneCollection, SceneError, SceneItem,
    SourceProblem,
};
use openrecord_domain::source::{
    AlertWidget, AudioFile, BrowserSource, ChatWidget, Slides, SourceKind, SourceKindTag, VideoFile,
};
use openrecord_domain::studio::StudioCanvas;

use crate::locale::{current, fill, text, Key, Language};
use crate::services::ScenePersistence;
use crate::views::production::selection::{ItemOn, Selection};

/// Shown for an item whose source or scene is missing. A valid collection
/// has none; this only guards the display.
const MISSING: Key = Key::ScenesMissing;

/// The text of `key` in the language of the moment, owned.
fn say(key: Key) -> String {
    text(key, current()).to_owned()
}

/// The name of a display or a window as the system gives it; what stands
/// for a choice still to make in the desktop's own dialog is said in the
/// interface's language.
pub(super) fn target_label(name: &str) -> String {
    crate::locale::system_name(name).unwrap_or_else(|| name.to_owned())
}

/// The name of a kind of source, in the language of the moment.
pub fn kind_label(tag: SourceKindTag) -> &'static str {
    let key = match tag {
        SourceKindTag::Display => Key::SourceKindDisplay,
        SourceKindTag::Window => Key::SourceKindWindow,
        SourceKindTag::VideoDevice => Key::SourceKindVideoDevice,
        SourceKindTag::Image => Key::SourceKindImage,
        SourceKindTag::Color => Key::SourceKindColor,
        SourceKindTag::Text => Key::SourceKindText,
        SourceKindTag::Slideshow => Key::SourceKindSlideshow,
        SourceKindTag::VideoFile => Key::SourceKindVideoFile,
        SourceKindTag::ChatWidget => Key::SourceKindChatWidget,
        SourceKindTag::AlertWidget => Key::SourceKindAlertWidget,
        SourceKindTag::MediaPlaylist => Key::SourceKindMediaPlaylist,
        SourceKindTag::AudioFile => Key::SourceKindAudioFile,
        SourceKindTag::Network => Key::SourceKindNetwork,
        SourceKindTag::Plugin => Key::SourceKindPlugin,
        SourceKindTag::Browser => Key::SourceKindBrowser,
    };
    text(key, current())
}

/// One row of the scene list, in the user's order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SceneRow {
    /// The scene.
    pub id: SceneId,
    /// Its name.
    pub name: String,
    /// Whether it is the scene shown in Production.
    pub active: bool,
}

/// The rows of the scene list.
pub fn scene_rows(collection: &SceneCollection, active: Option<SceneId>) -> Vec<SceneRow> {
    collection
        .scenes()
        .iter()
        .map(|scene| SceneRow {
            id: scene.id,
            name: scene.name.clone(),
            active: Some(scene.id) == active,
        })
        .collect()
}

/// How many other scenes place `scene`, each counted once.
pub fn host_count(collection: &SceneCollection, scene: SceneId) -> usize {
    let mut hosts: Vec<SceneId> = collection
        .references_to_scene(scene)
        .into_iter()
        .map(|placement| placement.scene)
        .collect();
    hosts.sort_unstable();
    hosts.dedup();
    hosts.len()
}

/// What an item row shows, beyond its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    /// A source of this kind.
    Source(SourceKindTag),
    /// A nested scene.
    Scene,
    /// A group with this many members.
    Group {
        /// Number of members.
        members: usize,
        /// Whether its members are listed.
        expanded: bool,
    },
}

/// Whether an item is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    /// Visible, in a visible group or at the root.
    Shown,
    /// Hidden by its own eye.
    Hidden,
    /// Visible itself, but its group is hidden.
    InHiddenGroup,
}

impl Visibility {
    fn of(item_visible: bool, parent_shown: bool) -> Self {
        match (item_visible, parent_shown) {
            (false, _) => Self::Hidden,
            (true, false) => Self::InHiddenGroup,
            (true, true) => Self::Shown,
        }
    }

    /// The item's own flag.
    pub fn flag(self) -> bool {
        self != Self::Hidden
    }

    /// Whether it is drawn.
    pub fn shown(self) -> bool {
        self == Self::Shown
    }
}

/// One row of the source tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceRow {
    /// The item.
    pub item: SceneItemId,
    /// The canvas whose list it is in.
    pub canvas: StudioCanvas,
    /// Whether the other canvas shows it too, or all its members.
    pub on_both: bool,
    /// In how many places its source is used in the collection, both
    /// canvases of a scene counting for one; 0 when it shows no source
    /// (ADR-0458).
    pub instances: usize,
    /// The group holding it, `None` at the root.
    pub group: Option<SceneItemId>,
    /// What it shows.
    pub kind: RowKind,
    /// Its name: the item's own, or the name of what it shows.
    pub name: String,
    /// Second line: the kind and what it is set to.
    pub caption: String,
    /// Whether it is drawn, and why not.
    pub visibility: Visibility,
    /// Whether its transform is locked.
    pub locked: bool,
    /// Whether it is selected.
    pub selected: bool,
}

impl SourceRow {
    /// The item and its canvas.
    pub fn on(&self) -> ItemOn {
        ItemOn::new(self.canvas, self.item)
    }
}

/// The row the question about removing `items` goes under: the last row
/// of the first run of rows that would go, members of a removed group
/// included, so the question never splits a group from its members.
pub fn removal_question_after(rows: &[SourceRow], items: &[SceneItemId]) -> Option<SceneItemId> {
    let goes = |row: &SourceRow| {
        items.contains(&row.item) || row.group.is_some_and(|group| items.contains(&group))
    };
    let first = rows.iter().position(goes)?;
    rows[first..]
        .iter()
        .take_while(|row| goes(row))
        .last()
        .map(|row| row.item)
}

/// The rows of what `canvas` shows in `scene`, front-most first, each
/// group followed by its members (front-most first) unless it is
/// `collapsed`.
pub fn source_rows(
    collection: &SceneCollection,
    scene: &Scene,
    canvas: StudioCanvas,
    collapsed: &HashSet<ItemOn>,
    selection: &Selection,
) -> Vec<SourceRow> {
    let items = scene.items_on(canvas);
    let instances = collection.source_instances();
    let row = |item: &SceneItem, group, parent_shown, expanded| {
        let kind = match &item.content {
            ItemContent::Source(id) => collection
                .source(*id)
                .map_or(RowKind::Scene, |source| RowKind::Source(source.kind.tag())),
            ItemContent::Scene(_) => RowKind::Scene,
            ItemContent::Group(members) => RowKind::Group {
                members: members.len(),
                expanded,
            },
        };
        SourceRow {
            item: item.id,
            canvas,
            on_both: scene.is_shown_on(canvas.other(), item),
            instances: match &item.content {
                ItemContent::Source(id) => instances.get(id).copied().unwrap_or_default(),
                ItemContent::Scene(_) | ItemContent::Group(_) => 0,
            },
            group,
            kind,
            name: item_name(collection, item),
            caption: item_caption(collection, item),
            visibility: Visibility::of(item.visible, parent_shown),
            locked: item.locked,
            selected: selection.contains(ItemOn::new(canvas, item.id)),
        }
    };
    let mut rows = Vec::with_capacity(items.len());
    for item in items.iter().rev() {
        let expanded = !collapsed.contains(&ItemOn::new(canvas, item.id));
        rows.push(row(item, None, true, expanded));
        if item.is_group() && expanded {
            let members = item.members().iter().rev();
            rows.extend(members.map(|member| row(member, Some(item.id), item.visible, false)));
        }
    }
    rows
}

/// The name an item shows: its own, else the name of its source or scene.
pub(in crate::views::production) fn item_name(
    collection: &SceneCollection,
    item: &SceneItem,
) -> String {
    if let Some(name) = &item.name {
        return name.clone();
    }
    match &item.content {
        ItemContent::Source(id) => collection
            .source(*id)
            .map_or_else(|| say(MISSING), |source| source.name.clone()),
        ItemContent::Scene(id) => collection
            .scene(*id)
            .map_or_else(|| say(MISSING), |scene| scene.name.clone()),
        ItemContent::Group(_) => say(Key::ScenesGroup),
    }
}

/// The second line of an item row: its kind and what it is set to.
pub fn item_caption(collection: &SceneCollection, item: &SceneItem) -> String {
    match &item.content {
        ItemContent::Source(id) => collection
            .source(*id)
            .map_or_else(|| say(MISSING), |source| source_caption(&source.kind)),
        ItemContent::Scene(_) => say(Key::ScenesNestedScene),
        ItemContent::Group(members) => match members.len() {
            0 => say(Key::ScenesGroupEmpty),
            count => fill(
                if count == 1 {
                    Key::ScenesGroupOne
                } else {
                    Key::ScenesGroupMany
                },
                current(),
                &[("count", &count.to_string())],
            ),
        },
    }
}

/// `Display · not chosen`, `Color · 1920×1080`…
pub fn source_caption(kind: &SourceKind) -> String {
    let label = kind_label(kind.tag());
    let not_chosen = || say(Key::ScenesNotChosen);
    let detail = match kind {
        SourceKind::Display { target, .. } | SourceKind::Window { target, .. } => target
            .as_ref()
            .map_or_else(not_chosen, |target| target_label(&target.label)),
        SourceKind::VideoDevice { device, .. } => device
            .as_ref()
            .map_or_else(not_chosen, |device| device.label.clone()),
        SourceKind::Plugin { plugin, .. } => plugin
            .as_ref()
            .map_or_else(not_chosen, |plugin| plugin.label.clone()),
        SourceKind::Image { file } => file
            .as_deref()
            .map_or_else(not_chosen, |file| file_name(file).to_owned()),
        SourceKind::Color { size, .. }
        | SourceKind::ChatWidget(ChatWidget { size, .. })
        | SourceKind::AlertWidget(AlertWidget { size, .. }) => {
            format!("{}×{}", size.width, size.height)
        }
        SourceKind::Text { text, .. } => {
            let first = text.lines().next().unwrap_or_default().trim();
            if first.is_empty() {
                say(Key::ScenesTextEmpty)
            } else {
                first.to_owned()
            }
        }
        SourceKind::Slideshow(show) => match &show.slides {
            Slides::Files(files) => match files.len() {
                0 => not_chosen(),
                count => fill(
                    if count == 1 {
                        Key::SlideshowOneImage
                    } else {
                        Key::SlideshowImages
                    },
                    current(),
                    &[("count", &count.to_string())],
                ),
            },
            Slides::Folder(folder) => file_name(folder).to_owned(),
        },
        SourceKind::VideoFile(VideoFile { file, .. })
        | SourceKind::AudioFile(AudioFile { file, .. }) => file
            .as_deref()
            .map_or_else(not_chosen, |file| file_name(file).to_owned()),
        SourceKind::Browser(BrowserSource { page, .. }) => page
            .as_ref()
            .map_or_else(not_chosen, |page| page.short_name().to_owned()),
        SourceKind::Network(network) => network.server().map_or_else(not_chosen, str::to_owned),
        SourceKind::MediaPlaylist(playlist) => match playlist.len() {
            0 => not_chosen(),
            count => fill(
                if count == 1 {
                    Key::PlaylistOneVideo
                } else {
                    Key::PlaylistVideos
                },
                current(),
                &[("count", &count.to_string())],
            ),
        },
    };
    format!("{label} · {detail}")
}

/// The last component of a path written with either separator.
fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .unwrap_or(path)
}

/// The row a list key moves to in `order` (rows as shown) from `current`:
/// Up and Down step, Home and End jump. `None` for other keys and for an
/// empty list. With no current row, Down and Home pick the first row and
/// Up and End the last.
pub fn step<T: Copy + PartialEq>(order: &[T], current: Option<T>, key: &str) -> Option<T> {
    let last = order.len().checked_sub(1)?;
    let index = current.and_then(|current| order.iter().position(|row| *row == current));
    let target = match (key, index) {
        ("up", Some(index)) => index.saturating_sub(1),
        ("down", Some(index)) => (index + 1).min(last),
        ("up" | "end", None) | ("end", Some(_)) => last,
        ("down" | "home", None) | ("home", Some(_)) => 0,
        _ => return None,
    };
    order.get(target).copied()
}

/// Where `move_scene` takes a scene dropped on the row at `target` of the
/// list, coming from `from`: the target's place, counted after the scene
/// was taken out, which is the target's own index. `None` for a drop on
/// itself.
pub fn scene_drop_index(from: usize, target: usize, len: usize) -> Option<usize> {
    (from != target && from < len && target < len).then_some(target)
}

/// Where Alt+Up (`up`) or Alt+Down moves the scene at `index` of a list of
/// `len`, for `move_scene`. `None` at the ends.
pub fn scene_step_index(index: usize, len: usize, up: bool) -> Option<usize> {
    if up {
        index.checked_sub(1)
    } else {
        (index + 1 < len).then_some(index + 1)
    }
}

/// Whether an item can be dropped on a row: a group never goes into a
/// group, so a group cannot land on a member row.
pub fn can_drop_item(dragged_is_group: bool, target_in_group: bool) -> bool {
    !(dragged_is_group && target_in_group)
}

/// Where `move_item` takes `dragged` dropped on the row of `target`, in
/// `scene`. The dragged item takes the target's place on screen and the
/// target moves one row away:
///
/// - on a group's row, an item that is not a group goes into that group,
///   in front of its members;
/// - on a member's row, into that member's group, where the member was;
/// - on any other row, to the root, where that row was.
///
/// The index counts after the dragged item was taken out, as `move_item`
/// expects. `None` when the drop is refused (a group onto a member) or
/// changes nothing.
pub fn item_drop(scene: &Scene, dragged: SceneItemId, target: SceneItemId) -> Option<ItemLocation> {
    if dragged == target {
        return None;
    }
    let from = scene.locate(dragged)?;
    let at = scene.locate(target)?;
    let moving = scene.item(dragged)?;
    let target_item = scene.item(target)?;
    let to = if target_item.is_group() && !moving.is_group() {
        let members = target_item.members().len();
        let index = if from.group == Some(target) {
            members - 1
        } else {
            members
        };
        ItemLocation {
            group: Some(target),
            index,
        }
    } else {
        if !can_drop_item(moving.is_group(), at.group.is_some()) {
            return None;
        }
        // In its own list the item lands at the target's index; coming from
        // another list it goes in front of the target (one index up in
        // draw order), which is above it on screen.
        let index = if from.group == at.group {
            at.index
        } else {
            at.index + 1
        };
        ItemLocation {
            group: at.group,
            index,
        }
    };
    (to != from).then_some(to)
}

/// Where Alt+Up (`toward_front`) or Alt+Down moves `item` within its own
/// list: one row up on screen is one place toward the front. `None` at the
/// ends of the list.
pub fn item_step(scene: &Scene, item: SceneItemId, toward_front: bool) -> Option<ItemLocation> {
    let at = scene.locate(item)?;
    let len = match at.group {
        Some(group) => scene.item(group)?.members().len(),
        None => scene.items_on(scene.canvas_of(item)?).len(),
    };
    let index = if toward_front {
        (at.index + 1 < len).then_some(at.index + 1)?
    } else {
        at.index.checked_sub(1)?
    };
    Some(ItemLocation {
        group: at.group,
        index,
    })
}

/// Whether the selection can be grouped: one item or more, all at the
/// root and none a group.
pub fn can_group(scene: &Scene, selection: &[SceneItemId]) -> bool {
    !selection.is_empty()
        && selection.iter().all(|id| {
            scene
                .locate(*id)
                .is_some_and(|location| location.group.is_none())
                && scene.item(*id).is_some_and(|item| !item.is_group())
        })
}

/// The group to ungroup: the selection is exactly one group.
pub fn group_to_ungroup(scene: &Scene, selection: &[SceneItemId]) -> Option<SceneItemId> {
    match selection {
        [only] if scene.item(*only).is_some_and(SceneItem::is_group) => Some(*only),
        _ => None,
    }
}

/// A scene offered in the add-source menu, and why it cannot be nested if
/// it cannot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NestChoice {
    /// The scene.
    pub scene: SceneId,
    /// Its name.
    pub name: String,
    /// Why it cannot be placed in the host, if it cannot.
    pub blocked: Option<&'static str>,
}

/// Every scene but `host`, in the user's order, each with whether `host`
/// may place it.
pub fn nest_choices(collection: &SceneCollection, host: SceneId) -> Vec<NestChoice> {
    collection
        .scenes()
        .iter()
        .filter(|scene| scene.id != host)
        .map(|scene| NestChoice {
            scene: scene.id,
            name: scene.name.clone(),
            blocked: match collection.can_nest(host, scene.id) {
                Ok(()) => None,
                Err(SceneError::Cycle) => Some(text(Key::ScenesContainsThis, current())),
                Err(SceneError::NestingTooDeep) => Some(text(Key::ScenesTooDeep, current())),
                Err(_) => Some(text(Key::ScenesCannotPlace, current())),
            },
        })
        .collect()
}

/// A source offered in the add-source menu, to place once more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedSource {
    /// The source.
    pub source: SourceId,
    /// Its name, with the number of places it is used in past the first.
    pub label: String,
}

/// The sources of `collection`, in the order they were added.
pub fn placed_sources(collection: &SceneCollection) -> Vec<PlacedSource> {
    let instances = collection.source_instances();
    collection
        .sources()
        .iter()
        .map(|source| PlacedSource {
            source: source.id,
            label: match instances.get(&source.id) {
                Some(count) if *count > 1 => fill(
                    Key::RailInCollectionUsed,
                    current(),
                    &[("name", &source.name), ("count", &count.to_string())],
                ),
                _ => source.name.clone(),
            },
        })
        .collect()
}

/// In how many other places the source of `item` is used.
fn other_places(collection: &SceneCollection, item: &SceneItem) -> usize {
    let ItemContent::Source(source) = item.content else {
        return 0;
    };
    let instances = collection.source_instances();
    instances.get(&source).map_or(0, |count| count - 1)
}

/// The question asked before a scene is removed. `hosts` is the number of
/// other scenes that place it.
pub fn scene_removal_question(name: &str, hosts: usize) -> String {
    let key = match hosts {
        0 => Key::ScenesRemoveScene,
        1 => Key::ScenesRemoveSceneHostedOne,
        _ => Key::ScenesRemoveSceneHostedMany,
    };
    fill(
        key,
        current(),
        &[("name", name), ("count", &hosts.to_string())],
    )
}

/// The question asked before items are removed.
pub fn item_removal_question(
    collection: &SceneCollection,
    scene: &Scene,
    items: &[SceneItemId],
) -> String {
    let found: Vec<&SceneItem> = items.iter().filter_map(|id| scene.item(*id)).collect();
    // A removed group takes its members with it.
    let inside: usize = found
        .iter()
        .map(|item| {
            item.members()
                .iter()
                .filter(|member| !items.contains(&member.id))
                .count()
        })
        .sum();
    let language = current();
    let mut count = found.len();
    let (key, name) = match found.as_slice() {
        [one] => (
            match inside {
                0 => match other_places(collection, one) {
                    0 => Key::ScenesRemoveItem,
                    others => {
                        count = others;
                        if others == 1 {
                            Key::ScenesRemoveInstanceOne
                        } else {
                            Key::ScenesRemoveInstanceMany
                        }
                    }
                },
                1 => Key::ScenesRemoveGroupOne,
                _ => Key::ScenesRemoveGroupMany,
            },
            item_name(collection, one),
        ),
        _ => (
            match inside {
                0 => Key::ScenesRemoveItems,
                1 => Key::ScenesRemoveItemsGroupedOne,
                _ => Key::ScenesRemoveItemsGroupedMany,
            },
            String::new(),
        ),
    };
    fill(
        key,
        language,
        &[
            ("name", &name),
            ("count", &count.to_string()),
            ("inside", &inside.to_string()),
        ],
    )
}

/// Whether the rail schedules a save after the service reported a
/// change: the collection is kept in a file, the revision `changed`, and
/// `save` (the service's save state) is not `Saved`. A failed save stays
/// `Failed` after newer edits, so it counts too: the next change tries
/// again, as the rail tells the user.
pub fn save_due(changed: bool, persistence: ScenePersistence, save: &SaveState) -> bool {
    changed && persistence == ScenePersistence::Saved && *save != SaveState::Saved
}

/// A refused edit, as the rail says it in the language of the moment.
pub fn describe(error: &SceneError) -> String {
    describe_in(error, current())
}

/// A refused edit, as the rail says it in `language`.
pub fn describe_in(error: &SceneError, language: Language) -> String {
    let say = |key| text(key, language).to_owned();
    match error {
        SceneError::DuplicateSceneName => say(Key::ScenesNameTaken),
        SceneError::InvalidName(NameProblem::Empty) => say(Key::ScenesNameEmpty),
        SceneError::InvalidName(NameProblem::TooLong) => fill(
            Key::ScenesNameTooLong,
            language,
            &[("max", &MAX_NAME_CHARS.to_string())],
        ),
        SceneError::InvalidName(NameProblem::ControlCharacter | NameProblem::Untrimmed) => {
            say(Key::ScenesNameControl)
        }
        SceneError::Cycle => say(Key::ScenesCycle),
        SceneError::NestingTooDeep => fill(
            Key::ScenesNestTooDeep,
            language,
            &[("max", &MAX_NESTING_DEPTH.to_string())],
        ),
        SceneError::GroupInGroup => say(Key::ScenesGroupInGroup),
        SceneError::GroupNotUniform => say(Key::ScenesGroupNotUniform),
        SceneError::Locked => say(Key::ScenesLocked),
        SceneError::InvalidSource(SourceProblem::Browser(problem)) => {
            super::browser_settings::refusal(*problem, language).to_owned()
        }
        // English says the domain's own words, which name the limit.
        other if language == Language::English => {
            let text = other.to_string();
            let mut chars = text.chars();
            chars.next().map_or_else(String::new, |first| {
                format!("{}{}.", first.to_uppercase(), chars.as_str())
            })
        }
        other => super::words::refusal_words(other, language).to_owned(),
    }
}

#[cfg(test)]
mod tests;
