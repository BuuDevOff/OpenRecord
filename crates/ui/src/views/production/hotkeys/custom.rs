//! The shortcuts of the Production tab that the user may change
//! (`TASK.md` 11.7, ADR-0160), and the rules a new one must meet.
//!
//! Every binding of the tab (`actions::bindings`) may be given other keys,
//! and so may those of the scenes rail and the preview ([`super::parts`],
//! ADR-0345). No two of them have the same keys, whatever their part: a
//! key of the rail would otherwise hide the tab's while the rail has the
//! focus. The keys of the mixer, text fields and the controls stay as they
//! are, and a new shortcut may not take them: GPUI dispatches bindings
//! before key-down listeners, so it would win over them.
//!
//! The user may also give a shortcut to each of their delay presets
//! (`TASK.md` 17.10c, ADR-0302). Those keys meet the same rules, and
//! neither a preset nor a shortcut of the tab may take the other's.
//!
//! Keys are kept in GPUI syntax, written the same way whatever the
//! system: `fn-ctrl-alt-cmd-shift-<key>`, modifiers in that order, `cmd`
//! for the platform key. The user reads them through
//! [`shortcut_label`].

use gpui::{Action, Keystroke, OperatingSystem};
use openrecord_application::ports::preferences::{
    is_valid_hotkey_keys, HotkeyOverrides, UserDelayPreset,
};
use openrecord_domain::stream::delay::StreamDelay;

use super::parts::{self, Part};
use super::plugins::PluginShortcut;
use super::production;
use super::sources::SourceShortcut;
use crate::locale::{Key, Sentence};
use crate::native::notifications;
use crate::views::production::actions;
use crate::views::production::scenes::keys::{shortcut_label, REDO_KEYS, UNDO_KEYS};
use crate::views::production::transform::EditTransform;

/// A shortcut of the Production tab, its scenes rail or its preview the
/// user may change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changeable {
    /// Its identifier in the preferences: the GPUI name of its action,
    /// such as `production::ToggleRecord`.
    pub id: &'static str,
    /// What it does, as the Hotkeys page names it.
    pub(crate) action: Key,
    /// Its keys in this build, in GPUI syntax; empty when it has none on
    /// this system.
    pub default: String,
    /// Other keys that do the same in this build, until the user changes
    /// it.
    pub also: Vec<String>,
    /// The part of the tab it belongs to.
    pub part: Part,
    /// Whether it works beside text fields: those of the tab do.
    near_fields: bool,
}

impl Changeable {
    /// Whether `keys` alone are its default. With several default keys
    /// none is: choosing one of them drops the others.
    fn is_default(&self, keys: &str) -> bool {
        self.also.is_empty() && keys == self.default
    }

    /// Every one of its keys in this build.
    #[must_use]
    pub fn defaults(&self) -> Vec<&str> {
        std::iter::once(&self.default)
            .chain(&self.also)
            .map(String::as_str)
            .filter(|keys| !keys.is_empty())
            .collect()
    }
}

/// `keystroke` in the GPUI syntax this module keeps: modifiers in a fixed
/// order, then the key.
#[must_use]
pub fn canonical(keystroke: &Keystroke) -> String {
    let modifiers = keystroke.modifiers;
    let mut keys = String::new();
    for (held, name) in [
        (modifiers.function, "fn-"),
        (modifiers.control, "ctrl-"),
        (modifiers.alt, "alt-"),
        (modifiers.platform, "cmd-"),
        (modifiers.shift, "shift-"),
    ] {
        if held {
            keys.push_str(name);
        }
    }
    keys.push_str(&keystroke.key);
    keys
}

/// The system this build runs on, as GPUI names it.
fn this_system() -> OperatingSystem {
    if cfg!(target_os = "macos") {
        OperatingSystem::Mac
    } else if cfg!(windows) {
        OperatingSystem::Windows
    } else {
        OperatingSystem::Linux
    }
}

