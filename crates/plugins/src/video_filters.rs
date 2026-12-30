//! The video filters of the plugins that run, for the sources of the scenes
//! (ADR-0451).

use std::time::Duration;

use openrecord_application::ports::plugin_filters::{FilterRefusal, PluginFilters, RgbaPicture};
use openrecord_application::ports::plugin_host::{InstalledPlugin, PluginHostPort};
use openrecord_application::ports::plugin_sounds::PluginSoundSource;
use openrecord_domain::plugin::{Capability, PluginId};

use crate::compatibility::FILTER_HOST_API;
use crate::media::MediaError;
use crate::runtime::PluginRuntime;
use crate::sounds::state_of;

/// Whether `plugin` is a filter a source can have.
fn filters_pictures(plugin: &InstalledPlugin) -> bool {
    plugin.manifest.host_api.min() >= FILTER_HOST_API
        && plugin.granted.contains(&Capability::VideoFilter)
}

impl PluginFilters for PluginRuntime {
    fn filters(&self) -> Vec<PluginSoundSource> {
        // Without the list there is none to offer: the Plugins page says
        // why it could not be read.
        let installed = self.host().installed().unwrap_or_default();
        installed
            .into_iter()
            .filter(filters_pictures)
            .map(|installed| PluginSoundSource {
                late: self.host().media(&installed.manifest.id).late_filters(),
                state: state_of(installed.status),
                name: installed.manifest.name,
                plugin: installed.manifest.id,
            })
            .collect()
    }

    fn filtering(&self, plugin: &PluginId) -> Option<u64> {
        self.host().media(plugin).filtering()
    }

    fn filter(
        &self,
        plugin: &PluginId,
        place: u32,
        picture: RgbaPicture,
        time: Duration,
        patience: Duration,
    ) -> Result<RgbaPicture, FilterRefusal> {
        let RgbaPicture {
            width,
            height,
            rgba,
        } = picture;
        let media = self.host().media(plugin);
        let filtered = media.filter_picture(place, (width, height), rgba, time, patience);
        filtered
            .map(|rgba| RgbaPicture {
                width,
                height,
                rgba,
            })
            .map_err(|error| match error {
                MediaError::Behind => FilterRefusal::Behind,
                _ => FilterRefusal::NotRunning,
            })
    }

    fn end_filter(&self, plugin: &PluginId, place: u32) {
        self.host().media(plugin).end_filter(place);
    }

    fn count_late_filter(&self, plugin: &PluginId) {
        self.host().media(plugin).missed_filter();
    }
}
