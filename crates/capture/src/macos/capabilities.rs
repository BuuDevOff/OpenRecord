//! What this Mac offers capture (ADR-0167): its graphics cards, and whether
//! ScreenCaptureKit is there and allowed. Nothing is captured to know it.
//!
//! The port's facts name the two ways Windows captures a display; neither
//! exists here, so both are unknown. The answers for macOS are methods of
//! [`MacOsCaptureCapabilities`]. The names of the cards are never logged.

use objc2::runtime::ProtocolObject;
use objc2_metal::{MTLCopyAllDevices, MTLDevice};
use openrecord_application::ports::capture::PermissionState;
use openrecord_application::ports::system_capabilities::{
    Availability, CaptureCapabilities, Direct3d11Facts, GpuAdapter, ScreenCaptureFacts,
    NVIDIA_VENDOR,
};

use super::{permissions, MacOsCapturePort};

/// The PCI vendor ids of the makers of a Mac's cards, by the first word of
/// the name Metal gives.
const VENDORS: [(&str, u32); 4] = [
    ("Apple", 0x106B),
    ("AMD", 0x1002),
    ("Intel", 0x8086),
    ("NVIDIA", NVIDIA_VENDOR),
];

/// The macOS graphics and display capture probe.
#[derive(Debug, Clone, Copy, Default)]
pub struct MacOsCaptureCapabilities;

impl MacOsCaptureCapabilities {
    /// Whether this macOS has ScreenCaptureKit, allowed or not.
    #[must_use]
    pub fn screen_capture_kit(self) -> Availability {
        Availability::from_found(MacOsCapturePort::is_supported())
    }

    /// Where the Screen Recording permission stands. Shows nothing.
    #[must_use]
    pub fn screen_recording_permission(self) -> PermissionState {
        permissions::screen_recording()
    }

    /// Where the camera permission stands. Shows nothing.
    #[must_use]
    pub fn camera_permission(self) -> PermissionState {
        permissions::camera()
    }
}

impl CaptureCapabilities for MacOsCaptureCapabilities {
    fn adapters(&self) -> Vec<GpuAdapter> {
        MTLCopyAllDevices()
            .iter()
            .map(|device| adapter(&device))
            .collect()
    }

    fn direct3d11(&self) -> Option<Direct3d11Facts> {
        None
    }

    fn screen_capture(&self) -> ScreenCaptureFacts {
        ScreenCaptureFacts::default()
    }
}

fn adapter(device: &ProtocolObject<dyn MTLDevice>) -> GpuAdapter {
    let name = device.name().to_string();
    GpuAdapter {
        vendor_id: vendor(&name),
        // Shared with the processor on Apple silicon.
        dedicated_video_memory: if device.hasUnifiedMemory() {
            0
        } else {
            device.recommendedMaxWorkingSetSize()
        },
        name,
        software: false,
    }
}

/// The vendor of a card by its name, 0 when unknown.
fn vendor(name: &str) -> u32 {
    let first = name.split_whitespace().next().unwrap_or_default();
    VENDORS
        .iter()
        .find(|(maker, _)| *maker == first)
        .map_or(0, |(_, id)| *id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vendors_are_read_from_names() {
        assert_eq!(vendor("Apple M4 Pro"), 0x106B);
        assert_eq!(vendor("AMD Radeon Pro 5500M"), 0x1002);
        assert_eq!(vendor("Something else"), 0);
        assert_eq!(vendor(""), 0);
    }

    #[test]
    fn the_probe_answers_without_capturing_anything() {
        let probe = MacOsCaptureCapabilities;
        assert_eq!(probe.screen_capture_kit(), Availability::Available);
        assert_eq!(probe.direct3d11(), None);
        assert_eq!(probe.screen_capture(), ScreenCaptureFacts::default());
        assert!(probe.adapters().iter().all(|card| !card.name.is_empty()));
        // Reading twice asks nobody and changes nothing.
        assert_eq!(
            probe.screen_recording_permission(),
            probe.screen_recording_permission()
        );
    }
}
