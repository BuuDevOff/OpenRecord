//! Linux and macOS: the capture of the system, in CPU memory.

use std::sync::Arc;

use openrecord_application::ports::capture::{RegionCapturePort, VideoCapturePort};
use openrecord_media_core::MediaClock;

use crate::recording::graphics::Device;

/// What captures the displays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::recording) struct DisplayBackend;

impl DisplayBackend {
    /// The backend of a test, which captures nothing.
    #[cfg(test)]
    pub(in crate::recording) const IN_TESTS: Self = Self;

    /// The backend of this system.
    pub(in crate::recording) const fn of_system() -> Self {
        Self
    }

    /// The name logs give it.
    #[allow(clippy::unused_self)] // As on Windows, where there are two.
    pub(in crate::recording) const fn name(self) -> &'static str {
        crate::display_capture::NAME
    }

    /// A port of this backend stamping frames on `clock`.
    #[allow(clippy::unused_self)] // As on Windows, where there are two.
    pub(in crate::recording) fn port(
        self,
        clock: &Arc<dyn MediaClock>,
        _device: Option<&Arc<Device>>,
    ) -> Box<dyn VideoCapturePort> {
        crate::display_capture::port(clock)
    }

    /// The region capture of this backend (ADR-0107, ADR-0196).
    #[allow(clippy::unused_self)] // As on Windows, where there are two.
    pub(in crate::recording) fn region_port(
        self,
        clock: &Arc<dyn MediaClock>,
        _device: Option<&Arc<Device>>,
    ) -> Arc<dyn RegionCapturePort> {
        crate::display_capture::regions(clock)
    }
}
