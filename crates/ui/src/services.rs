//! The application services the views use, handed over by the desktop
//! composition root and kept in a GPUI global.
//!
//! The UI only sees application ports (ADR-0002): which adapter stands
//! behind each one is decided in `apps/desktop`.

use std::sync::Arc;

use gpui::Global;
use openrecord_application::in_memory::{
    InMemoryCredentialStore, InMemoryDestinationRepository, InMemoryPreferencesStore,
    UnavailableResourceMonitor, UnavailableVirtualCamera,
};
use openrecord_application::ports::destinations::{CredentialStore, DestinationRepository};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::resources::ResourceMonitor;
use openrecord_application::ports::virtual_camera::VirtualCameraPort;

/// Where a port keeps what it is given, as the composition root wired it.
/// The pages say it to the user, so it must match the adapters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Persistence {
    /// Kept in memory, and lost when Open Record closes.
    Memory,
    /// Saved on this computer: in the per-user settings folder, and for
    /// secrets in the operating system's credential store.
    Saved,
}

/// Ports the views call.
#[derive(Clone)]
pub struct UiServices {
    /// The user's configured channels.
    pub destinations: Arc<dyn DestinationRepository>,
    /// Stream keys and tokens.
    pub credentials: Arc<dyn CredentialStore>,
    /// Where the two ports above keep their data.
    pub persistence: Persistence,
    /// The user's preferences, such as the window's appearance.
    pub preferences: Arc<dyn PreferencesStore>,
    /// Where [`UiServices::preferences`] keeps its data.
    pub preferences_persistence: Persistence,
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
            persistence: Persistence::Memory,
            preferences: Arc::new(InMemoryPreferencesStore::default()),
            preferences_persistence: Persistence::Memory,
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
