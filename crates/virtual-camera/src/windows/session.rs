//! The Media Foundation camera, owned by a control thread.
//!
//! `start` spawns a thread that enters the multithreaded COM apartment,
//! claims the single-writer mutex, calls `MFStartup`, creates the camera
//! with `MFCreateVirtualCamera(SoftwareCameraSource, <lifetime>,
//! CurrentUser, <the user's camera name>, CLSID)` and starts it. For the
//! current user neither lifetime needs administrator rights. A
//! [`Lifetime::Kept`] camera stays in the system's list after `shutdown`
//! and after the process, until [`MfApi::remove_camera`]; a
//! [`Lifetime::Session`] one leaves it with either (ADR-0415). The thread
//! holds the camera until `shutdown`, then undoes everything in reverse
//! order on the same thread, which the mutex (owned by a thread) and COM
//! require.
//!
//! <https://learn.microsoft.com/en-us/windows/win32/api/mfvirtualcamera/nf-mfvirtualcamera-mfcreatevirtualcamera>

use std::fmt;
use std::marker::PhantomData;
use std::thread::{self, JoinHandle};

use crossbeam_channel::{bounded, Receiver, Sender};
use openrecord_application::ApplicationError;
use tracing::warn;
use windows::core::{Interface, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, E_ACCESSDENIED, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0,
};
use windows::Win32::Media::MediaFoundation::{
    IMFAsyncCallback, IMFVirtualCamera, MFVirtualCameraAccess_CurrentUser,
    MFVirtualCameraLifetime_Session, MFVirtualCameraLifetime_System,
    MFVirtualCameraType_SoftwareCameraSource, MFSTARTUP_FULL, MF_VERSION,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};

use super::registry::wide;
use super::system::{media_foundation, MfFunctions};

/// How long the system lists a camera.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lifetime {
    /// Until it is removed, Open Record running or not.
    Kept,
    /// While it runs.
    Session,
}

/// What the camera is created with. Windows finds a kept camera again by
/// the same values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraRequest {
    /// Friendly name; Windows appends "Windows Virtual Camera".
    pub friendly_name: String,
    /// CLSID of the media source, `{...}` form.
    pub source_clsid: String,
    /// Name of the single-writer mutex.
    pub writer_mutex: String,
    /// How long it stays listed.
    pub lifetime: Lifetime,
}

/// A running camera.
pub trait CameraSession: Send + fmt::Debug {
    /// Release the camera and everything it holds. A [`Lifetime::Kept`]
    /// camera stays listed.
    fn shutdown(self: Box<Self>) -> Result<(), String>;
}

/// Media Foundation as the camera sees it: the test seam that keeps the
/// real `MFCreateVirtualCamera` out of tests.
pub trait MfApi: Send + Sync + 'static {
    /// Whether the virtual camera API exists on this machine.
    fn check(&self) -> Result<(), String>;

    /// Create and start the camera.
    fn start_camera(
        &self,
        request: &CameraRequest,
    ) -> Result<Box<dyn CameraSession>, ApplicationError>;

    /// Put the kept camera of `request` in the system's list and release it
    /// at once: it is created and registered, or found again, and nothing
    /// writes to it. The writer mutex is not taken.
    fn list_camera(&self, request: &CameraRequest) -> Result<(), ApplicationError>;

    /// Take the kept camera of `request` out of the system's list. One
    /// that is not there is not an error.
    fn remove_camera(&self, request: &CameraRequest) -> Result<(), ApplicationError>;
}

/// The real Media Foundation, resolved at run time.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemMf;

impl MfApi for SystemMf {
    fn check(&self) -> Result<(), String> {
        media_foundation().map(|_| ())
    }

    fn start_camera(
        &self,
        request: &CameraRequest,
    ) -> Result<Box<dyn CameraSession>, ApplicationError> {
        let functions = media_foundation().map_err(adapter)?;
        MfSession::start(functions, request.clone())
    }

    fn list_camera(&self, request: &CameraRequest) -> Result<(), ApplicationError> {
        on_own_thread("virtual camera list", request, list)
    }