/// `keys` parsed, when they are one keystroke GPUI reads.
#[must_use]
pub fn parse(keys: &str) -> Option<Keystroke> {
    if !is_valid_hotkey_keys(keys) {
        return None;
    }
    Keystroke::parse_with_os(keys, this_system()).ok()
}

/// Every shortcut of the Production tab, in the order of its binding
/// table.
#[must_use]
pub fn changeable() -> Vec<Changeable> {
    let production = production();
    actions::bindings()
        .iter()
        .filter_map(|binding| {
            let default = binding
                .keystrokes()
                .iter()
                .map(|keystroke| canonical(keystroke.inner()))
                .collect::<Vec<_>>()
                .join(" ");
            let label = shortcut_label(&default);
            let id = binding.action().name();
            let action = production
                .iter()
                .find(|row| row.keys == [label.as_str()])?
                .action;
            Some(Changeable {
                id,
                action,
                default,
                also: Vec::new(),
                part: Part::Tab,
                near_fields: true,
            })
        })
        .collect()
}

/// The shortcuts of the scenes rail and the preview, in the page's order.
fn changeable_parts() -> impl Iterator<Item = Changeable> {
    parts::all().into_iter().map(|shortcut| {
        let mut keys = shortcut.keys.iter().map(|keys| (*keys).to_owned());
        Changeable {
            id: shortcut.id,
            action: shortcut.action,
            default: keys.next().unwrap_or_default(),
            also: keys.collect(),
            part: shortcut.part,
            near_fields: shortcut.near_fields,
        }
    })
}

/// What a key press means while the page records a new shortcut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Captured {
    /// A modifier alone: the user is still pressing keys.
    Waiting,
    /// Escape alone: stop recording, change nothing.
    Cancel,
    /// Tab or Shift+Tab: stop recording and move the focus on.
    Leave,
    /// These keys, in GPUI syntax.
    Keys(String),
}

/// What `keystroke`, pressed while recording, means.
#[must_use]
pub fn captured(keystroke: &Keystroke) -> Captured {
    let modifiers = keystroke.modifiers;
    let only_shift = !(modifiers.control || modifiers.alt || modifiers.platform);
    if keystroke.key.is_empty() || keystroke.is_modifier_key() {
        Captured::Waiting
    } else if keystroke.key == "escape" && !modifiers.modified() {
        Captured::Cancel
    } else if keystroke.key == "tab" && only_shift && !modifiers.function {
        Captured::Leave
    } else {
        Captured::Keys(canonical(keystroke))
    }
}

/// Why keys cannot become a shortcut of the tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// Not a keystroke that can be kept.
    Unreadable,
    /// Tab, Enter, Space, Escape, an arrow or an editing key: the
    /// controls and text fields need them.
    ControlKey,
    /// An arrow, Home, End, Page Up or Page Down without Ctrl, Alt or Cmd,
    /// for a shortcut of the rail or the preview: it moves through the
    /// lists.
    MovesInLists,
    /// No Ctrl, Alt or Cmd and not a function key: it would catch typing.
    NeedsModifier,
    /// The Windows or Super key, which the system keeps.
    SystemKey,
    /// Select all, copy, cut or paste in a text field: the secondary key
    /// with A, C, X or V, without Shift or Alt (`text_input/keys.rs`).
    TextEditing,
    /// Another shortcut, named here, has these keys.
    Taken(Key),
    /// The mixer, the patchbay or the routing matrix hear these keys
    /// themselves, and a shortcut of the whole tab would win over them.
    Mixer,
    /// They open the notifications anywhere in the window, and cannot be
    /// changed (ADR-0314).
    Notifications,
    /// The user's delay preset named here has these keys.
    TakenByPreset(String),
    /// The recording of a source named so has these keys.
    TakenBySource(String),
    /// An action of a plugin has these keys (ADR-0462).
    TakenByPlugin {
        /// The name of the plugin.
        plugin: String,
        /// What the action does.
        action: String,
    },
}

