//! The shortcuts of the Production tab that the user may change
//! (`TASK.md` 11.7, ADR-0160), and the rules a new one must meet.
//!
//! Every binding of the tab (`actions::bindings`) may be given other keys.
//! The keys of the scenes rail, the preview, the mixer, text fields and
//! the controls stay as they are, and a new shortcut may not take them:
//! GPUI dispatches bindings before key-down listeners, so a shortcut of
//! the tab would otherwise win over them wherever the tab has the focus.
//!
//! Keys are kept in GPUI syntax, written the same way whatever the
//! system: `fn-ctrl-alt-cmd-shift-<key>`, modifiers in that order, `cmd`
//! for the platform key. The user reads them through
//! [`shortcut_label`].

use gpui::{Keystroke, OperatingSystem};
use openrecord_application::ports::preferences::{is_valid_hotkey_keys, HotkeyOverrides};

use super::groups;
use crate::views::production::actions;
use crate::views::production::scenes::keys::shortcut_label;

/// A shortcut of the Production tab the user may change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changeable {
    /// Its identifier in the preferences: the GPUI name of its action,
    /// such as `production::ToggleRecord`.
    pub id: &'static str,
    /// What it does, as the Hotkeys page names it.
    pub action: &'static str,
    /// Its keys in this build, in GPUI syntax.
    pub default: String,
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
    let [production, _, _] = groups();
    actions::bindings()
        .iter()
        .map(|binding| {
            let default = binding
                .keystrokes()
                .iter()
                .map(|keystroke| canonical(keystroke.inner()))
                .collect::<Vec<_>>()
                .join(" ");
            let label = shortcut_label(&default);
            let id = binding.action().name();
            let action = production
                .hotkeys
                .iter()
                .find(|row| row.keys == [label.as_str()])
                .map_or(id, |row| row.action);
            Changeable {
                id,
                action,
                default,
            }
        })
        .collect()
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
    /// No Ctrl, Alt or Cmd and not a function key: it would catch typing.
    NeedsModifier,
    /// The Windows or Super key, which the system keeps.
    SystemKey,
    /// Select all, copy, cut or paste in a text field: the secondary key
    /// with A, C, X or V, without Shift or Alt (`text_input/keys.rs`).
    TextEditing,
    /// Another shortcut, named here, has these keys.
    Taken(&'static str),
}

impl Refusal {
    /// What the page says when `keys` (as the user reads them) are
    /// refused.
    #[must_use]
    pub fn sentence(&self, keys: &str) -> String {
        match self {
            Self::Unreadable => format!("{keys} cannot be kept as a shortcut. Try other keys."),
            Self::ControlKey => format!(
                "{keys} stays with the controls: Tab, Enter, Space, Escape, the arrows and the editing keys are not given to shortcuts."
            ),
            Self::NeedsModifier => {
                if cfg!(target_os = "macos") {
                    format!("{keys} would catch typing. Hold Cmd or Control with it, or use a function key.")
                } else {
                    format!("{keys} would catch typing. Hold Ctrl or Alt with it, or use a function key.")
                }
            }
            Self::SystemKey => format!("{keys} belongs to the system. Use Ctrl or Alt instead."),
            Self::TextEditing => {
                format!("{keys} selects, copies, cuts or pastes in text fields. Try other keys.")
            }
            Self::Taken(action) => format!(
                "{keys} is taken by \"{action}\". Choose other keys, or change that shortcut first."
            ),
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

/// Whether `key` is F1 to F24.
fn is_function_key(key: &str) -> bool {
    key.strip_prefix('f')
        .and_then(|number| number.parse::<u8>().ok())
        .is_some_and(|number| (1..=24).contains(&number))
        && !key.starts_with("f0")
}

/// The rule every new shortcut meets, whatever else is bound: why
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

/// The shortcuts of the tab with the user's changes: what each action is
/// bound to, and the checks a change goes through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutTable {
    rows: Vec<Changeable>,
    overrides: HotkeyOverrides,
}

impl ShortcutTable {
    /// Every action on its default keys.
    #[must_use]
    pub fn defaults() -> Self {
        Self {
            rows: changeable(),
            overrides: HotkeyOverrides::new(),
        }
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
            if keys != row.default {
                table.overrides.set(row.id, &keys);
            }
        }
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

    /// The shortcuts, in the order of the tab's bindings.
    #[must_use]
    pub fn rows(&self) -> &[Changeable] {
        &self.rows
    }

    /// The changes, as the preferences keep them.
    #[cfg(all(test, not(target_os = "macos")))]
    #[must_use]
    pub fn overrides(&self) -> &HotkeyOverrides {
        &self.overrides
    }

    fn row(&self, id: &str) -> Option<&Changeable> {
        self.rows.iter().find(|row| row.id == id)
    }

    /// The keys `id` is bound to, or `None` for an action the tab does
    /// not have.
    #[must_use]
    pub fn keys(&self, id: &str) -> Option<&str> {
        let row = self.row(id)?;
        Some(self.overrides.get(id).unwrap_or(&row.default))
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
            if other.id != id && self.keys(other.id) == Some(keys.as_str()) {
                return Err(Refusal::Taken(other.action));
            }
        }
        if keys == row.default {
            // The defaults were chosen to live with the rail's and the
            // preview's keys, whose deeper key contexts win over the tab's.
            return Ok(());
        }
        if let Some(refusal) = rule(&keystroke) {
            return Err(refusal);
        }
        let label = shortcut_label(&keys);
        let [_, rail, preview] = groups();
        for row in rail.hotkeys.iter().chain(&preview.hotkeys) {
            if row.keys.contains(&label) {
                return Err(Refusal::Taken(row.action));
            }
        }
        Ok(())
    }

    /// The changes once `id` is bound to `keys`: keys equal to its
    /// default drop the change.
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
        if keys == row.default {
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
        self.with(id, &row.default)
    }
}
