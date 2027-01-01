//! Windows: Windows.Graphics.Capture, else DXGI Desktop Duplication.

use std::sync::{Arc, OnceLock};

use openrecord_application::ports::capture::{RegionCapturePort, VideoCapturePort};
use openrecord_capture::windows::duplication::DxgiDuplicationPort;
use openrecord_capture::windows::WindowsCapturePort;
use openrecord_media_core::MediaClock;
use tracing::info;

use crate::recording::graphics::{AdapterPreference, Device};

/// The port the previews open their displays and windows through, and the
/// card whose shared device its sessions are on.
static OF_THE_PREVIEWS: OnceLock<(Arc<dyn VideoCapturePort>, AdapterPreference)> = OnceLock::new();

/// Have what is recorded or streamed on the shared device of `card` open
/// its displays and windows through `port`, the one the previews open
/// theirs through: a display shown and recorded is captured once
/// (ADR-0475). Said once, when the previews are wired.
pub(crate) fn share_with_previews(port: Arc<dyn VideoCapturePort>, card: AdapterPreference) {
    // A second wiring, which only tests make, keeps the first.
    let _ = OF_THE_PREVIEWS.set((port, card));
}

/// The previews' port, when `device` is the one their captures are on.
fn of_the_previews(device: &Arc<Device>) -> Option<Arc<dyn VideoCapturePort>> {
    let (port, card) = OF_THE_PREVIEWS.get()?;
    Device::shared_now(*card)
        .is_some_and(|shared| shared.id() == device.id())
        .then(|| Arc::clone(port))
}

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
    /// on `device` when WGC can and one is given: the previews' own port
    /// when their captures are on that device ([`share_with_previews`]).
    pub(in crate::recording) fn port(
        self,
        clock: &Arc<dyn MediaClock>,
        device: Option<&Arc<Device>>,
    ) -> Box<dyn VideoCapturePort> {
        match (self, device) {
            (Self::Wgc, Some(device)) => match of_the_previews(device) {
                Some(port) => Box::new(port),
                None => Box::new(WindowsCapturePort::with_gpu(
                    Arc::clone(clock),
                    Arc::clone(device),
                )),
            },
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
