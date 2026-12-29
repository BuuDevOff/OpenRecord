//! The virtual camera's use cases (ADR-0016, ADR-0033): start under the
//! saved name, install the camera component then start, rename (a running
//! camera restarts under its new name) and remove the component. Where the
//! system keeps cameras, this one is in its list from the first launch with
//! the component installed (ADR-0426) and stays there while Open Record is
//! closed (ADR-0415): only renaming and removing take it out.
//!
//! Every call may block (Media Foundation, the operating system's
//! permission prompt, a disk sync): call them from a background executor.
//!
//! [`feed`] composes the program for the camera while it runs (ADR-0180).

pub mod feed;

use std::fmt;
use std::sync::Arc;

use thiserror::Error;
use tracing::{info, warn};

use crate::errors::ApplicationError;
use crate::ports::preferences::PreferencesStore;
use crate::ports::virtual_camera::{
    CameraName, SetupAvailability, SetupError, VirtualCameraPort, VirtualCameraSetup,
    VirtualCameraStatus,
};

/// Why a virtual camera use case failed. Each variant reads as a sentence
/// for the user.
#[derive(Debug, Error)]
pub enum CameraServiceError {
    /// The name could not be saved; nothing else was done.
    #[error("Could not save the name: {0}")]
    SaveName(ApplicationError),
    /// Installing or removing the component did not happen.
    #[error(transparent)]
    Setup(#[from] SetupError),
    /// The camera did not start or stop.
    #[error("{0}")]
    Camera(ApplicationError),
}

/// What [`VirtualCameraService::rename`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Renamed {
    /// The name is saved; the camera was not running.
    Saved,
    /// The name is saved and the running camera restarted under it.
    Restarted,
}

/// The virtual camera, its setup and its saved name.
#[derive(Clone)]
pub struct VirtualCameraService {
    camera: Arc<dyn VirtualCameraPort>,
    setup: Arc<dyn VirtualCameraSetup>,
    preferences: Arc<dyn PreferencesStore>,
}

impl fmt::Debug for VirtualCameraService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VirtualCameraService")
            .finish_non_exhaustive()
    }
}

impl VirtualCameraService {
    /// A service over these ports.
    pub fn new(
        camera: Arc<dyn VirtualCameraPort>,
        setup: Arc<dyn VirtualCameraSetup>,
        preferences: Arc<dyn PreferencesStore>,
    ) -> Self {
        Self {
            camera,
            setup,
            preferences,
        }
    }

    /// The camera's status.
    pub fn status(&self) -> VirtualCameraStatus {
        self.camera.status()
    }

    /// Why an application watching the camera gets no program picture
    /// now, if it gets none. Unlike the other calls it never blocks: a view
    /// may read it each second.
    pub fn problem(&self) -> Option<String> {
        self.camera.problem()
    }

    /// Whether the component can be installed from the app.
    pub fn availability(&self) -> SetupAvailability {
        self.setup.availability()
    }

    /// The saved name, or the default one when none is saved or it cannot
    /// be read.
    pub fn name(&self) -> CameraName {
        match self.preferences.camera_name() {
            Ok(name) => name.unwrap_or_default(),
            Err(error) => {
                warn!(%error, "the camera name could not be read; using the default");
                CameraName::default()
            }
        }
    }

    /// Start the camera under the saved name.
    pub fn start(&self) -> Result<(), CameraServiceError> {
        self.camera
            .start(&self.name())
            .map_err(CameraServiceError::Camera)
    }

    /// Put the camera in the system's list under the saved name, off, so
    /// that the applications opened before it is turned on know it already
    /// (ADR-0426). Whether it is listed; not without its component. For the
    /// launch of the app. A name that cannot be read is an error here: the
    /// default one would replace the user's in the list.
    pub fn list(&self) -> Result<bool, CameraServiceError> {
        let name = self
            .preferences
            .camera_name()
            .map_err(CameraServiceError::Camera)?
            .unwrap_or_default();
        self.camera.list(&name).map_err(CameraServiceError::Camera)
    }

    /// Stop the camera.
    pub fn stop(&self) -> Result<(), CameraServiceError> {
        self.camera.stop().map_err(CameraServiceError::Camera)
    }

    /// Save `name`, install the component (the operating system asks for
    /// permission), then start the camera under `name`. Stops at the first
    /// step that fails.
    pub fn install_and_start(&self, name: &CameraName) -> Result<(), CameraServiceError> {
        self.preferences
            .save_camera_name(name)
            .map_err(CameraServiceError::SaveName)?;
        self.setup.install()?;
        info!("virtual camera component installed");
        self.camera.start(name).map_err(CameraServiceError::Camera)
    }

