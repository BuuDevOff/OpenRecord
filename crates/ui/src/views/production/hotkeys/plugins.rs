//! The shortcuts the user gives the actions of plugins (ADR-0462).
//!
//! An action has none until the user chooses one, on the Hotkeys page. Its
//! keys meet the rules of every shortcut of the tab, and are taken neither
//! from them nor from a delay preset. They work in every program at once:
//! [`super::background`] registers them with the system, and
//! [`super::keymap`] binds them in the window too, for a system that has no
//! such shortcuts.
//!
//! The actions come and go with their plugins. The keys of one that is not
//! offered now are kept, bound to nothing and free for other programs.

use gpui::{Action, App, Global, KeyBinding, SharedString, Task, Unbind};
use openrecord_application::ports::preferences::PluginHotkeys;
use openrecord_application::services::plugin_actions::{ActionId, PluginAction};

use super::custom::{canonical, meets_the_rules, parse, Refusal, ShortcutTable};
use super::keymap;
use super::parts::Part;
use crate::locale::language;
use crate::services::UiServices;

/// Ask a plugin for one of its actions.
#[derive(Debug, Clone, PartialEq, Eq, Action)]
#[action(namespace = production, no_json)]
pub struct AskPlugin {
    /// The action, as [`ActionId`] writes it.
    pub id: SharedString,
}

/// An action whose shortcut works.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginShortcut {
    /// The action, as [`ActionId`] writes it.
    pub id: SharedString,
    /// The name of its plugin.
    pub plugin: String,
    /// What the user reads, in the language it was bound in.
    pub label: String,
    /// Its keys, in GPUI syntax.
    pub keys: String,
}

/// The actions offered now and the keys the user gave.
struct Followed {
    offered: Vec<PluginAction>,
    saved: PluginHotkeys,
    /// The keys in the keymap now, and what they ask for.
    live: Vec<(String, SharedString)>,
    _follow: Task<()>,
}

impl Global for Followed {}

/// Follow the actions the plugins offer, from the first call on.
pub(super) fn follow(cx: &mut App) {
    if cx.has_global::<Followed>() {
        return;
    }
    let Some(services) = cx.try_global::<UiServices>() else {
        return;
    };
    let actions = services.plugin_actions.clone();
    let saved = services.preferences.plugin_hotkeys().unwrap_or_default();
    // Before they are read: a change since is told.
    let mut watch = actions.watch();
    let offered = actions.all();
    let task = cx.spawn(async move |cx| {
        while watch.changed().await {
            cx.update(|cx| {
                let offered = cx.global::<UiServices>().plugin_actions.all();
                cx.global_mut::<Followed>().offered = offered;
                keymap::bind_again(cx);
            });
        }
    });
    cx.set_global(Followed {
        offered,
        saved,
        live: Vec::new(),
        _follow: task,
    });
}

/// The actions the user can ask for now.
#[must_use]
pub fn offered(cx: &App) -> Vec<PluginAction> {
    cx.try_global::<Followed>()
        .map_or_else(Vec::new, |followed| followed.offered.clone())
}

/// The keys the user gave to the actions of plugins, whether they work or
/// not.
#[must_use]
pub fn saved(cx: &App) -> PluginHotkeys {
    cx.try_global::<Followed>()
        .map_or_else(PluginHotkeys::default, |followed| followed.saved.clone())
}

/// Bind the actions of plugins as `saved` says, once it is saved.
pub fn set(cx: &mut App, saved: &PluginHotkeys) {
    follow(cx);
    if cx.has_global::<Followed>() {
        cx.global_mut::<Followed>().saved = saved.clone();
        keymap::bind_again(cx);
    }
}

/// `table` with the shortcuts of the actions offered now.
pub(super) fn add_to(table: ShortcutTable, cx: &App) -> ShortcutTable {
    match cx.try_global::<Followed>() {
        Some(followed) => table.with_plugins(&followed.offered, &followed.saved, language(cx)),
        None => table,
    }
}

/// Bring the keymap to the shortcuts of `table`; `load` makes a binding of
/// the tab.
pub(super) fn apply(
    cx: &mut App,
    table: &ShortcutTable,
    load: impl Fn(&App, &str, Box<dyn Action>) -> Option<KeyBinding>,
) {
    let Some(followed) = cx.try_global::<Followed>() else {
        return;
    };
    let wanted: Vec<(String, SharedString)> = table
        .plugins()
        .iter()
        .map(|one| (one.keys.clone(), one.id.clone()))
        .collect();
    if followed.live == wanted {
        return;
    }
    let mut bindings = Vec::new();
    for (keys, _) in followed.live.iter().filter(|kept| !wanted.contains(kept)) {
        let retire = Unbind(AskPlugin::name_for_type().into());
        bindings.extend(load(cx, keys, Box::new(retire)));
    }
    for (keys, id) in wanted.iter().filter(|new| !followed.live.contains(new)) {
        bindings.extend(load(cx, keys, Box::new(AskPlugin { id: id.clone() })));
    }
    cx.bind_keys(bindings);
    cx.global_mut::<Followed>().live = wanted;
}

/// Ask for the action `id`; `None` when it names none of a plugin, else
/// whether it was handed on.
pub fn ask(id: &str, cx: &App) -> Option<bool> {
    let id = ActionId::parse(id)?;
    let services = cx.try_global::<UiServices>()?;
    Some(services.plugin_actions.press(&id))
}

impl ShortcutTable {
    /// The table with the keys `saved` for the actions `offered`, those that
    /// pass the checks, in place of those it had.
    #[must_use]
    pub fn with_plugins(
        mut self,
        offered: &[PluginAction],
        saved: &PluginHotkeys,
        language: crate::locale::Language,
    ) -> Self {
        self.plugins.clear();
        for action in offered {
            let id = action.id.to_string();
            let keys = saved.get(&id).map(|keys| self.check_plugin(&id, keys));
            if let Some(Ok(keys)) = keys {
                self.plugins.push(PluginShortcut {
                    id: id.into(),
                    plugin: action.plugin_name.clone(),
                    label: action.label.in_language(language.code()).to_owned(),
                    keys,
                });
            }
        }
        self
    }

    /// The shortcuts of the actions of plugins that work.
    #[must_use]
    pub fn plugins(&self) -> &[PluginShortcut] {
        &self.plugins
    }

    /// Whether `keys` may become the shortcut of the action `id` of a
    /// plugin, and how they are kept.
    ///
    /// # Errors
    ///
    /// The reason they may not.
    pub fn check_plugin(&self, id: &str, keys: &str) -> Result<String, Refusal> {
        let keystroke = parse(keys).ok_or(Refusal::Unreadable)?;
        let keys = canonical(&keystroke);
        let has = |row: &&super::Changeable| self.all_keys(row.id).contains(&keys.as_str());
        if let Some(row) = self.all_rows().iter().find(has) {
            return Err(Refusal::Taken(row.action));
        }
        self.free_of_presets(&keys, None)?;
        self.free_of_plugins(&keys, Some(id))?;
        meets_the_rules(&keystroke, &keys, Part::Tab, true)?;
        Ok(keys)
    }

    /// Whether no action of a plugin but `except` has `keys`.
    pub(super) fn free_of_plugins(&self, keys: &str, except: Option<&str>) -> Result<(), Refusal> {
        self.plugins
            .iter()
            .find(|one| Some(one.id.as_ref()) != except && one.keys == keys)
            .map_or(Ok(()), |one| {
                Err(Refusal::TakenByPlugin {
                    plugin: one.plugin.clone(),
                    action: one.label.clone(),
                })
            })
    }
}