impl Refusal {
    /// What the page says when `keys` (GPUI syntax) are refused.
    #[must_use]
    pub(crate) fn sentence(&self, keys: &str) -> Sentence {
        let key = match self {
            Self::Unreadable => Key::HotkeysUnreadable,
            Self::ControlKey => Key::HotkeysControlKey,
            Self::MovesInLists if cfg!(target_os = "macos") => Key::HotkeysMovesInListsMac,
            Self::MovesInLists => Key::HotkeysMovesInLists,
            Self::NeedsModifier if cfg!(target_os = "macos") => Key::HotkeysNeedsModifierMac,
            Self::NeedsModifier => Key::HotkeysNeedsModifier,
            Self::SystemKey => Key::HotkeysSystemKey,
            Self::TextEditing => Key::HotkeysTextEditing,
            Self::Taken(_) => Key::HotkeysTaken,
            Self::Mixer => Key::HotkeysHeldByMixer,
            Self::Notifications => Key::HotkeyOpensNotifications,
            Self::TakenByPreset(_) => Key::HotkeysTakenByPreset,
            Self::TakenBySource(_) => Key::SourceRecKeysHeld,
            Self::TakenByPlugin { .. } => Key::HotkeysTakenByPlugin,
        };
        let said = Sentence::new(key).with_shortcut("keys", keys);
        match self {
            Self::Taken(action) => said.with_said("action", *action),
            Self::TakenByPreset(name) | Self::TakenBySource(name) => said.with("name", name),
            Self::TakenByPlugin { plugin, action } => {
                said.with("name", plugin).with("action", action)
            }
            _ => said,
        }
    }
}

/// Keys that move the focus or edit text, never given to a shortcut.
const CONTROL_KEYS: [&str; 16] = [
    "tab",
    "enter",
    "space",
    "escape",
    "backspace",
    "delete",
    "insert",
    "up",
    "down",
    "left",
    "right",
    "home",
    "end",
    "pageup",
    "pagedown",
    "menu",
];

/// Keys that delete, which a shortcut heard away from text fields may
/// have: Delete removes a source.
const DELETING_KEYS: [&str; 3] = ["backspace", "delete", "insert"];

/// Keys that move through a list, which a shortcut heard away from text
/// fields may have with Ctrl, Alt or Cmd: Alt+Up moves a source up.
const MOVING_KEYS: [&str; 8] = [
    "up", "down", "left", "right", "home", "end", "pageup", "pagedown",
];

/// The rule a shortcut heard away from text fields meets for a key that
/// edits or moves; `None` when [`rule`] says.
fn rule_away_from_fields(keystroke: &Keystroke) -> Option<Result<(), Refusal>> {
    let modifiers = keystroke.modifiers;
    let key = keystroke.key.as_str();
    let mac = cfg!(target_os = "macos");
    if modifiers.platform && !mac {
        return None;
    }
    if DELETING_KEYS.contains(&key) {
        return Some(Ok(()));
    }
    if !MOVING_KEYS.contains(&key) {
        return None;
    }
    let held = modifiers.control || modifiers.alt || modifiers.platform;
    Some(if held {
        Ok(())
    } else {
        Err(Refusal::MovesInLists)
    })
}

/// Whether `key` is F1 to F24.
fn is_function_key(key: &str) -> bool {
    key.strip_prefix('f')
        .and_then(|number| number.parse::<u8>().ok())
        .is_some_and(|number| (1..=24).contains(&number))
        && !key.starts_with("f0")
}

