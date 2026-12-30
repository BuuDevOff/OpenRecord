//! An effect made by a plugin, in a node's chain (ADR-0449).

use std::collections::BTreeSet;
use std::fmt;
use std::sync::{Mutex, PoisonError};

use crate::plugin::PluginId;

/// The plugin that makes an effect: its identifier, as small and `Copy`
/// as the settings of the other effects.
///
/// Each distinct identifier is kept once, until the app ends. There are as
/// many as plugins were ever named in the routing.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct PluginEffect(&'static str);

impl PluginEffect {
    /// The effect `plugin` makes.
    #[must_use]
    pub fn new(plugin: &PluginId) -> Self {
        static KNOWN: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
        let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(id) = known.get(plugin.as_str()) {
            return Self(id);
        }
        let id: &'static str = Box::leak(plugin.as_str().into());
        known.insert(id);
        Self(id)
    }

    /// The identifier of the plugin.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.0
    }

    /// The plugin. `None` never happens: the identifier came from one.
    #[must_use]
    pub fn plugin(self) -> Option<PluginId> {
        PluginId::parse(self.0).ok()
    }
}

impl fmt::Debug for PluginEffect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("PluginEffect").field(&self.0).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_routing::effects::{Effect, EffectChain, EffectError, EffectKind};

    fn plugin(id: &str) -> PluginEffect {
        PluginEffect::new(&PluginId::parse(id).unwrap())
    }

    #[test]
    fn the_same_plugin_is_the_same_effect_and_kept_once() {
        let (one, again) = (plugin("org.example.gain"), plugin("org.example.gain"));
        assert_eq!(one, again);
        assert!(std::ptr::eq(one.as_str(), again.as_str()));
        assert_ne!(one, plugin("org.example.echo"));
        assert_eq!(one.plugin(), PluginId::parse("org.example.gain").ok());
    }

    #[test]
    fn it_stands_in_a_chain_and_is_not_replaced_by_another_plugin() {
        let gain = Effect::Plugin(plugin("org.example.gain"));
        let echo = Effect::Plugin(plugin("org.example.echo"));
        assert_eq!(Effect::default_of(gain.kind()), gain);
        assert_eq!(gain.parameters(), []);
        let mut chain = EffectChain::of(&[gain]);
        assert_eq!(chain.check(), Ok(()));
        assert_eq!(chain.set_effect(0, gain), Ok(()));
        assert!(matches!(
            chain.set_effect(0, echo),
            Err(EffectError::WrongKind {
                found: EffectKind::Plugin(_),
                ..
            })
        ));
    }
}
