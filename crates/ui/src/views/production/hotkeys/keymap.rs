//! The shortcuts the user changed, put into GPUI's keymap (ADR-0160).
//!
//! GPUI 0.3's keymap only grows: [`gpui::App::clear_key_bindings`] would
//! also drop the bindings of the scenes rail, the preview, the mixer and
//! every other view. A change is therefore added on top: an
//! [`gpui::Unbind`] of the action on the keys it had, in the tab's key
//! context, then the action on its new keys. The keymap ranks a later
//! binding above an earlier one in the same context
//! (`Keymap::bindings_for_input`), so the newest choice wins and the
//! retired keys do nothing.
//!
//! Both are built with [`gpui::KeyBinding::load`], so they read keys the
//! way the user's own keystrokes are read on this system. The defaults
//! are built with `KeyBinding::new`; for their keys, letters and Escape,
//! both give the same keystroke, which [`gpui::Unbind`] compares.
//!
//! Each Production view binds the defaults again as it is made, so
//! [`bind`] puts the user's changes back on top every time.

use std::collections::HashMap;

use gpui::{App, Global, KeyBinding, Unbind};
use openrecord_application::ports::preferences::HotkeyOverrides;

use super::custom::ShortcutTable;
use crate::services::UiServices;
use crate::views::production::actions;

/// What the keymap holds for the tab's shortcuts.
struct Bound {
    /// The shortcuts with the user's changes.
    table: ShortcutTable,
    /// The keys each action is bound to in the keymap now.
    live: HashMap<&'static str, String>,
}

impl Global for Bound {}

/// The shortcuts of the tab with the user's changes. Read from the
/// preferences the first time; a store that cannot be read gives the
/// defaults.
#[must_use]
pub fn table(cx: &App) -> ShortcutTable {
    if let Some(bound) = cx.try_global::<Bound>() {
        return bound.table.clone();
    }
    let saved = cx
        .try_global::<UiServices>()
        .and_then(|services| services.preferences.hotkey_overrides().ok())
        .unwrap_or_default();
    ShortcutTable::new(&saved)
}

/// Bind the tab's shortcuts: the defaults, then the user's changes over
/// them. The Production view calls it as it is made.
pub fn bind(cx: &mut App) {
    let table = table(cx);
    cx.bind_keys(actions::bindings());
    let live = table
        .rows()
        .iter()
        .map(|row| (row.id, row.default.clone()))
        .collect();
    apply(cx, table, live);
}

/// Bind the tab's shortcuts as `overrides` says, once they are saved.
pub fn set(cx: &mut App, overrides: &HotkeyOverrides) {
    let table = ShortcutTable::new(overrides);
    let live = match cx.try_global::<Bound>() {
        Some(bound) => bound.live.clone(),
        None => {
            // Nothing was bound through `bind` yet: the keymap holds the
            // defaults, if anything.
            table
                .rows()
                .iter()
                .map(|row| (row.id, row.default.clone()))
                .collect()
        }
    };
    apply(cx, table, live);
}

/// Bring the keymap from `live` to `table`.
fn apply(cx: &mut App, table: ShortcutTable, mut live: HashMap<&'static str, String>) {
    let mut bindings = Vec::new();
    for binding in actions::bindings() {
        let id = binding.action().name();
        let (Some(want), Some(have)) = (table.keys(id), live.get(id)) else {
            continue;
        };
        if want == have {
            continue;
        }
        let context = binding.predicate();
        let retire = KeyBinding::load(
            have,
            Box::new(Unbind(id.into())),
            context.clone(),
            false,
            None,
            cx,
        );
        let bind = KeyBinding::load(
            want,
            binding.action().boxed_clone(),
            context,
            false,
            None,
            cx,
        );
        // The table only holds keys that parse; a failure keeps the old
        // keys bound.
        if let (Ok(retire), Ok(bind)) = (retire, bind) {
            bindings.push(retire);
            bindings.push(bind);
            live.insert(id, want.to_owned());
        }
    }
    cx.bind_keys(bindings);
    cx.set_global(Bound { table, live });
}
