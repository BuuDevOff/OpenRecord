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
//! The keys of the scenes rail and the preview follow the same table
//! ([`parts`], ADR-0345).
//!
//! Both are built with [`gpui::KeyBinding::load`], so they read keys the
//! way the user's own keystrokes are read on this system. The defaults
//! are built with `KeyBinding::new`; for their keys, letters and Escape,
//! both give the same keystroke, which [`gpui::Unbind`] compares.
//!
//! The shortcuts the user gave their delay presets (ADR-0302) are bound
//! the same way: one [`ApplyDelayPreset`] each, carrying the delay, with
//! no default to go back to.
//!
//! Each Production view binds the defaults again as it is made, so
//! [`bind`] puts the user's changes back on top every time.
//!
//! The controls name the keys that work now: their tooltips, status hints
//! and `aria-keyshortcuts` read [`shown`], and the views that draw them
//! redraw through [`observe`] when a change is bound.

use std::collections::HashMap;

use gpui::{Action as _, App, Context, Global, KeyBinding, SharedString, Subscription, Unbind};
use openrecord_application::ports::preferences::{HotkeyOverrides, UserDelayPreset};

use super::custom::ShortcutTable;
use super::{parts, plugins, sources};
use crate::locale::{language, Language};
use crate::services::UiServices;
use crate::views::production::actions::{
    self, ApplyDelayPreset, Shortcut, ToggleSourceRecording, KEY_CONTEXT,
};
use crate::views::production::scenes::keys::{aria_shortcut, shortcut_label_in};

/// What the keymap holds for the tab's shortcuts.
struct Bound {
    /// The shortcuts with the user's changes.
    table: ShortcutTable,
    /// The keys each action is bound to in the keymap now.
    live: HashMap<&'static str, String>,
    /// The keys each shortcut is named by now, by its default keys, in
    /// each language, so that drawing a control formats nothing.
    shown: HashMap<String, [ShownKeys; Language::ALL.len()]>,
    /// The user's delay presets, as last saved.
    presets: Vec<UserDelayPreset>,
    /// The preset shortcuts in the keymap now: keys and seconds.
    live_presets: Vec<(String, u32)>,
    /// Those of the recordings of sources: keys and identifier.
    live_sources: Vec<(String, u64)>,
}

/// The keys of a shortcut as the controls name them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownKeys {
    /// As the user reads them: `"Ctrl+Alt+R"`.
    pub label: SharedString,
    /// As `aria-keyshortcuts` reads them: `"Control+Alt+R"`.
    pub aria: SharedString,
}

impl ShownKeys {
    /// `keys`, in GPUI syntax, named for the user in `language` and for
    /// screen readers.
    fn of(keys: &str, language: Language) -> Self {
        Self {
            label: shortcut_label_in(keys, language).into(),
            aria: aria_shortcut(keys).into(),
        }
    }

    /// The written-out default of `shortcut`.
    fn default_of(shortcut: Shortcut, language: Language) -> Self {
        Self {
            label: match language {
                Language::English => SharedString::new_static(shortcut.label),
                Language::French | Language::Portuguese => {
                    shortcut_label_in(shortcut.keys, language).into()
                }
            },
            aria: SharedString::new_static(shortcut.aria),
        }
    }
}

/// The keys `shortcut` works with now: the user's, once a change is bound,
/// else its default; named in the language of the moment.
#[must_use]
pub fn shown(cx: &App, shortcut: Shortcut) -> ShownKeys {
    let language = language(cx);
    cx.try_global::<Bound>()
        .and_then(|bound| bound.shown.get(shortcut.keys))
        .and_then(|named| {
            let index = Language::ALL.iter().position(|each| *each == language)?;
            named.get(index).cloned()
        })
        .unwrap_or_else(|| ShownKeys::default_of(shortcut, language))
}

/// The keys that apply the delay preset at `index`, while they work.
#[must_use]
pub fn shown_preset(cx: &App, index: usize) -> Option<ShownKeys> {
    cx.try_global::<Bound>()
        .and_then(|bound| bound.table.preset_keys(index))
        .map(|keys| ShownKeys::of(keys, language(cx)))
}

/// Redraw the view of `cx` whenever the tab's shortcuts are bound anew,
/// so that the keys its controls name follow the change.
pub fn observe<V: 'static>(cx: &mut Context<'_, V>) -> Subscription {
    cx.observe_global::<Bound>(|_, cx| cx.notify())
}

/// Call `changed` on the entity of `cx` whenever the tab's shortcuts are
/// bound anew.
pub fn on_change<V: 'static>(
    cx: &mut Context<'_, V>,
    changed: impl Fn(&mut V, &mut Context<'_, V>) + 'static,
) -> Subscription {
    cx.observe_global::<Bound>(changed)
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
    let table = ShortcutTable::new(&saved)
        .with_presets(&presets(cx))
        .with_sources(&sources::kept(cx));
    plugins::add_to(table, cx)
}

/// What `read` finds in the shortcuts with the user's changes, without a
/// copy of them.
pub(super) fn read<R>(cx: &App, read: impl FnOnce(&ShortcutTable) -> R) -> R {
    match cx.try_global::<Bound>() {
        Some(bound) => read(&bound.table),
        None => read(&table(cx)),
    }
}