    fn remove_camera(&self, request: &CameraRequest) -> Result<(), ApplicationError> {
        on_own_thread("virtual camera removal", request, remove)
    }
}

/// Run `step` and wait for it. COM is entered on a thread of its own, as
/// for `start_camera`.
fn on_own_thread(
    name: &str,
    request: &CameraRequest,
    step: fn(MfFunctions, &CameraRequest) -> Result<(), ApplicationError>,
) -> Result<(), ApplicationError> {
    let functions = media_foundation().map_err(adapter)?;
    let request = request.clone();
    thread::Builder::new()
        .name(name.into())
        .spawn(move || step(functions, &request))
        .map_err(|error| adapter(format!("cannot start the {name} thread: {error}")))?
        .join()
        .map_err(|_| adapter(format!("the {name} thread ended unexpectedly")))?
}

fn adapter(message: impl fmt::Display) -> ApplicationError {
    ApplicationError::Adapter(format!("virtual camera: {message}"))
}

/// A readable message for a failed call, in hex for unknown codes.
pub(crate) fn describe(what: &str, code: HRESULT) -> String {
    if code == E_ACCESSDENIED {
        "Windows denied camera access. Turn on \"Let desktop apps access your camera\" in \
         Settings > Privacy & security > Camera."
            .into()
    } else {
        format!(
            "{what} failed with HRESULT 0x{:08X}",
            code.0.cast_unsigned()
        )
    }
}

/// The named mutex that lets one process write the ring. A mutex belongs
/// to the thread that acquired it, so this value cannot leave its thread.
#[derive(Debug)]
pub(crate) struct WriterLock {
    handle: HANDLE,
    _thread_bound: PhantomData<*const ()>,
}

impl WriterLock {
    /// Acquire the mutex `name` without waiting.
    pub(crate) fn claim(name: &str) -> Result<Self, ApplicationError> {
        const IN_USE: &str = "the virtual camera is already used by another Open Record \
                              instance or Windows account";
        // SAFETY: the name is a valid HSTRING alive for the call; default
        // security; not initially owned.
        let handle =
            unsafe { CreateMutexW(None, false, &HSTRING::from(name)) }.map_err(|error| {
                if error.code() == E_ACCESSDENIED {
                    adapter(IN_USE)
                } else {
                    adapter(format!("cannot create the writer mutex: {error}"))
                }
            })?;
        // SAFETY: `handle` is the mutex just opened; a zero timeout never
        // blocks.
        let wait = unsafe { WaitForSingleObject(handle, 0) };
        // An abandoned mutex (a writer that crashed) is ours now.
        if wait == WAIT_OBJECT_0 || wait == WAIT_ABANDONED {
            Ok(Self {
                handle,
                _thread_bound: PhantomData,
            })
        } else {
            // SAFETY: the handle was opened above and is closed once.
            let _ = unsafe { CloseHandle(handle) };
            Err(adapter(IN_USE))
        }
    }
}

impl Drop for WriterLock {
    fn drop(&mut self) {
        // SAFETY: this thread owns the mutex (claim succeeded on it and the
        // value cannot move to another thread); the handle is closed once.
        unsafe {
            let _ = ReleaseMutex(self.handle);
            let _ = CloseHandle(self.handle);
        }
    }
}

/// The calling thread's membership of the multithreaded apartment.
struct Apartment;

impl Apartment {
    fn enter() -> Result<Self, ApplicationError> {
        // SAFETY: called on a fresh thread; balanced by CoUninitialize in
        // Drop when it succeeds (S_OK or S_FALSE).
        let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if result.is_ok() {
            Ok(Self)
        } else {
            Err(adapter(describe("CoInitializeEx", result)))
        }
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: balances the successful CoInitializeEx of `enter` on the
        // same thread (the value never leaves the control thread).
        unsafe { CoUninitialize() };
    }
}

/// Media Foundation started by `MFStartup`; `MFShutdown` on drop.
struct MfStarted(MfFunctions);

impl MfStarted {
    fn start(functions: MfFunctions) -> Result<Self, ApplicationError> {
        // SAFETY: `startup` is mfplat's MFStartup (see system.rs).
        let result = unsafe { (functions.startup)(MF_VERSION, MFSTARTUP_FULL) };
        if result.is_ok() {
            Ok(Self(functions))
        } else {
            Err(adapter(describe("MFStartup", result)))
        }
    }
}

