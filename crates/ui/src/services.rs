//! The application services the views use, handed over by the desktop
//! composition root and kept in a GPUI global.
//!
//! The UI only sees application ports (ADR-0002): which adapter stands
//! behind each one is decided in `apps/desktop`.

use std::sync::Arc;

use gpui::Global;
use openrecord_application::in_memory::{
    InMemoryCredentialStore, InMemoryDestinationRepository, UnavailableResourceMonitor,
    UnavailableVirtualCamera,
};
use openrecord_application::ports::destinations::{CredentialStore, DestinationRepository};
use openrecord_application::ports::resources::ResourceMonitor;
use openrecord_application::ports::virtual_camera::VirtualCameraPort;

/// Ports the views call.
#[derive(Clone)]
pub struct UiServices {
    /// The user's configured channels.
    pub destinations: Arc<dyn DestinationRepository>,
    /// Stream keys and tokens.
    pub credentials: Arc<dyn CredentialStore>,
    /// CPU, memory and GPU measurements.
    pub resources: Arc<dyn ResourceMonitor>,
    /// The virtual camera.
    pub virtual_camera: Arc<dyn VirtualCameraPort>,
}

impl UiServices {
    /// Services that keep everything in memory and measure nothing. For
    /// development and tests; nothing is persisted.
    #[must_use]
    pub fn in_memory() -> Self {
        Self {
            destinations: Arc::new(InMemoryDestinationRepository::default()),
            credentials: Arc::new(InMemoryCredentialStore::default()),
            resources: Arc::new(UnavailableResourceMonitor),
            virtual_camera: Arc::new(UnavailableVirtualCamera::new(
                "The virtual camera is not available in this build yet.",
            )),
        }
    }
}

impl std::fmt::Debug for UiServices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UiServices").finish_non_exhaustive()
    }
}

impl Global for UiServices {}
