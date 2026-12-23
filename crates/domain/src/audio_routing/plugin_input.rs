//! The sound of a plugin as an input of the routing (ADR-0342).

use super::model::InputKind;
use crate::plugin::PluginId;

/// The name of the one sound a plugin gives. Another name is kept, as a
/// later version may have written it, and stays silent.
pub const PLUGIN_SOUND: &str = "main";

impl InputKind {
    /// The input that plays the sound of `plugin`.
    #[must_use]
    pub fn of_plugin(plugin: &PluginId) -> Self {
        Self::Plugin {
            plugin: plugin.as_str().to_owned(),
            source: PLUGIN_SOUND.to_owned(),
        }
    }

    /// The plugin whose sound this input plays; `None` for another kind,
    /// and for a plugin input this build cannot play.
    #[must_use]
    pub fn played_plugin(&self) -> Option<PluginId> {
        match self {
            Self::Plugin { plugin, source } if source == PLUGIN_SOUND => {
                PluginId::parse(plugin).ok()
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sound_of_a_plugin_is_played_and_another_name_is_not() {
        let plugin = PluginId::parse("org.example.tone").unwrap();
        let input = InputKind::of_plugin(&plugin);
        assert_eq!(input.played_plugin(), Some(plugin));
        assert!(input.is_played());
        for (plugin, source) in [
            ("org.example.tone", "second"),
            ("not an identifier", PLUGIN_SOUND),
        ] {
            let input = InputKind::Plugin {
                plugin: plugin.into(),
                source: source.into(),
            };
            assert_eq!(input.played_plugin(), None);
            assert!(!input.is_played());
        }
        assert_eq!(InputKind::DefaultCapture.played_plugin(), None);
    }
}
