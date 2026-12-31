//! The installed effects for the graphics card, as the application asks for
//! them (ADR-0467).

use std::fs::{metadata, File};
use std::io::Read;
use std::sync::Arc;

use openrecord_application::ports::card_effects::{
    CardEffectPlugins, EffectSource, FileStamp, InstalledEffect,
};
use openrecord_application::ports::plugin_host::PluginHostPort;
use openrecord_domain::plugin::PluginKind;

use crate::card_effect::MAX_EFFECT_BYTES;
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
                described: self
                    .host()
                    .read_effect(&manifest.id)
                    .map(|effect| effect.description.clone()),
                on: on.get(&manifest.id).map(|effect| EffectSource {
                    description: effect.description.clone(),
                    shaders: effect.shaders.clone(),
                }),
                name: manifest.name,
                plugin: manifest.id,
            })
            .collect()
    }

    fn stamp(&self, file: &str) -> Option<FileStamp> {
        let found = metadata(file).ok().filter(std::fs::Metadata::is_file)?;
        Some(FileStamp {
            bytes: found.len(),
            written: found.modified().ok(),
        })
    }

    fn shader(&self, file: &str) -> Option<Arc<str>> {
        // A pipe or a device could keep it waiting for ever.
        metadata(file).ok().filter(std::fs::Metadata::is_file)?;
        let mut text = String::new();
        let file = File::open(file).ok()?;
        file.take(MAX_EFFECT_BYTES + 1)
            .read_to_string(&mut text)
            .ok()?;
        (text.len() as u64 <= MAX_EFFECT_BYTES).then(|| text.into())
    }
}
