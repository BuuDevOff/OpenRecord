//! The sound of a plugin as a source of the engine (ADR-0342).
//!
//! The plan gives an input that plays a plugin a pseudo-endpoint read in
//! capture mode, as it gives a [`network`](super::network) sound one. The
//! identifier holds the plugin's own, which logs name already.

use openrecord_domain::plugin::PluginId;

use super::{AudioEndpointId, AudioFlow, DeviceRef};

/// Prefix of every plugin pseudo-endpoint. No device backend uses it.
pub const PLUGIN_ENDPOINT_PREFIX: &str = "openrecord-plugin:";

/// The reference a plan names the sound of `plugin` by.
#[must_use]
pub fn plugin_device(plugin: &PluginId) -> DeviceRef {
    DeviceRef {
        flow: AudioFlow::Capture,
        id: AudioEndpointId::new(format!("{PLUGIN_ENDPOINT_PREFIX}{plugin}")),
        name_hint: None,
    }
}

/// The plugin whose sound `id` names, when it names one.
#[must_use]
pub fn plugin_of_endpoint(id: &AudioEndpointId) -> Option<PluginId> {
    PluginId::parse(id.as_str().strip_prefix(PLUGIN_ENDPOINT_PREFIX)?).ok()
}

/// Whether `id` names a plugin's sound rather than a device.
#[must_use]
pub fn is_plugin_endpoint(id: &AudioEndpointId) -> bool {
    id.as_str().starts_with(PLUGIN_ENDPOINT_PREFIX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plugin_travels_in_the_reference() {
        let plugin = PluginId::parse("org.example.tone").unwrap();
        let device = plugin_device(&plugin);
        assert!(is_plugin_endpoint(&device.id));
        assert_eq!(plugin_of_endpoint(&device.id), Some(plugin));
        assert_eq!(plugin_of_endpoint(&AudioEndpointId::new("{0.0.1}")), None);
    }
}