/// The rule every new shortcut meets beside text fields: why
/// `keystroke` is refused, if it is.
fn rule(keystroke: &Keystroke) -> Option<Refusal> {
    let modifiers = keystroke.modifiers;
    let key = keystroke.key.as_str();
    let mac = cfg!(target_os = "macos");
    if CONTROL_KEYS.contains(&key) {
        return Some(Refusal::ControlKey);
    }
    if modifiers.platform && !mac {
        return Some(Refusal::SystemKey);
    }
    let held = if mac {
        modifiers.platform || modifiers.control
    } else {
        modifiers.control || modifiers.alt
    };
    if !held && !is_function_key(key) {
        return Some(Refusal::NeedsModifier);
    }
    let secondary = if mac {
        modifiers.platform && !modifiers.control
    } else {
        modifiers.control && !modifiers.platform
    };
    if secondary && !modifiers.alt && !modifiers.shift && matches!(key, "a" | "c" | "x" | "v") {
        return Some(Refusal::TextEditing);
    }
    None
}

/// Whether the mixer, its patchbay or the routing matrix hear `keys`
/// themselves: undo and redo, F2 to rename, the patchbay's menu and its
/// find field. The rail has the same ones by default, which the user may
/// change, while those of the mixer stay.
fn heard_by_the_mixer(keys: &str) -> bool {
    let find = if cfg!(target_os = "macos") {
        "cmd-f"
    } else {
        "ctrl-f"
    };
    UNDO_KEYS
        .iter()
        .chain(REDO_KEYS)
        .chain(&["f2", "shift-f10", find])
        .any(|held| *held == keys)
}

/// Whether `keystroke`, kept as `keys`, meets the rules of a new shortcut
/// of `part` heard `near_fields` or not, and is not the notifications'
/// keys. Those of the whole tab are heard in the mixer too.
pub(super) fn meets_the_rules(
    keystroke: &Keystroke,
    keys: &str,
    part: Part,
    near_fields: bool,
) -> Result<(), Refusal> {
    if parse(notifications::SHORTCUT).is_some_and(|held| canonical(&held) == keys) {
        return Err(Refusal::Notifications);
    }
    if part == Part::Tab && heard_by_the_mixer(keys) {
        return Err(Refusal::Mixer);
    }
    if !near_fields {
        if let Some(said) = rule_away_from_fields(keystroke) {
            return said;
        }
    }
    rule(keystroke).map_or(Ok(()), Err)
}

/// The shortcut of one of the user's delay presets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetShortcut {
    /// The preset's place in the user's list.
    pub index: usize,
    /// What the user called it.
    pub name: String,
    /// The delay it applies.
    pub delay: StreamDelay,
    /// Its keys, in GPUI syntax.
    pub keys: String,
}

/// An action, by the function that names it, and its spare keys: those of
/// macOS, then those of the other systems, as [`canonical`] writes them.
type MovedDefault = (fn() -> &'static str, [[&'static str; 4]; 2]);

/// The actions whose default keys changed, or are new, after a build let the user choose
/// keys, by their GPUI name, each with the spare keys it takes when the user
/// already has another action, or a delay preset, on its new default.
pub(super) const MOVED_DEFAULTS: [MovedDefault; 7] = [
    (
        actions::DelayDecrease::name_for_type,
        [
            ["cmd-shift-u", "cmd-shift-b", "cmd-shift-y", "f7"],
            ["ctrl-shift-u", "ctrl-shift-b", "ctrl-shift-y", "f7"],
        ],
    ),
    // Its keys were not checked against the others before ADR-0345.
    (
        EditTransform::name_for_type,
        [
            ["alt-cmd-e", "alt-cmd-t", "f6", "f4"],
            ["ctrl-alt-e", "ctrl-alt-t", "f6", "f4"],
        ],
    ),
    // New in ADR-0364: a user may have given F8 to something already.
    (
        actions::SaveClip::name_for_type,
        [
            ["f10", "f7", "cmd-shift-h", "cmd-shift-y"],
            ["f10", "f7", "ctrl-shift-h", "ctrl-shift-y"],
        ],
    ),
    // New with the lengths of clips.
    (
        actions::SaveClip1::name_for_type,
        [
            ["shift-f7", "shift-f9", "shift-f6", "shift-f5"],
            ["shift-f7", "shift-f9", "shift-f6", "shift-f5"],
        ],
    ),
    (
        actions::SaveClip2::name_for_type,
        [
            ["cmd-f7", "cmd-f9", "cmd-f6", "cmd-f5"],
            ["ctrl-f7", "ctrl-f9", "ctrl-f6", "ctrl-f5"],
        ],
    ),
    (
        actions::SaveClip3::name_for_type,
        [
            ["alt-f7", "alt-f9", "alt-f6", "alt-f5"],
            ["alt-f7", "alt-f9", "alt-f6", "alt-f5"],
        ],
    ),
    // New in ADR-0461.
    (
        actions::HideInputs::name_for_type,
        [
            [
                "cmd-shift-f10",
                "cmd-shift-f7",
                "cmd-shift-f6",
                "cmd-shift-f5",
            ],
            [
                "ctrl-shift-f10",
                "ctrl-shift-f7",
                "ctrl-shift-f6",
                "ctrl-shift-f5",
            ],
        ],
    ),
];

