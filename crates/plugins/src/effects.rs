//! The audio effects of the plugins that run, for the mixer (ADR-0449).

use std::time::Duration;

use openrecord_application::ports::plugin_effects::{EffectBlock, PluginEffects};
use openrecord_application::ports::plugin_host::{InstalledPlugin, PluginHostPort};
use openrecord_application::ports::plugin_sounds::{PluginSoundRefusal, PluginSoundSource};
use openrecord_domain::plugin::{Capability, PluginId};

use crate::compatibility::EFFECT_HOST_API;
use crate::media::MediaError;
use crate::runtime::PluginRuntime;
use crate::sounds::state_of;

/// Whether `plugin` makes an effect the mixer can use.
fn makes_an_effect(plugin: &InstalledPlugin) -> bool {
    plugin.manifest.host_api.min() >= EFFECT_HOST_API
        && plugin.granted.contains(&Capability::AudioEffect)
}

impl PluginEffects for PluginRuntime {
    fn effects(&self) -> Vec<PluginSoundSource> {
        // Without the list there is none to offer: the Plugins page says
        // why it could not be read.
        let installed = self.host().installed().unwrap_or_default();
        installed
            .into_iter()
            .filter(makes_an_effect)
            .map(|installed| PluginSoundSource {
                late: self.host().media(&installed.manifest.id).late_blocks(),
                state: state_of(installed.status),
                name: installed.manifest.name,
                plugin: installed.manifest.id,
            })
            .collect()
    }

    fn process(
        &self,
        plugin: &PluginId,
        place: u32,
        block: EffectBlock<'_>,
        patience: Duration,
    ) -> Result<(), PluginSoundRefusal> {
        let media = self.host().media(plugin);
        media
            .process_audio(
                place,
                block.sample_rate,
                block.channels,
                block.samples,
                patience,
            )
            .map_err(|error| match error {
                MediaError::Behind => PluginSoundRefusal::Behind,
                _ => PluginSoundRefusal::NotRunning,
            })
    }

    fn end(&self, plugin: &PluginId, place: u32) {
        self.host().media(plugin).end_audio(place);
    }

    fn count_late(&self, plugin: &PluginId, blocks: u64) {
        self.host().media(plugin).missed_blocks(blocks);
    }
}
