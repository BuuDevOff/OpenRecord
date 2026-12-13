//! The application services the views use, handed over by the desktop
//! composition root and kept in a GPUI global.
//!
//! The UI only sees application ports (ADR-0002): which adapter stands
//! behind each one is decided in `apps/desktop`.

use std::sync::Arc;

use gpui::Global;
use openrecord_application::in_memory::{
    InMemoryCredentialStore, InMemoryDestinationRepository, InMemoryPreferencesStore,
    UnavailableCameraSetup, UnavailableProgramPreview, UnavailableRecorder,
    UnavailableResourceMonitor, UnavailableSceneFiles, UnavailableVirtualCamera,
};
use openrecord_application::ports::destinations::{CredentialStore, DestinationRepository};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::program::{CaptureTargets, ProgramPreview};
use openrecord_application::ports::recorder::Recorder;
use openrecord_application::ports::resources::ResourceMonitor;
use openrecord_application::ports::scenes::SceneCollectionFiles;
use openrecord_application::ports::virtual_camera::{VirtualCameraPort, VirtualCameraSetup};
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::virtual_camera::VirtualCameraService;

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

/// Where [`SceneServices::service`] saves the scene collection, as the
/// composition root wired it (ADR-0026). The scenes rail says it to the
/// user, so it must match the adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScenePersistence {
    /// Kept in memory, and lost when Open Record closes.
    Memory,
    /// Saved in the per-user settings folder.
    Saved,
}

/// The scene collection, and the files it is imported from and exported
/// to (ADR-0026).
#[derive(Clone)]
pub struct SceneServices {
    /// The one place that edits the scene collection. Its edits change
    /// memory only; `flush` saves and blocks on the disk, so the views
    /// call it on the background executor.
    pub service: Arc<SceneService>,
    /// Import and export.
    pub files: Arc<dyn SceneCollectionFiles>,
    /// Where `service` saves.
    pub persistence: ScenePersistence,
}

impl SceneServices {
    /// A collection kept in memory, with import and export unavailable.
    #[must_use]
    pub fn in_memory() -> Self {
        Self {
            service: Arc::new(SceneService::in_memory()),
            files: Arc::new(UnavailableSceneFiles::new(
                "Importing and exporting scenes is not available in this build.",
            )),
            persistence: ScenePersistence::Memory,
        }
    }
}

impl std::fmt::Debug for SceneServices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SceneServices")
            .field("persistence", &self.persistence)
            .finish_non_exhaustive()
    }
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
    /// The virtual camera. The views reach it through
    /// [`UiServices::camera`], which also knows its name.
    pub virtual_camera: Arc<dyn VirtualCameraPort>,
    /// Installs and removes the virtual camera's component (ADR-0033).
    pub camera_setup: Arc<dyn VirtualCameraSetup>,
    /// The scene collection and its files.
    pub scenes: SceneServices,
    /// The active scene drawn for the preview stage (ADR-0028).
    pub preview: Arc<dyn ProgramPreview>,
    /// What capture sources can point at, for the source menu.
    pub capture_targets: Arc<dyn CaptureTargets>,
    /// The Record control (ADR-0027). Its start and stop block, so the
    /// views call them on the background executor.
    pub recorder: Arc<dyn Recorder>,
}

impl UiServices {
    /// Services that keep everything in memory and measure nothing. For
    /// development and tests; nothing is persisted.
    #[must_use]
    pub fn in_memory() -> Self {
        let preview = Arc::new(UnavailableProgramPreview::new(
            "The preview is not available in this build.",
        ));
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
            camera_setup: Arc::new(UnavailableCameraSetup::new(
                "The virtual camera is not available in this build yet.",
            )),
            scenes: SceneServices::in_memory(),
            preview: Arc::clone(&preview) as Arc<dyn ProgramPreview>,
            capture_targets: preview,
            recorder: Arc::new(UnavailableRecorder::new(
                "Recording is not available in this build.",
            )),
        }
    }
}

impl UiServices {
    /// The virtual camera's use cases over the camera, its setup and the
    /// preferences that keep its name. Cheap: it shares the ports.
    #[must_use]
    pub fn camera(&self) -> VirtualCameraService {
        VirtualCameraService::new(
            Arc::clone(&self.virtual_camera),
            Arc::clone(&self.camera_setup),
            Arc::clone(&self.preferences),
        )
    }
}

impl std::fmt::Debug for UiServices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UiServices").finish_non_exhaustive()
    }
}

impl Global for UiServices {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_memory_scenes_are_not_saved_and_their_files_say_why() {
        let services = UiServices::in_memory();
        assert_eq!(services.scenes.persistence, ScenePersistence::Memory);
        assert!(services.scenes.files.unavailable_reason().is_some());
        assert_eq!(services.scenes.service.revision(), 0);
        assert_eq!(services.scenes.service.snapshot().scenes().len(), 0);
        let debug = format!("{:?}", services.scenes);
        assert!(debug.contains("Memory"), "{debug}");
    }
}