/// The shortcuts of the tab with the user's changes: what each action is
/// bound to, and the checks a change goes through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutTable {
    /// The tab's rows, then the rail's and the preview's.
    rows: Vec<Changeable>,
    /// How many of them are the tab's.
    tab: usize,
    overrides: HotkeyOverrides,
    /// The delay presets' shortcuts that work.
    presets: Vec<PresetShortcut>,
    /// Those of the recordings of sources that work (ADR-0465).
    pub(super) sources: Vec<SourceShortcut>,
    /// The shortcuts of the actions of plugins that work.
    pub(super) plugins: Vec<PluginShortcut>,
}

impl ShortcutTable {
    /// Every action on its default keys.
    #[must_use]
    pub fn defaults() -> Self {
        let mut rows = changeable();
        let tab = rows.len();
        rows.extend(changeable_parts());
        Self {
            rows,
            tab,
            overrides: HotkeyOverrides::new(),
            presets: Vec::new(),
            sources: Vec::new(),
            plugins: Vec::new(),
        }
    }

    /// Every shortcut, whatever its part.
    pub(super) fn all_rows(&self) -> &[Changeable] {
        &self.rows
    }

    /// The table with the `saved` changes that pass the checks together,
    /// whatever their order: a change may take keys another change freed,
    /// and two actions may swap keys. A change for an action this build
    /// does not have is left out; so is one that breaks a rule or that a
    /// default of this build conflicts with, and its action keeps its
    /// default, which may in turn leave out another change.
    #[must_use]
    pub fn new(saved: &HotkeyOverrides) -> Self {
        let mut table = Self::defaults();
        for row in &table.rows {
            let Some(keys) = saved.get(row.id) else {
                continue;
            };
            let Some(keys) = parse(keys).map(|keystroke| canonical(&keystroke)) else {
                continue;
            };
            if !row.is_default(&keys) {
                table.overrides.set(row.id, &keys);
            }
        }
        table.make_room(&[]);
        // Each pass leaves out one change that fails against all the
        // others; at most one pass per change.
        while let Some(failing) = table
            .rows
            .iter()
            .filter_map(|row| Some((row.id, table.overrides.get(row.id)?)))
            .find(|(id, keys)| table.check(id, keys).is_err())
            .map(|(id, _)| id)
        {
            table.overrides.remove(failing);
        }
        table
    }

    /// The table with the shortcuts of the user's delay `presets` that
    /// pass the checks, in the user's order, in place of those it had. One
    /// whose keys a shortcut of the tab has now is left out: the tab wins,
    /// but for an action whose default a later build moved onto them.
    #[must_use]
    pub fn with_presets(mut self, presets: &[UserDelayPreset]) -> Self {
        self.presets.clear();
        let theirs: Vec<String> = presets
            .iter()
            .filter_map(|preset| Some(canonical(&parse(preset.keys.as_deref()?)?)))
            .collect();
        self.make_room(&theirs);
        for (index, preset) in presets.iter().enumerate() {
            let Some(Ok(keys)) = preset
                .keys
                .as_deref()
                .map(|keys| self.check_preset(index, keys))
            else {
                continue;
            };
            self.presets.push(PresetShortcut {
                index,
                name: preset.name.clone(),
                delay: preset.delay,
                keys,
            });
        }
        self
    }

