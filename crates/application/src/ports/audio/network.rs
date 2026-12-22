//! Sound served on the network as a source of the engine (TASK.md 6.1x,
//! ADR-0323).
//!
//! An input of the routing names a [`NetworkSource`]. The plan gives it a
//! pseudo-endpoint read in capture mode, as it gives an application one
//! ([`applications`](super::applications)): the identifier is a hash,
//! which logs and metrics may show, and the address itself travels in the
//! reference's `name_hint`, which neither does.

use openrecord_domain::audio_routing::NetworkSource;

use super::{AudioEndpointId, AudioFlow, DeviceRef};

/// Prefix of every network pseudo-endpoint. No device backend uses it.
pub const NETWORK_ENDPOINT_PREFIX: &str = "openrecord-network:";

/// The reference a plan names `source` by.
#[must_use]
pub fn network_device(source: &NetworkSource) -> DeviceRef {
    // 64-bit FNV-1a.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in source.address().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    DeviceRef {
        flow: AudioFlow::Capture,
        id: AudioEndpointId::new(format!("{NETWORK_ENDPOINT_PREFIX}{hash:016x}")),
        name_hint: Some(source.address().to_owned()),
    }
}

/// The source `device` names, when it is a network one.
#[must_use]
pub fn network_source(device: &DeviceRef) -> Option<NetworkSource> {
    if !is_network_endpoint(&device.id) {
        return None;
    }
    NetworkSource::parse(device.name_hint.as_deref()?).ok()
}

/// Whether `id` names a network source rather than a device.
#[must_use]
pub fn is_network_endpoint(id: &AudioEndpointId) -> bool {
    id.as_str().starts_with(NETWORK_ENDPOINT_PREFIX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_source_travels_in_the_reference_and_its_identifier_says_nothing_of_it() {
        let source = NetworkSource::parse("http://192.0.2.7:8000/live.wav").unwrap();
        let device = network_device(&source);
        assert!(is_network_endpoint(&device.id));
        assert_eq!(network_source(&device), Some(source));
        assert!(!device.id.as_str().contains("192.0"));
        let other = NetworkSource::parse("http://192.0.2.7:8001/live.wav").unwrap();
        assert_ne!(network_device(&other).id, device.id);

        let device = DeviceRef {
            flow: AudioFlow::Capture,
            id: AudioEndpointId::new("{0.0.1}"),
            name_hint: Some("http://desk".into()),
        };
        assert_eq!(network_source(&device), None);
    }
}