impl Drop for MfStarted {
    fn drop(&mut self) {
        // SAFETY: balances the successful MFStartup of `start`.
        let _ = unsafe { (self.0.shutdown)() };
    }
}

/// Everything the control thread holds while the camera runs. Fields
/// drop in declaration order: camera, Media Foundation, mutex, COM.
struct Running {
    camera: IMFVirtualCamera,
    _media_foundation: MfStarted,
    _lock: WriterLock,
    _apartment: Apartment,
}

impl Running {
    fn start(functions: MfFunctions, request: &CameraRequest) -> Result<Self, ApplicationError> {
        let apartment = Apartment::enter()?;
        let lock = WriterLock::claim(&request.writer_mutex)?;
        let media_foundation = MfStarted::start(functions)?;
        let camera = create_started(functions, request)?;
        Ok(Self {
            camera,
            _media_foundation: media_foundation,
            _lock: lock,
            _apartment: apartment,
        })
    }

    fn shutdown(self) -> Result<(), String> {
        release(&self.camera)
    }
}

fn release(camera: &IMFVirtualCamera) -> Result<(), String> {
    // SAFETY: `camera` is a live IMFVirtualCamera.
    unsafe { camera.Shutdown() }
        .map_err(|error| describe("IMFVirtualCamera::Shutdown", error.code()))
}

/// The camera does not exist for the system before its `Start`, which
/// registers it; `Shutdown` leaves a [`Lifetime::Kept`] one registered.
fn list(functions: MfFunctions, request: &CameraRequest) -> Result<(), ApplicationError> {
    let _apartment = Apartment::enter()?;
    let _media_foundation = MfStarted::start(functions)?;
    let camera = create_started(functions, request)?;
    // It is registered already: a failure here must not make it forgotten.
    if let Err(error) = release(&camera) {
        warn!("virtual camera: {error}");
    }
    Ok(())
}

fn create_started(
    functions: MfFunctions,
    request: &CameraRequest,
) -> Result<IMFVirtualCamera, ApplicationError> {
    let camera = create(functions, request)?;
    // SAFETY: `camera` is a live IMFVirtualCamera; no callback.
    if let Err(error) = unsafe { camera.Start(None::<&IMFAsyncCallback>) } {
        // SAFETY: as above; shut the half-started camera down.
        let _ = unsafe { camera.Shutdown() };
        return Err(adapter(describe("IMFVirtualCamera::Start", error.code())));
    }
    Ok(camera)
}

/// Creating a camera that is already listed gives that camera, so this
/// needs nothing from the process that made it.
fn remove(functions: MfFunctions, request: &CameraRequest) -> Result<(), ApplicationError> {
    let _apartment = Apartment::enter()?;
    let _media_foundation = MfStarted::start(functions)?;
    let camera = create(functions, request)?;
    // SAFETY: `camera` is a live IMFVirtualCamera.
    let removed = unsafe { camera.Remove() }
        .map_err(|error| adapter(describe("IMFVirtualCamera::Remove", error.code())));
    // SAFETY: as above; nothing uses the camera after this.
    let _ = unsafe { camera.Shutdown() };
    removed
}

fn create(
    functions: MfFunctions,
    request: &CameraRequest,
) -> Result<IMFVirtualCamera, ApplicationError> {
    let name = wide(&request.friendly_name);
    let source = wide(&request.source_clsid);
    let lifetime = match request.lifetime {
        Lifetime::Kept => MFVirtualCameraLifetime_System,
        Lifetime::Session => MFVirtualCameraLifetime_Session,
    };
    let mut raw = std::ptr::null_mut();
    // SAFETY: `create_virtual_camera` is MFCreateVirtualCamera (see
    // system.rs); both strings are NUL-terminated and alive for the call;
    // a null category list with a count of 0 selects the default
    // categories; `raw` is a valid out-parameter.
    let result = unsafe {
        (functions.create_virtual_camera)(
            MFVirtualCameraType_SoftwareCameraSource,
            lifetime,
            MFVirtualCameraAccess_CurrentUser,
            PCWSTR(name.as_ptr()),
            PCWSTR(source.as_ptr()),
            std::ptr::null(),
            0,
            &raw mut raw,
        )
    };
    if result.is_err() || raw.is_null() {
        return Err(adapter(describe("MFCreateVirtualCamera", result)));
    }
    // SAFETY: on success the out-parameter holds one owned reference to an
    // IMFVirtualCamera, which `from_raw` takes over.
    Ok(unsafe { IMFVirtualCamera::from_raw(raw) })
}