    /// The delay presets' shortcuts that work.
    #[must_use]
    pub fn presets(&self) -> &[PresetShortcut] {
        &self.presets
    }

    /// The keys of the preset at `index`, while they work.
    #[must_use]
    pub fn preset_keys(&self, index: usize) -> Option<&str> {
        self.presets
            .iter()
            .find(|preset| preset.index == index)
            .map(|preset| preset.keys.as_str())
    }

    /// Whether `keys` may become the shortcut of the delay preset at
    /// `index`, and how they are kept: they must meet the rules of every
    /// new shortcut and be free.
    ///
    /// # Errors
    ///
    /// The reason they may not.
    pub fn check_preset(&self, index: usize, keys: &str) -> Result<String, Refusal> {
        let keystroke = parse(keys).ok_or(Refusal::Unreadable)?;
        let keys = canonical(&keystroke);
        if let Some(action) = self.held_by(&keys) {
            return Err(Refusal::Taken(action));
        }
        self.free_of_presets(&keys, Some(index))?;
        self.free_of_plugins(&keys, None)?;
        meets_the_rules(&keystroke, &keys, Part::Tab, true)?;
        Ok(keys)
    }

    /// The action of the tab, the rail or the preview that has `keys`.
    pub(super) fn held_by(&self, keys: &str) -> Option<Key> {
        self.rows
            .iter()
            .find(|row| self.all_keys(row.id).contains(&keys))
            .map(|row| row.action)
    }

    /// Whether no delay preset but the one at `except` has `keys`, nor a
    /// recording of a source.
    pub(super) fn free_of_presets(&self, keys: &str, except: Option<usize>) -> Result<(), Refusal> {
        if let Some(source) = self.sources.iter().find(|source| source.keys == keys) {
            return Err(Refusal::TakenBySource(source.name.clone()));
        }
        self.presets
            .iter()
            .find(|preset| Some(preset.index) != except && preset.keys == keys)
            .map_or(Ok(()), |preset| {
                Err(Refusal::TakenByPreset(preset.name.clone()))
            })
    }

    /// Give an action whose default keys a later build moved
    /// ([`MOVED_DEFAULTS`]) spare keys when the user already has another
    /// action on the new ones, or one of their delay presets, whose keys are
    /// `presets`, so an update never takes a choice of theirs away. The spare keys count as a change of the user's: they are kept
    /// at the next save, and Reset gives the default back once it is free.
    fn make_room(&mut self, presets: &[String]) {
        for (id, [mac, others]) in MOVED_DEFAULTS {
            let id = id();
            let spares = if cfg!(target_os = "macos") {
                mac
            } else {
                others
            };
            let Some(row) = self.row(id) else { continue };
            let by_an_action = self.overrides.get(id).is_none()
                && self.rows.iter().any(|other| {
                    other.id != id && self.overrides.get(other.id) == Some(row.default.as_str())
                });
            // The keys it has now, the spare ones given above included:
            // no preset can be given keys an action has, so one that has
            // them had them first.
            let held = |keys: &str| presets.iter().any(|preset| preset == keys);
            let given = |keys: &str| keys == row.default || spares.contains(&keys);
            let by_a_preset = self.keys(id).is_some_and(|keys| given(keys) && held(keys));
            if !by_an_action && !by_a_preset {
                continue;
            }
            let spare = spares
                .iter()
                .find(|keys| !held(keys) && self.check(id, keys).is_ok());
            if let Some(spare) = spare {
                self.overrides.set(id, spare);
            }
        }
    }

    /// The shortcuts, in the order of the tab's bindings.
    #[must_use]
    pub fn rows(&self) -> &[Changeable] {
        &self.rows[..self.tab]
    }