    /// Save `name`. A running camera is stopped and started again under
    /// it, since the name is given when the camera is created. One that is
    /// off is listed under its new name.
    pub fn rename(&self, name: &CameraName) -> Result<Renamed, CameraServiceError> {
        self.preferences
            .save_camera_name(name)
            .map_err(CameraServiceError::SaveName)?;
        let running = self.camera.status() == VirtualCameraStatus::Running;
        if let Err(error) = self.camera.forget() {
            // Tried again at the next start.
            warn!(%error, "the camera is still listed under its former name");
        }
        if !running {
            self.list_again(name);
            return Ok(Renamed::Saved);
        }
        self.camera
            .start(name)
            .map_err(CameraServiceError::Camera)?;
        info!("virtual camera restarted under its new name");
        Ok(Renamed::Restarted)
    }

    fn list_again(&self, name: &CameraName) {
        if let Err(error) = self.camera.list(name) {
            warn!(%error, "the camera left the list until the next launch or start");
        }
    }

    /// Stop the camera, take it out of the system's list, then remove the
    /// component (the operating system asks for permission). Without that
    /// permission the camera is listed again, off.
    pub fn uninstall(&self) -> Result<(), CameraServiceError> {
        // Before its component goes: an entry without one shows nothing.
        if let Err(error) = self.camera.forget() {
            warn!(%error, "the camera could not be taken out of the list");
            self.camera.stop().map_err(CameraServiceError::Camera)?;
        }
        if let Err(error) = self.setup.uninstall() {
            self.list_again(&self.name());
            return Err(error.into());
        }
        info!("virtual camera component removed");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use openrecord_media_core::VideoFrame;

    use super::*;
    use crate::in_memory::InMemoryPreferencesStore;

    /// What the fakes saw, in order.
    #[derive(Debug, Default)]
    struct Log(Mutex<Vec<String>>);

    impl Log {
        fn push(&self, entry: impl Into<String>) {
            self.0.lock().unwrap().push(entry.into());
        }

        fn take(&self) -> Vec<String> {
            std::mem::take(&mut *self.0.lock().unwrap())
        }
    }

    struct FakeCamera {
        log: Arc<Log>,
        running: Mutex<bool>,
        listed: Mutex<bool>,
        installed: Arc<Mutex<bool>>,
        fail_start: bool,
    }

    impl VirtualCameraPort for FakeCamera {
        fn status(&self) -> VirtualCameraStatus {
            if *self.running.lock().unwrap() {
                VirtualCameraStatus::Running
            } else if *self.installed.lock().unwrap() {
                VirtualCameraStatus::Ready
            } else {
                VirtualCameraStatus::NotInstalled {
                    reason: "Not installed.".into(),
                }
            }
        }

        fn start(&self, name: &CameraName) -> Result<(), ApplicationError> {
            self.log.push(format!("start {name}"));
            if self.fail_start || !*self.installed.lock().unwrap() {
                return Err(ApplicationError::Adapter("no camera".into()));
            }
            *self.running.lock().unwrap() = true;
            *self.listed.lock().unwrap() = true;
            Ok(())
        }

        fn list(&self, name: &CameraName) -> Result<bool, ApplicationError> {
            let installed = *self.installed.lock().unwrap();
            if installed {
                self.log.push(format!("list {name}"));
                *self.listed.lock().unwrap() = true;
            }
            Ok(installed)
        }

        fn forget(&self) -> Result<bool, ApplicationError> {
            self.log.push("forget");
            *self.running.lock().unwrap() = false;
            Ok(std::mem::take(&mut *self.listed.lock().unwrap()))
        }

        fn stop(&self) -> Result<(), ApplicationError> {
            self.log.push("stop");
            *self.running.lock().unwrap() = false;
            Ok(())
        }

        fn push_frame(&self, _frame: &VideoFrame) -> Result<(), ApplicationError> {
            Ok(())
        }
    }

    struct FakeSetup {
        log: Arc<Log>,
        installed: Arc<Mutex<bool>>,
        outcome: Result<(), SetupError>,
    }

    impl VirtualCameraSetup for FakeSetup {
        fn availability(&self) -> SetupAvailability {
            SetupAvailability::Available
        }

        fn install(&self) -> Result<(), SetupError> {
            self.log.push("install");
            self.outcome.clone()?;
            *self.installed.lock().unwrap() = true;
            Ok(())
        }

        fn uninstall(&self) -> Result<(), SetupError> {
            self.log.push("uninstall");
            self.outcome.clone()?;
            *self.installed.lock().unwrap() = false;
            Ok(())
        }
    }

    struct Rig {
        log: Arc<Log>,
        preferences: Arc<InMemoryPreferencesStore>,
        service: VirtualCameraService,
    }

    fn rig(installed: bool, setup: Result<(), SetupError>, fail_start: bool) -> Rig {
        let log = Arc::new(Log::default());
        let flag = Arc::new(Mutex::new(installed));
        let preferences = Arc::new(InMemoryPreferencesStore::default());
        let service = VirtualCameraService::new(
            Arc::new(FakeCamera {
                log: Arc::clone(&log),
                running: Mutex::new(false),
                listed: Mutex::new(false),
                installed: Arc::clone(&flag),
                fail_start,
            }),
            Arc::new(FakeSetup {
                log: Arc::clone(&log),
                installed: flag,
                outcome: setup,
            }),
            Arc::clone(&preferences) as _,
        );
        Rig {
            log,
            preferences,
            service,
        }
    }

    fn name(text: &str) -> CameraName {
        CameraName::parse(text).unwrap()
    }

    #[test]
    fn start_uses_the_saved_name_or_the_default() {
        let rig = rig(true, Ok(()), false);
        rig.service.start().unwrap();
        assert_eq!(rig.log.take(), ["start Open Record"]);
        rig.service.stop().unwrap();
        rig.preferences.save_camera_name(&name("Desk")).unwrap();
        rig.service.start().unwrap();
        assert_eq!(rig.log.take(), ["stop", "start Desk"]);
        assert_eq!(rig.service.name(), name("Desk"));
    }

    #[test]
    fn a_launch_lists_the_installed_camera_under_its_saved_name_and_off() {
        let missing = rig(false, Ok(()), false);
        assert!(!missing.service.list().unwrap());
        assert_eq!(missing.log.take(), Vec::<String>::new());

        let rig = rig(true, Ok(()), false);
        rig.preferences.save_camera_name(&name("Desk")).unwrap();
        assert!(rig.service.list().unwrap());
        assert_eq!(rig.log.take(), ["list Desk"]);
        assert_eq!(rig.service.status(), VirtualCameraStatus::Ready);

        // Removed by the user: the next launch leaves it out.
        rig.service.uninstall().unwrap();
        rig.log.take();
        assert!(!rig.service.list().unwrap());
        assert_eq!(rig.log.take(), Vec::<String>::new());
    }

    #[test]
    fn install_saves_the_name_installs_then_starts_under_it() {
        let rig = rig(false, Ok(()), false);
        rig.service.install_and_start(&name("Studio")).unwrap();
        assert_eq!(rig.log.take(), ["install", "start Studio"]);
        assert_eq!(rig.preferences.camera_name().unwrap(), Some(name("Studio")));
        assert_eq!(rig.service.status(), VirtualCameraStatus::Running);
    }

    #[test]
    fn a_declined_prompt_starts_nothing_and_says_so_calmly() {
        let rig = rig(false, Err(SetupError::Declined), false);
        let error = rig.service.install_and_start(&name("Studio")).unwrap_err();
        assert!(matches!(
            error,
            CameraServiceError::Setup(SetupError::Declined)
        ));
        assert_eq!(
            error.to_string(),
            "Windows did not get permission, so nothing changed."
        );
        assert_eq!(rig.log.take(), ["install"]);
        // The name typed is kept for the next try.
        assert_eq!(rig.service.name(), name("Studio"));
    }

    #[test]
    fn a_camera_that_fails_after_the_install_reports_the_camera() {
        let rig = rig(false, Ok(()), true);
        let error = rig.service.install_and_start(&name("Studio")).unwrap_err();
        assert!(matches!(error, CameraServiceError::Camera(_)), "{error}");
        assert_eq!(rig.log.take(), ["install", "start Studio"]);
    }

    #[test]
    fn renaming_a_running_camera_restarts_it_under_the_new_name() {
        let rig = rig(true, Ok(()), false);
        assert_eq!(rig.service.rename(&name("Idle")).unwrap(), Renamed::Saved);
        assert_eq!(rig.log.take(), ["forget", "list Idle"]);
        rig.service.start().unwrap();
        assert_eq!(
            rig.service.rename(&name("Live")).unwrap(),
            Renamed::Restarted
        );
        assert_eq!(rig.log.take(), ["start Idle", "forget", "start Live"]);
        assert_eq!(rig.service.status(), VirtualCameraStatus::Running);
    }

    #[test]
    fn renaming_a_camera_that_is_only_listed_lists_it_under_the_new_name() {
        let rig = rig(true, Ok(()), false);
        rig.service.start().unwrap();
        rig.service.stop().unwrap();
        rig.log.take();
        assert_eq!(rig.service.rename(&name("Desk")).unwrap(), Renamed::Saved);
        assert_eq!(rig.log.take(), ["forget", "list Desk"]);
        assert_eq!(rig.service.status(), VirtualCameraStatus::Ready);
    }

    #[test]
    fn a_declined_removal_leaves_the_camera_listed_and_off() {
        let rig = rig(true, Err(SetupError::Declined), false);
        rig.service.start().unwrap();
        rig.log.take();
        assert!(rig.service.uninstall().is_err());
        assert_eq!(rig.log.take(), ["forget", "uninstall", "list Open Record"]);
        assert_eq!(rig.service.status(), VirtualCameraStatus::Ready);
    }

    #[test]
    fn removing_takes_the_camera_out_of_the_list_first() {
        let rig = rig(true, Ok(()), false);
        rig.service.start().unwrap();
        rig.service.uninstall().unwrap();
        assert_eq!(rig.log.take(), ["start Open Record", "forget", "uninstall"]);
        assert!(matches!(
            rig.service.status(),
            VirtualCameraStatus::NotInstalled { .. }
        ));
    }
}
