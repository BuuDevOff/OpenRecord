//! The shortcuts of the scenes rail and of the preview that the user may
//! change (`TASK.md` 11.7, ADR-0345), beside those of the whole tab.
//!
//! One shortcut may work in several places: Undo works in the rail, on
//! the preview, in the source inspector and in the transform editor, and a
//! source's own keys work in the rail and on the preview. The user changes
//! it once, in the rail's list, and every place follows.
//!
//! Escape is not here: it stops what is open or being dragged in every
//! part of the tab, and stays the key that does. Nor are the keys that
//! move through the lists (the arrows, Home, End, Enter and Space), nor
//! the mixer's.
//!
//! Each view binds its own default keys as it is made; [`follow`] then
//! puts the user's keys over them, the way [`super::keymap`] does for the
//! tab: an [`Unbind`] of the action on each key it lost, then the action on
//! its new key. The transform editor and the source inspector are opened by
//! a key-down listener rather than a binding, which asks [`is_pressed`].

use std::collections::HashMap;

use gpui::{Action, App, Global, KeyBinding, KeyBindingContextPredicate, Keystroke, Unbind};

use super::custom::{canonical, ShortcutTable};
use super::{keymap, labels, Hotkey};
use crate::locale::{shortcut_label, Key};
use crate::views::production::scenes::keys::{self as rail, aria_shortcut};
use crate::views::production::stage::keys as stage;
use crate::views::production::{actions, inspector, layer_shortcuts, scene_shortcuts, transform};

/// The part of the Production tab a shortcut belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    /// The whole tab.
    Tab,
    /// The scenes rail, and what is done to a source from it.
    Scenes,
    /// The preview canvas.
    Preview,
}

/// The identifier of the shortcut that opens the source inspector, which
/// has no GPUI action: the tab hears its key itself.
pub(crate) const INSPECT: &str = "source_inspector::OpenInspector";

/// A shortcut of the rail or of the preview.
#[derive(Debug, Clone, Copy)]
pub(super) struct PartShortcut {
    /// Its identifier in the preferences.
    pub id: &'static str,
    /// What it does.
    pub action: Key,
    /// The part whose list has it.
    pub part: Part,
    /// Its keys in this build, any one of which works; empty when it has
    /// none on this system.
    pub keys: &'static [&'static str],
    /// Whether it also works in panels that hold text fields, so that it
    /// may not take a key that edits text.
    pub near_fields: bool,
}

/// Every shortcut of the rail and of the preview, in the order the page
/// lists them, then those that save a replay or show a scene.
pub(super) fn all() -> Vec<PartShortcut> {
    let scenes = |id, action, keys| PartShortcut {
        id,
        action,
        part: Part::Scenes,
        keys,
        near_fields: false,
    };
    let near_fields = |shortcut| PartShortcut {
        near_fields: true,
        ..shortcut
    };
    [
        near_fields(scenes(
            rail::Undo::name_for_type(),
            Key::HotkeysUndo,
            rail::UNDO_KEYS,
        )),
        near_fields(scenes(
            rail::Redo::name_for_type(),
            Key::HotkeysRedo,
            rail::REDO_KEYS,
        )),
        scenes(
            rail::Rename::name_for_type(),
            Key::HotkeysRename,
            rail::RENAME_KEYS,
        ),
        scenes(
            rail::Remove::name_for_type(),
            Key::HotkeysRemove,
            rail::REMOVE_KEYS,
        ),
        scenes(DUPLICATE(), Key::HotkeysDuplicate, rail::DUPLICATE_KEYS),
        scenes(
            rail::OpenMenu::name_for_type(),
            Key::HotkeysRowMenu,
            rail::MENU_KEYS,
        ),
        scenes(
            rail::MoveUp::name_for_type(),
            Key::HotkeysMoveUp,
            rail::MOVE_UP_KEYS,
        ),
        scenes(
            rail::MoveDown::name_for_type(),
            Key::HotkeysMoveDown,
            rail::MOVE_DOWN_KEYS,
        ),
        scenes(
            rail::ToggleVisible::name_for_type(),
            Key::HotkeysVisibility,
            rail::VISIBILITY_KEYS,
        ),
        scenes(
            rail::ToggleLocked::name_for_type(),
            Key::HotkeysLock,
            rail::LOCK_KEYS,
        ),
        scenes(
            rail::FitToCanvas::name_for_type(),
            Key::HotkeysFit,
            rail::FIT_KEYS,
        ),
        scenes(
            rail::ResetTransform::name_for_type(),
            Key::HotkeysResetTransform,
            rail::RESET_TRANSFORM_KEYS,
        ),
        near_fields(scenes(
            transform::EditTransform::name_for_type(),
            Key::HotkeysEditTransform,
            transform::EDIT_KEYS,
        )),
        near_fields(scenes(
            INSPECT,
            Key::HotkeysInspect,
            inspector::INSPECT_KEYS,
        )),
    ]
    .into_iter()
    .chain(nudges())
    .chain(without_keys())
    .collect()
}