/// The control thread's side of a running camera.
fn control(
    functions: MfFunctions,
    request: &CameraRequest,
    ready: &Sender<Result<(), ApplicationError>>,
    stop: &Receiver<()>,
    done: &Sender<Result<(), String>>,
) {
    let running = match Running::start(functions, request) {
        Ok(running) => running,
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    let _ = ready.send(Ok(()));
    // Returns when `shutdown` drops the sender.
    let _ = stop.recv();
    let _ = done.send(running.shutdown());
}

/// A camera held by a control thread.
#[derive(Debug)]
struct MfSession {
    stop: Option<Sender<()>>,
    done: Receiver<Result<(), String>>,
    thread: Option<JoinHandle<()>>,
}

impl MfSession {
    fn start(
        functions: MfFunctions,
        request: CameraRequest,
    ) -> Result<Box<dyn CameraSession>, ApplicationError> {
        let (ready_tx, ready_rx) = bounded(1);
        let (stop_tx, stop_rx) = bounded::<()>(1);
        let (done_tx, done_rx) = bounded(1);
        let thread = thread::Builder::new()
            .name("virtual camera control".into())
            .spawn(move || control(functions, &request, &ready_tx, &stop_rx, &done_tx))
            .map_err(|error| adapter(format!("cannot start the control thread: {error}")))?;
        match ready_rx.recv() {
            Ok(Ok(())) => Ok(Box::new(Self {
                stop: Some(stop_tx),
                done: done_rx,
                thread: Some(thread),
            })),
            Ok(Err(error)) => {
                let _ = thread.join();
                Err(error)
            }
            Err(_) => {
                let _ = thread.join();
                Err(adapter("the control thread ended unexpectedly"))
            }
        }
    }

    fn finish(&mut self) -> Result<(), String> {
        self.stop = None;
        let Some(thread) = self.thread.take() else {
            return Ok(());
        };
        if thread.join().is_err() {
            return Err("the virtual camera control thread panicked".into());
        }
        self.done
            .try_recv()
            .unwrap_or_else(|_| Err("the control thread reported nothing".into()))
    }
}

impl CameraSession for MfSession {
    fn shutdown(mut self: Box<Self>) -> Result<(), String> {
        self.finish()
    }
}

impl Drop for MfSession {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::ids::TEST_RING_PREFIX;

    #[test]
    fn the_writer_lock_admits_one_holder_at_a_time() {
        let name = format!("{TEST_RING_PREFIX}lock.{}", std::process::id());
        let (held_tx, held_rx) = bounded(1);
        let (release_tx, release_rx) = bounded::<()>(1);
        let holder_name = name.clone();
        let holder = thread::spawn(move || {
            let lock = WriterLock::claim(&holder_name).unwrap();
            held_tx.send(()).unwrap();
            release_rx.recv().unwrap();
            drop(lock);
        });
        held_rx.recv().unwrap();
        let error = WriterLock::claim(&name).unwrap_err().to_string();
        assert!(error.contains("already used"), "{error}");
        release_tx.send(()).unwrap();
        holder.join().unwrap();
        WriterLock::claim(&name).unwrap();
    }

    #[test]
    fn failures_are_described_without_guessing() {
        assert!(describe("x", E_ACCESSDENIED).contains("Privacy & security > Camera"));
        assert_eq!(
            describe(
                "MFCreateVirtualCamera",
                HRESULT(0x8000_4005_u32.cast_signed())
            ),
            "MFCreateVirtualCamera failed with HRESULT 0x80004005"
        );
    }
}
