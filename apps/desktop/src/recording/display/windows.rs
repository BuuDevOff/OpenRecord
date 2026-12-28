//! Windows: Windows.Graphics.Capture, else DXGI Desktop Duplication.

use std::sync::Arc;

use openrecord_application::ports::capture::{RegionCapturePort, VideoCapturePort};
use openrecord_capture::windows::duplication::DxgiDuplicationPort;
use openrecord_capture::windows::WindowsCapturePort;
use openrecord_media_core::MediaClock;
use tracing::info;

use crate::recording::graphics::Device;

/// What captures the displays (ADR-0140).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::recording) enum DisplayBackend {
    /// Windows.Graphics.Capture: displays and windows, the frames kept on
    /// the GPU when the pipeline runs on one.
    Wgc,
    /// DXGI Desktop Duplication, where this Windows build lacks WGC:
    /// displays only, the pointer drawn in, the frames copied to the CPU
    /// and uploaded by the compositor on a GPU pipeline. Its displays
    /// carry WGC's ids, so a scene's display source opens on either.
    Duplication,
}

impl DisplayBackend {
    /// The backend of a test, which captures nothing.
    #[cfg(test)]
    pub(in crate::recording) const IN_TESTS: Self = Self::Duplication;

    /// The backend of this system.
    pub(in crate::recording) fn of_system() -> Self {
        let backend = Self::choose(WindowsCapturePort::is_supported());
        if backend == Self::Duplication {
            info!("Windows.Graphics.Capture is not supported: displays are captured through DXGI Desktop Duplication");
        }
        backend
    }

    /// WGC when `wgc_supported`, duplication otherwise.
    pub(in crate::recording) fn choose(wgc_supported: bool) -> Self {
        if wgc_supported {
            Self::Wgc
        } else {
            Self::Duplication
        }
    }

    /// The name logs give it.
    pub(in crate::recording) fn name(self) -> &'static str {
        match self {
            Self::Wgc => WindowsCapturePort::BACKEND,
            Self::Duplication => DxgiDuplicationPort::BACKEND,
        }
    }

    /// A port of this backend stamping frames on `clock`, delivering them
    /// on `device` when WGC can and one is given.
    pub(in crate::recording) fn port(
        self,
        clock: &Arc<dyn MediaClock>,
        device: Option<&Arc<Device>>,
    ) -> Box<dyn VideoCapturePort> {
        match (self, device) {
            (Self::Wgc, Some(device)) => Box::new(WindowsCapturePort::with_gpu(
                Arc::clone(clock),
                Arc::clone(device),
            )),
            (Self::Wgc, None) => Box::new(WindowsCapturePort::new(Arc::clone(clock))),
            (Self::Duplication, _) => Box::new(DxgiDuplicationPort::new(Arc::clone(clock))),
        }
    }

    /// The region capture of this backend (ADR-0107, ADR-0196), made as
    /// [`port`](Self::port) makes its capture: it lists the same
    /// displays, and crops each to the region a display source keeps.
    pub(in crate::recording) fn region_port(
        self,
        clock: &Arc<dyn MediaClock>,
        device: Option<&Arc<Device>>,
    ) -> Arc<dyn RegionCapturePort> {
        match (self, device) {
            (Self::Wgc, Some(device)) => Arc::new(WindowsCapturePort::with_gpu(
                Arc::clone(clock),
                Arc::clone(device),
            )),
            (Self::Wgc, None) => Arc::new(WindowsCapturePort::new(Arc::clone(clock))),
            (Self::Duplication, _) => Arc::new(DxgiDuplicationPort::new(Arc::clone(clock))),
        }
    }
}