/// The shortcuts that show a scene or switch a layer. They work in the whole
/// tab, whose list has them; they are here because they have no keys of
/// their own.
fn without_keys() -> impl Iterator<Item = PartShortcut> {
    scene_shortcuts::all()
        .into_iter()
        .chain(layer_shortcuts::all())
        .map(|(id, action)| PartShortcut {
            id,
            action,
            part: Part::Tab,
            keys: &[],
            near_fields: true,
        })
}

/// The shortcuts of the preview, which move the selected item.
fn nudges() -> [PartShortcut; 8] {
    let nudge = |id, action, keys| PartShortcut {
        id,
        action,
        part: Part::Preview,
        keys,
        near_fields: false,
    };
    [
        nudge(
            stage::NudgeLeft::name_for_type(),
            Key::HotkeysNudgeLeft,
            stage::NUDGE_KEYS[0],
        ),
        nudge(
            stage::NudgeRight::name_for_type(),
            Key::HotkeysNudgeRight,
            stage::NUDGE_KEYS[1],
        ),
        nudge(
            stage::NudgeUp::name_for_type(),
            Key::HotkeysNudgeUp,
            stage::NUDGE_KEYS[2],
        ),
        nudge(
            stage::NudgeDown::name_for_type(),
            Key::HotkeysNudgeDown,
            stage::NUDGE_KEYS[3],
        ),
        nudge(
            stage::NudgeLeftFar::name_for_type(),
            Key::HotkeysNudgeLeftFar,
            stage::NUDGE_FAR_KEYS[0],
        ),
        nudge(
            stage::NudgeRightFar::name_for_type(),
            Key::HotkeysNudgeRightFar,
            stage::NUDGE_FAR_KEYS[1],
        ),
        nudge(
            stage::NudgeUpFar::name_for_type(),
            Key::HotkeysNudgeUpFar,
            stage::NUDGE_FAR_KEYS[2],
        ),
        nudge(
            stage::NudgeDownFar::name_for_type(),
            Key::HotkeysNudgeDownFar,
            stage::NUDGE_FAR_KEYS[3],
        ),
    ]
}

/// The identifier of the shortcut that renames, which is Return on macOS.
pub(crate) const RENAME: fn() -> &'static str = rail::Rename::name_for_type;

/// The identifier of the shortcut that duplicates, which has no keys on
/// Windows until the user gives it some.
pub(crate) const DUPLICATE: fn() -> &'static str = rail::Duplicate::name_for_type;

