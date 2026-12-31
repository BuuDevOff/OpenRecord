//! The installed effects for the graphics card, as the application asks for
//! them (ADR-0467).

use openrecord_application::ports::card_effects::{
    CardEffectPlugins, EffectSource, InstalledEffect,
};
use openrecord_application::ports::plugin_host::PluginHostPort;
use openrecord_domain::plugin::PluginKind;

use crate::runtime::PluginRuntime;

impl CardEffectPlugins for PluginRuntime {
    fn card_effects(&self) -> Vec<InstalledEffect> {
        // Without the list there is none to offer: the Plugins page says
        // why it could not be read.
        let installed = self.installed().unwrap_or_default();
        let on = self.host().card_effects_on();
        installed
            .into_iter()
            .map(|plugin| plugin.manifest)
            .filter(|manifest| manifest.kind == PluginKind::Effect)
            .map(|manifest| InstalledEffect {
                on: on.get(&manifest.id).map(|effect| EffectSource {
                    description: effect.description.clone(),
                    shaders: effect.shaders.clone(),
                }),
                name: manifest.name,
                plugin: manifest.id,
            })
            .collect()
    }
}
