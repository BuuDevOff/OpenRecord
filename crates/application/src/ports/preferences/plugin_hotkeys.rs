//! The shortcuts the user gave the actions of plugins (ADR-0462).
//!
//! They are kept apart from the shortcuts of Open Record: those of a plugin
//! that is off stay, and there may be more of them than Open Record has
//! actions.

use std::collections::BTreeMap;

use openrecord_domain::plugin::settings::is_setting_key;
use openrecord_domain::plugin::PluginId;

use super::is_valid_hotkey_keys;

/// The most shortcuts kept for the actions of plugins.
pub const MAX_PLUGIN_HOTKEYS: usize = 256;

/// The keys of each action, in GPUI syntax, by its identifier
/// (`org.example.timer:start`). Two actions may have the same keys: their
/// plugins may never run together, and the interface binds the first.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PluginHotkeys {
    keys: BTreeMap<String, String>,
}

/// Whether `id` names an action of a plugin.
fn is_action(id: &str) -> bool {
    id.split_once(':')
        .is_some_and(|(plugin, action)| PluginId::parse(plugin).is_ok() && is_setting_key(action))
}

impl PluginHotkeys {
    /// The keys of `id`, if the user gave it some.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&str> {
        self.keys.get(id).map(String::as_str)
    }

    /// Give `keys` to `id`. `false`, changing nothing, when either is not
    /// valid or [`MAX_PLUGIN_HOTKEYS`] others have some.
    pub fn set(&mut self, id: &str, keys: &str) -> bool {
        let room = self.keys.contains_key(id) || self.keys.len() < MAX_PLUGIN_HOTKEYS;
        let good = room && is_action(id) && is_valid_hotkey_keys(keys);
        if good {
            self.keys.insert(id.to_owned(), keys.to_owned());
        }
        good
    }

    /// Take the keys of `id` away.
    pub fn remove(&mut self, id: &str) {
        self.keys.remove(id);
    }

    /// Every action with its keys, by identifier.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.keys
            .iter()
            .map(|(id, keys)| (id.as_str(), keys.as_str()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_kept_for_actions_of_plugins_alone_and_within_bounds() {
        let mut kept = PluginHotkeys::default();
        assert!(kept.set("org.my-example.timer:start", "ctrl-alt-1"));
        assert_eq!(kept.get("org.my-example.timer:start"), Some("ctrl-alt-1"));
        for (id, keys) in [
            ("production::ToggleRecord", "f9"),
            ("org.example.timer", "f9"),
            ("org.example.timer:", "f9"),
            ("org.example.timer:start", ""),
            ("org.example.timer:start", "ctrl a"),
        ] {
            assert!(!kept.set(id, keys), "{id} {keys}");
        }
        for n in 1..MAX_PLUGIN_HOTKEYS {
            assert!(kept.set(&format!("a.b:x{n}"), "f9"));
        }
        assert!(!kept.set("a.b:more", "f9"));
        assert!(kept.set("a.b:x1", "f8"), "one that has some already");
        kept.remove("a.b:x1");
        assert_eq!(kept.iter().count(), MAX_PLUGIN_HOTKEYS - 1);
    }
}