/// The user's delay presets: those last bound, else the saved ones.
fn presets(cx: &App) -> Vec<UserDelayPreset> {
    if let Some(bound) = cx.try_global::<Bound>() {
        return bound.presets.clone();
    }
    cx.try_global::<UiServices>()
        .and_then(|services| services.preferences.delay_preferences().ok().flatten())
        .map_or_else(Vec::new, |settings| settings.presets)
}

/// Bind the tab's shortcuts: the defaults, then the user's changes over
/// them. The Production view calls it as it is made.
pub fn bind(cx: &mut App) {
    plugins::follow(cx);
    let table = table(cx);
    cx.bind_keys(actions::bindings());
    let live = table
        .rows()
        .iter()
        .map(|row| (row.id, row.default.clone()))
        .collect();
    let presets = presets(cx);
    apply(cx, table, live, presets, &[]);
}

/// Bind the tab's shortcuts as `overrides` says, once they are saved.
pub fn set(cx: &mut App, overrides: &HotkeyOverrides) {
    let presets = presets(cx);
    let table = ShortcutTable::new(overrides)
        .with_presets(&presets)
        .with_sources(&sources::kept(cx));
    let table = plugins::add_to(table, cx);
    rebind(cx, table, presets);
}

/// Bind the shortcuts of the user's delay `presets`, once they are saved:
/// the keys of a preset that has none any more, or that was deleted, do
/// nothing.
pub fn set_presets(cx: &mut App, presets: &[UserDelayPreset]) {
    let table = plugins::add_to(table(cx).with_presets(presets), cx);
    rebind(cx, table, presets.to_vec());
}

/// Bind the shortcuts of the recordings of sources as they are kept now.
pub fn set_sources(cx: &mut App) {
    let table = table(cx).with_sources(&sources::kept(cx));
    let table = plugins::add_to(table, cx);
    let presets = presets(cx);
    rebind(cx, table, presets);
}

/// Bind the shortcuts again, as the actions of the plugins changed or their
/// keys did.
pub(super) fn bind_again(cx: &mut App) {
    let table = plugins::add_to(table(cx), cx);
    let presets = presets(cx);
    rebind(cx, table, presets);
}

/// The bindings that bring those of the recordings of sources from `live` to
/// `wanted`.
fn source_bindings(cx: &App, live: &[(String, u64)], wanted: &[(String, u64)]) -> Vec<KeyBinding> {
    let gone = live.iter().filter(|kept| !wanted.contains(kept));
    let retire = || Box::new(Unbind(ToggleSourceRecording::name_for_type().into()));
    let new = wanted.iter().filter(|new| !live.contains(new));
    gone.filter_map(|(keys, _)| load(cx, keys, retire()))
        .chain(
            new.filter_map(|(keys, id)| {
                load(cx, keys, Box::new(ToggleSourceRecording { id: *id }))
            }),
        )
        .collect()
}

/// Bring the keymap from what it holds to `table`.
fn rebind(cx: &mut App, table: ShortcutTable, presets: Vec<UserDelayPreset>) {
    let (live, live_presets) = if let Some(bound) = cx.try_global::<Bound>() {
        (bound.live.clone(), bound.live_presets.clone())
    } else {
        // Nothing was bound through `bind` yet: the keymap holds the
        // defaults, if anything.
        let defaults = table
            .rows()
            .iter()
            .map(|row| (row.id, row.default.clone()))
            .collect();
        (defaults, Vec::new())
    };
    apply(cx, table, live, presets, &live_presets);
}

/// `keys` bound to `action` in the tab, when they parse.
fn load(cx: &App, keys: &str, action: Box<dyn gpui::Action>) -> Option<KeyBinding> {
    let context = gpui::KeyBindingContextPredicate::parse(KEY_CONTEXT).ok()?;
    KeyBinding::load(keys, action, Some(context.into()), false, None, cx).ok()
}

/// Bring the keymap from `live` and `live_presets` to `table`.
fn apply(
    cx: &mut App,
    table: ShortcutTable,
    mut live: HashMap<&'static str, String>,
    presets: Vec<UserDelayPreset>,
    live_presets: &[(String, u32)],
) {
    let live_sources = cx
        .try_global::<Bound>()
        .map_or_else(Vec::new, |bound| bound.live_sources.clone());
    let sources: Vec<(String, u64)> = table
        .sources
        .iter()
        .map(|source| (source.keys.clone(), source.id.get()))
        .collect();
    let mut bindings = source_bindings(cx, &live_sources, &sources);
    let wanted: Vec<(String, u32)> = table
        .presets()
        .iter()
        .map(|preset| (preset.keys.clone(), preset.delay.seconds()))
        .collect();
    for gone in live_presets.iter().filter(|kept| !wanted.contains(kept)) {
        let retire = Unbind(ApplyDelayPreset::name_for_type().into());
        bindings.extend(load(cx, &gone.0, Box::new(retire)));
    }
    for (keys, seconds) in wanted.iter().filter(|new| !live_presets.contains(new)) {
        let apply = ApplyDelayPreset { seconds: *seconds };
        bindings.extend(load(cx, keys, Box::new(apply)));
    }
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
    parts::apply(cx, &table, false);
    plugins::apply(cx, &table, load);
    let shown = table
        .rows()
        .iter()
        .map(|row| {
            let keys = live.get(row.id).unwrap_or(&row.default);
            let named = Language::ALL.map(|language| ShownKeys::of(keys, language));
            (row.default.clone(), named)
        })
        .collect();
    cx.set_global(Bound {
        table,
        live,
        shown,
        presets,
        live_presets: wanted,
        live_sources: sources,
    });
}
