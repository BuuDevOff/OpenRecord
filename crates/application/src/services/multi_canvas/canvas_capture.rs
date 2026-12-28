//! One capture session per source for every running canvas, whatever
//! their frame rates (TASK.md 5.6; ADR-0276).
//!
//! Each program canvas opens its sources at its own frame rate, and
//! [`SharedCapturePort`] shares a session between opens of the same
//! source at the same rate only: a PC canvas at 60 fps and a Mobile
//! canvas at 30 fps showing one camera would open it twice, which a
//! camera refuses. [`CanvasCapturePort`] raises every open to the rate of
//! the fastest enabled canvas before it reaches the shared port, so every
//! canvas reading a source reads one session, opened once at the rate the
//! fastest canvas needs; a slower canvas takes the newest frame on each of
//! its own slots.
//!
//! [`CanvasRegionPort`] does the same for the display sources cropped to a
//! region (ADR-0196).
//!
//! The fastest rate is read at each open. A canvas set changed while a
//! source is open leaves that session at its rate: a canvas that opens the
//! source afterwards at another rate gets a session of its own, as without
//! this port.

#[cfg(test)]
mod tests;

use std::sync::Arc;

use async_trait::async_trait;
use openrecord_domain::canvas::{CanvasSet, ConfiguredCanvas};
use openrecord_media_core::FrameRate;
use tracing::warn;

use crate::errors::ApplicationError;
use crate::ports::capture::{
    CaptureError, CaptureRegion, DisplayLayout, PermissionKind, PermissionState, RegionCapturePort,
    VideoCaptureConfig, VideoCaptureOpenResult, VideoCapturePort, VideoCaptureSourceDescriptor,
};
use crate::ports::preferences::PreferencesStore;
use crate::services::studio::shared_capture::{SharedCapturePort, SharedRegionPort};

/// The rate every open is raised to, read at each open; `None` leaves
/// each open at its own rate.
pub type FastestRate = Arc<dyn Fn() -> Option<FrameRate> + Send + Sync>;

/// The frame rate of the fastest enabled canvas `preferences` keep (the
/// standard set when none is saved); `None` when they cannot be read.
#[must_use]
pub fn fastest_enabled(preferences: Arc<dyn PreferencesStore>) -> FastestRate {
    Arc::new(move || match preferences.canvas_set() {
        Ok(set) => fastest_of(&set.unwrap_or_else(CanvasSet::standard)),
        Err(error) => {
            warn!(%error, "the canvases could not be read; captures open at their own rate");
            None
        }
    })
}

/// The rate of the fastest enabled canvas of `set`.
#[must_use]
pub fn fastest_of(set: &CanvasSet) -> Option<FrameRate> {
    set.enabled()
        .map(|canvas: &ConfiguredCanvas| canvas.settings().frame_rate)
        .reduce(|fastest, rate| if rate.exceeds(fastest) { rate } else { fastest })
}

/// A capture port every canvas opens its sources through; see the module
/// documentation.
pub struct CanvasCapturePort {
    shared: SharedCapturePort,
    fastest: FastestRate,
}

impl std::fmt::Debug for CanvasCapturePort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CanvasCapturePort").finish_non_exhaustive()
    }
}

impl CanvasCapturePort {
    /// Share the sessions of `inner` between every canvas, each opened at
    /// the rate `fastest` reads at least.
    #[must_use]
    pub fn new(inner: Arc<dyn VideoCapturePort>, fastest: FastestRate) -> Self {
        Self {
            shared: SharedCapturePort::new(inner),
            fastest,
        }
    }
}

#[async_trait]
impl VideoCapturePort for CanvasCapturePort {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        self.shared.enumerate().await
    }

    async fn permission_state(
        &self,
        kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        self.shared.permission_state(kind).await
    }

    async fn open(
        &self,
        source: &VideoCaptureSourceDescriptor,
        mut config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        raise(&mut config, &self.fastest);
        self.shared.open(source, config).await
    }
}

/// `config` at the rate `fastest` reads at least.
fn raise(config: &mut VideoCaptureConfig, fastest: &FastestRate) {
    if let Some(fastest) = fastest() {
        if fastest.exceeds(config.frame_rate) {
            config.frame_rate = fastest;
        }
    }
}

/// The region capture port every canvas opens its cropped displays
/// through; see the module documentation.
pub struct CanvasRegionPort {
    shared: SharedRegionPort,
    fastest: FastestRate,
}

impl std::fmt::Debug for CanvasRegionPort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CanvasRegionPort").finish_non_exhaustive()
    }
}

impl CanvasRegionPort {
    /// Share the sessions of `inner` between every canvas, each opened at
    /// the rate `fastest` reads at least.
    #[must_use]
    pub fn new(inner: Arc<dyn RegionCapturePort>, fastest: FastestRate) -> Self {
        Self {
            shared: SharedRegionPort::new(inner),
            fastest,
        }
    }
}

#[async_trait]
impl RegionCapturePort for CanvasRegionPort {
    async fn display_layout(&self) -> Result<Vec<DisplayLayout>, ApplicationError> {
        self.shared.display_layout().await
    }

    async fn open_region(
        &self,
        source: &VideoCaptureSourceDescriptor,
        mut config: VideoCaptureConfig,
        region: CaptureRegion,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        raise(&mut config, &self.fastest);
        self.shared.open_region(source, config, region).await
    }
}