    /// The shortcuts of `part`, in the order the page lists them, each with
    /// its place among all of them.
    pub fn rows_of(&self, part: Part) -> impl Iterator<Item = (usize, &Changeable)> {
        self.rows
            .iter()
            .enumerate()
            .filter(move |(_, row)| row.part == part)
    }

    /// The changes, as the preferences keep them.
    #[cfg(all(test, not(target_os = "macos")))]
    #[must_use]
    pub fn overrides(&self) -> &HotkeyOverrides {
        &self.overrides
    }

    /// The shortcut `id`, whatever its part.
    #[must_use]
    pub fn row(&self, id: &str) -> Option<&Changeable> {
        self.rows.iter().find(|row| row.id == id)
    }

    /// The keys `id` is bound to, the first when it has several, or `None`
    /// for an action the tab does not have or that has no keys.
    #[must_use]
    pub fn keys(&self, id: &str) -> Option<&str> {
        self.all_keys(id).first().copied()
    }

    /// Every one of the keys that work for `id`: those the user chose, or
    /// all its defaults.
    #[must_use]
    pub fn all_keys(&self, id: &str) -> Vec<&str> {
        match (self.overrides.get(id), self.row(id)) {
            (Some(keys), Some(_)) => vec![keys],
            (None, Some(row)) => row.defaults(),
            (_, None) => Vec::new(),
        }
    }

    /// Whether the user gave `id` other keys than its default.
    #[must_use]
    pub fn is_changed(&self, id: &str) -> bool {
        self.overrides.get(id).is_some()
    }

    /// Whether any shortcut was changed.
    #[must_use]
    pub fn any_changed(&self) -> bool {
        !self.overrides.is_empty()
    }

    /// Whether `keys` may become the shortcut of `id`: its own default
    /// always may, unless another action took it since; other keys must
    /// meet the rules and be free.
    ///
    /// # Errors
    ///
    /// The reason they may not.
    pub fn check(&self, id: &str, keys: &str) -> Result<(), Refusal> {
        let row = self.row(id).ok_or(Refusal::Unreadable)?;
        let keystroke = parse(keys).ok_or(Refusal::Unreadable)?;
        let keys = canonical(&keystroke);
        for other in &self.rows {
            if other.id != id && self.all_keys(other.id).contains(&keys.as_str()) {
                return Err(Refusal::Taken(other.action));
            }
        }
        self.free_of_presets(&keys, None)?;
        self.free_of_plugins(&keys, None)?;
        if row.defaults().contains(&keys.as_str()) {
            // The defaults were chosen to live with one another.
            return Ok(());
        }
        meets_the_rules(&keystroke, &keys, row.part, row.near_fields)
    }

    /// The changes once `id` is bound to `keys` alone: keys equal to its
    /// only default drop the change.
    ///
    /// # Errors
    ///
    /// Why `keys` may not become its shortcut ([`Self::check`]).
    pub fn with(&self, id: &str, keys: &str) -> Result<HotkeyOverrides, Refusal> {
        self.check(id, keys)?;
        let row = self.row(id).ok_or(Refusal::Unreadable)?;
        let keys = parse(keys).map(|keystroke| canonical(&keystroke));
        let keys = keys.ok_or(Refusal::Unreadable)?;
        let mut overrides = self.overrides.clone();
        if row.is_default(&keys) {
            overrides.remove(id);
        } else if !overrides.set(id, &keys) {
            return Err(Refusal::Unreadable);
        }
        Ok(overrides)
    }

    /// The changes once `id` has its default back.
    ///
    /// # Errors
    ///
    /// [`Refusal::Taken`] when another action now has its default keys.
    pub fn without(&self, id: &str) -> Result<HotkeyOverrides, Refusal> {
        let row = self.row(id).ok_or(Refusal::Unreadable)?;
        for keys in row.defaults() {
            self.check(id, keys)?;
        }
        let mut overrides = self.overrides.clone();
        overrides.remove(id);
        Ok(overrides)
    }
}