/// Where the shortcut `id` is bound: a key context and the action it runs
/// there. Empty for the two that a key-down listener hears.
fn places(id: &str) -> Vec<(&'static str, Box<dyn Action>)> {
    let without_keys = scene_shortcuts::action(id).or_else(|| layer_shortcuts::action(id));
    if let Some(action) = without_keys {
        return vec![(actions::KEY_CONTEXT, action)];
    }
    let everywhere: [Vec<(&'static str, Box<dyn Action>)>; 8] = [
        vec![
            (rail::EDIT_PREDICATE, Box::new(rail::Undo)),
            (stage::KEY_CONTEXT, Box::new(stage::Undo)),
            (inspector::KEY_CONTEXT, Box::new(inspector::UndoSceneEdit)),
            (transform::KEY_CONTEXT, Box::new(transform::UndoTransform)),
        ],
        vec![
            (rail::EDIT_PREDICATE, Box::new(rail::Redo)),
            (stage::KEY_CONTEXT, Box::new(stage::Redo)),
            (inspector::KEY_CONTEXT, Box::new(inspector::RedoSceneEdit)),
            (transform::KEY_CONTEXT, Box::new(transform::RedoTransform)),
        ],
        vec![
            (rail::EDIT_PREDICATE, Box::new(rail::OpenMenu)),
            (stage::KEY_CONTEXT, Box::new(stage::OpenMenu)),
        ],
        vec![
            (rail::EDIT_PREDICATE, Box::new(rail::ToggleVisible)),
            (stage::KEY_CONTEXT, Box::new(rail::ToggleVisible)),
        ],
        vec![
            (rail::EDIT_PREDICATE, Box::new(rail::ToggleLocked)),
            (stage::KEY_CONTEXT, Box::new(rail::ToggleLocked)),
        ],
        vec![
            (rail::EDIT_PREDICATE, Box::new(rail::FitToCanvas)),
            (stage::KEY_CONTEXT, Box::new(rail::FitToCanvas)),
        ],
        vec![
            (rail::EDIT_PREDICATE, Box::new(rail::ResetTransform)),
            (stage::KEY_CONTEXT, Box::new(rail::ResetTransform)),
        ],
        vec![
            (rail::EDIT_PREDICATE, Box::new(rail::Remove)),
            (stage::KEY_CONTEXT, Box::new(rail::Remove)),
        ],
    ];
    if let Some(found) = everywhere
        .into_iter()
        .find(|places| places[0].1.name() == id)
    {
        return found;
    }
    let one: [(&'static str, Box<dyn Action>); 12] = [
        (rail::EDIT_PREDICATE, Box::new(rail::Rename)),
        (rail::EDIT_PREDICATE, Box::new(rail::Duplicate)),
        (rail::EDIT_PREDICATE, Box::new(rail::MoveUp)),
        (rail::EDIT_PREDICATE, Box::new(rail::MoveDown)),
        (stage::KEY_CONTEXT, Box::new(stage::NudgeLeft)),
        (stage::KEY_CONTEXT, Box::new(stage::NudgeRight)),
        (stage::KEY_CONTEXT, Box::new(stage::NudgeUp)),
        (stage::KEY_CONTEXT, Box::new(stage::NudgeDown)),
        (stage::KEY_CONTEXT, Box::new(stage::NudgeLeftFar)),
        (stage::KEY_CONTEXT, Box::new(stage::NudgeRightFar)),
        (stage::KEY_CONTEXT, Box::new(stage::NudgeUpFar)),
        (stage::KEY_CONTEXT, Box::new(stage::NudgeDownFar)),
    ];
    one.into_iter()
        .filter(|(_, action)| action.name() == id)
        .collect()
}

/// The rows a part's list ends with, which are not changed there: Escape,
/// and on the preview the shortcuts it shares with the scenes rail, with
/// the keys of `table`.
pub(super) fn listed(part: Part, table: &ShortcutTable) -> Vec<Hotkey> {
    let shared = |id: &str, action| Hotkey {
        keys: labels(&table.all_keys(id)),
        action,
    };
    match part {
        Part::Tab => Vec::new(),
        Part::Scenes => vec![Hotkey {
            keys: labels(rail::CANCEL_KEYS),
            action: Key::HotkeysCancel,
        }],
        Part::Preview => vec![
            Hotkey {
                keys: labels(rail::CANCEL_KEYS),
                action: Key::HotkeysStopDrag,
            },
            shared(rail::Undo::name_for_type(), Key::HotkeysUndo),
            shared(rail::Redo::name_for_type(), Key::HotkeysRedo),
            shared(rail::OpenMenu::name_for_type(), Key::HotkeysItemMenu),
            shared(
                rail::ToggleVisible::name_for_type(),
                Key::HotkeysItemVisibility,
            ),
            shared(rail::ToggleLocked::name_for_type(), Key::HotkeysItemLock),
            shared(rail::FitToCanvas::name_for_type(), Key::HotkeysItemFit),
            shared(rail::ResetTransform::name_for_type(), Key::HotkeysItemReset),
            shared(rail::Remove::name_for_type(), Key::HotkeysItemRemove),
        ],
    }
}

/// The keys of the rail's and the preview's changed shortcuts in the
/// keymap now, by identifier; a shortcut that is not here has its default.
#[derive(Debug, Clone, Default)]
struct Live(HashMap<&'static str, Vec<String>>);

impl Global for Live {}

/// Put the user's keys over the default ones a view of the rail or of the
/// preview has just bound.
pub fn follow(cx: &mut App) {
    let table = keymap::table(cx);
    apply(cx, &table, true);
}

/// Bring the keymap to the rail's and the preview's keys of `table`. With
/// `defaults_bound`, a view bound the default keys again on top.
pub(super) fn apply(cx: &mut App, table: &ShortcutTable, defaults_bound: bool) {
    let mut live = cx.try_global::<Live>().cloned().unwrap_or_default();
    let mut bindings = Vec::new();
    for shortcut in all() {
        let id = shortcut.id;
        let wanted: Vec<String> = table.all_keys(id).into_iter().map(str::to_owned).collect();
        let defaults: Vec<String> = shortcut
            .keys
            .iter()
            .map(|keys| (*keys).to_owned())
            .collect();
        let mut held = live.0.get(id).unwrap_or(&defaults).clone();
        if defaults_bound && held != defaults {
            held.extend(defaults.iter().cloned());
        }
        if held == wanted {
            continue;
        }
        for (context, action) in places(id) {
            let Ok(context) = KeyBindingContextPredicate::parse(context) else {
                continue;
            };
            let mut load = |keys: &str, action: Box<dyn Action>| {
                bindings.extend(KeyBinding::load(
                    keys,
                    action,
                    Some(context.clone().into()),
                    false,
                    None,
                    cx,
                ));
            };
            for gone in held.iter().filter(|keys| !wanted.contains(keys)) {
                load(gone, Box::new(Unbind(action.name().into())));
            }
            for keys in &wanted {
                load(keys, action.boxed_clone());
            }
        }
        if wanted == defaults {
            live.0.remove(id);
        } else {
            live.0.insert(id, wanted);
        }
    }
    if !bindings.is_empty() {
        cx.bind_keys(bindings);
        cx.set_global(live);
    }
}

/// Whether `keystroke` is the shortcut `id`, as the user has it now.
#[must_use]
pub(crate) fn is_pressed(id: &str, keystroke: &Keystroke, cx: &App) -> bool {
    let pressed = canonical(keystroke);
    keymap::read(cx, |table| table.all_keys(id).contains(&pressed.as_str()))
}

/// The keys a menu names for an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NamedKeys {
    /// The first of them, as the user reads it.
    pub label: String,
    /// All of them, as `aria-keyshortcuts` reads them.
    pub aria: String,
}

/// How a menu names the keys of an entry whose shortcut has the `default`
/// keys of the rail, as the user has them now; `None` for no keys.
#[must_use]
pub(crate) fn named(default: &[&str], cx: &App) -> Option<NamedKeys> {
    let first = default.first()?;
    all()
        .into_iter()
        .find(|shortcut| shortcut.keys.contains(first))
        .map_or_else(|| names(default), |shortcut| named_of(shortcut.id, cx))
}

/// How a menu names the keys of the shortcut `id`, if it has any.
#[must_use]
pub(crate) fn named_of(id: &str, cx: &App) -> Option<NamedKeys> {
    keymap::read(cx, |table| names(&table.all_keys(id)))
}

fn names(keys: &[&str]) -> Option<NamedKeys> {
    Some(NamedKeys {
        label: shortcut_label(keys.first()?),
        aria: keys
            .iter()
            .map(|keys| aria_shortcut(keys))
            .collect::<Vec<_>>()
            .join(" "),
    })
}
