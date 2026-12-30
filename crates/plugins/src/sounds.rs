//! The sound of the plugins that run, for the audio engine (ADR-0342).

use openrecord_application::ports::plugin_host::{InstalledPlugin, PluginHostPort, PluginStatus};
use openrecord_application::ports::plugin_sounds::{
    PluginSoundBlock, PluginSoundRefusal, PluginSoundSource, PluginSoundState, PluginSounds,
};
use openrecord_domain::plugin::{Capability, PluginId};

use crate::compatibility::SOUND_HOST_API;
use crate::media::MediaError;
use crate::runtime::PluginRuntime;

/// Whether `plugin` is one Open Record asks for sound.
fn provides_sound(plugin: &InstalledPlugin) -> bool {
    plugin.manifest.host_api.min() >= SOUND_HOST_API
        && plugin.granted.contains(&Capability::AudioSource)
}

pub(crate) const fn state_of(status: PluginStatus) -> PluginSoundState {
    match status {
        PluginStatus::Running => PluginSoundState::Running,
        PluginStatus::Starting => PluginSoundState::Starting,
        PluginStatus::Disabled | PluginStatus::NotStarted => PluginSoundState::Off,
        PluginStatus::Faulted { .. } | PluginStatus::Quarantined => PluginSoundState::Stopped,
    }
}

impl PluginSounds for PluginRuntime {
    fn sources(&self) -> Vec<PluginSoundSource> {
        // Without the list there is none to offer: the Plugins page says
        // why it could not be read.
        self.host()
            .installed()
            .unwrap_or_default()
            .into_iter()
            .filter(provides_sound)
            .map(|installed| PluginSoundSource {
                late: self.host().media(&installed.manifest.id).missed_sounds(),
                state: state_of(installed.status),
                name: installed.manifest.name,
                plugin: installed.manifest.id,
            })
            .collect()
    }

    fn ask(&self, plugin: &PluginId, ms: u32) -> Result<u64, PluginSoundRefusal> {
        let asked = self.host().media(plugin).want_sound(ms);
        asked.map_err(|error| match error {
            MediaError::Behind => PluginSoundRefusal::Behind,
            _ => PluginSoundRefusal::NotRunning,
        })
    }

    fn take(
        &self,
        plugin: &PluginId,
        number: u64,
    ) -> Result<Option<PluginSoundBlock>, PluginSoundRefusal> {
        match self.host().media(plugin).take_sound(number) {
            Ok(sound) => Ok(sound.map(|sound| PluginSoundBlock {
                sample_rate: sound.sample_rate,
                channels: sound.channels,
                samples: sound.samples,
            })),
            Err(_) => Err(PluginSoundRefusal::NotRunning),
        }
    }

    fn count_late(&self, plugin: &PluginId) {
        self.host().media(plugin).missed_sound();
    }
}
