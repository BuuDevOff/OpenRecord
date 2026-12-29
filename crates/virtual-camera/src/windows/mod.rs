//! Windows backend: a Media Foundation virtual camera (ADR-0016).
//!
//! Windows 11 (build 22000+) lets an app create a camera backed by a COM
//! media source that the Windows Camera Frame Server loads. Open Record
//! creates a per-user camera, under the name the user chose, that stays in
//! the system's list once started or listed (ADR-0426), Open Record running
//! or not, until `forget` (ADR-0415); the media source (`openrecord-virtual-camera-source`,
//! installed by the app itself through one permission prompt, ADR-0033,
//! see [`setup`]) reads frames from the shared frame ring this backend
//! writes.
//!
//! Status, computed on demand: `Unsupported` before build 22000 or
//! without the Media Foundation virtual camera API (the OS check is cached
//! once); `NotInstalled` when the source is not registered under HKLM, its
//! DLL is missing, or this account is not in the allow-list (registry
//! reads cached for 1 s); `Running` once started; otherwise `Ready`.
//! `start` refuses to go further unless the status is `Ready`, so it never
//! reaches `MFCreateVirtualCamera` on a machine without the component.
//! `feed_format` reads the format the streaming consumer negotiated from
//! the ring, so the program is composed at that size and rate only while
//! an application watches (ADR-0180).
//! The reasons never name a path or an account.
//!
//! This is the only module of the crate besides `linux` that may use
//! `unsafe`: Win32 and COM calls require it. Every `unsafe` block states
//! why it is sound.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

mod registry;
mod session;
pub mod setup;
mod shared_memory;
mod system;
mod token;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, TryLockError};
use std::time::{Duration, Instant};

use openrecord_application::ports::virtual_camera::{
    CameraFeedFormat, CameraName, VirtualCameraPort, VirtualCameraStatus,
};
use openrecord_application::ApplicationError;
use openrecord_media_core::{FrameRate, VideoFrame};
use tracing::{debug, info, warn};

pub use session::{CameraRequest, CameraSession, Lifetime, MfApi, SystemMf};
pub use setup::WindowsCameraSetup;
pub use shared_memory::RingMapping;
pub use token::current_user_sid;

use crate::convert::{check_frame, Converter, Source};
use crate::shared::formats::MediaFormat;
use crate::shared::formats::MEDIA_FORMATS;
use crate::shared::ids;
use crate::shared::placeholder;
use crate::shared::ring::{Layout, RingWriter};
use crate::shared::security::Sid;
use crate::worker::{FrameSink, FrameWorker};

/// How long registry facts are reused.
const INSTALL_CACHE: Duration = Duration::from_secs(1);
/// How often a missing ring is looked for again.
const RING_RETRY: Duration = Duration::from_millis(500);

const WINDOWS_11: &str = "The virtual camera needs Windows 11, build 22000 or later.";
/// Why the camera is not ready, when its component is not installed. The
/// Virtual camera control offers to install it.
const NOT_INSTALLED: &str = "The camera is not installed yet.";
const COMPONENT_MISSING: &str = "The camera component is missing. Install it again.";
const ACCOUNT_NOT_ALLOWED: &str = "This Windows account is not set up for the camera yet.";
const ACCOUNT_UNKNOWN: &str = "This Windows account cannot be identified.";

/// The facts the status depends on, read from the system, and the list of
/// the cameras kept there.
pub trait Environment: Send + Sync + 'static {
    /// The Windows build number.
    fn os_build(&self) -> Option<u32>;
    /// The path registered as the media source's `InprocServer32`.
    fn registered_server(&self) -> Option<PathBuf>;
    /// Whether `path` exists.
    fn file_exists(&self, path: &Path) -> bool;
    /// The SIDs allowed to write the frame ring.
    fn allowed_users(&self) -> Option<Vec<String>>;
    /// The SID of the account running Open Record.
    fn current_user(&self) -> Option<String>;
    /// The names of this account's cameras that stay listed.
    fn kept_cameras(&self) -> Vec<String>;
    /// Replace that list.
    fn set_kept_cameras(&self, names: &[String]) -> Result<(), String>;
}

/// The real registry, file system and process token. Only the list of the
/// kept cameras is written.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemEnvironment;

impl Environment for SystemEnvironment {
    fn os_build(&self) -> Option<u32> {
        system::os_build_number()
    }

    fn registered_server(&self) -> Option<PathBuf> {
        registry::read_string(ids::INPROC_SERVER_KEY, None)
            .filter(|path| !path.trim().is_empty())
            .map(PathBuf::from)
    }

    fn file_exists(&self, path: &Path) -> bool {
        path.is_file()
    }

    fn allowed_users(&self) -> Option<Vec<String>> {
        registry::read_multi_string(ids::SETTINGS_KEY, ids::ALLOWED_USERS_VALUE)
    }

    fn current_user(&self) -> Option<String> {
        token::current_user_sid()
    }

    fn kept_cameras(&self) -> Vec<String> {
        registry::read_own_list(ids::SETTINGS_KEY, ids::KEPT_CAMERAS_VALUE)
    }

    fn set_kept_cameras(&self, names: &[String]) -> Result<(), String> {
        registry::write_own_list(ids::SETTINGS_KEY, ids::KEPT_CAMERAS_VALUE, names)
    }
}

/// Where the camera writes; tests use `Local\` names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Names {
    /// The frame ring.
    pub ring: String,
    /// The single-writer mutex.
    pub writer_mutex: String,
}

impl Default for Names {
    fn default() -> Self {
        Self {
            ring: ids::RING_NAME.into(),
            writer_mutex: ids::WRITER_MUTEX_NAME.into(),
        }
    }
}

/// The frame ring, opened lazily: it exists only while a consumer
/// streams. Shared by `push_frame` and the writer thread.
#[derive(Debug)]
struct RingLink {
    name: String,
    layout: Layout,
    state: Mutex<LinkState>,
}

#[derive(Debug, Default)]
struct LinkState {
    writer: Option<Arc<RingWriter<RingMapping>>>,
    last_attempt: Option<Instant>,
    reported: bool,
}

impl RingLink {
    fn new(name: String, layout: Layout) -> Self {
        Self {
            name,
            layout,
            state: Mutex::new(LinkState::default()),
        }
    }

    /// The writer, opening the ring at most every [`RING_RETRY`].
    fn writer(&self) -> Option<Arc<RingWriter<RingMapping>>> {
        let mut state = self.state.lock().ok()?;
        if let Some(writer) = &state.writer {
            return Some(Arc::clone(writer));
        }
        if state
            .last_attempt
            .is_some_and(|at| at.elapsed() < RING_RETRY)
        {
            return None;
        }
        state.last_attempt = Some(Instant::now());
        let opened = RingMapping::open(&self.name, &self.layout).and_then(|mapping| {
            mapping
                .map(|mapping| RingWriter::attach(mapping, self.layout).map_err(|e| e.to_string()))
                .transpose()
        });
        match opened {
            Ok(Some(writer)) => {
                // The ring may hold the last picture of an earlier use: the
                // Open Record picture replaces it before the camera source
                // reads any (ADR-0412).
                if let Some(format) = writer.requested_format(&MEDIA_FORMATS) {
                    stand_by(&writer, &format);
                }
                writer.set_running(true, std::process::id(), system::now_100ns());
                info!("virtual camera connected to the frame ring");
                let writer = Arc::new(writer);
                state.writer = Some(Arc::clone(&writer));
                Some(writer)
            }
            Ok(None) => None,
            Err(error) => {
                if !state.reported {
                    warn!("virtual camera: {error}");
                    state.reported = true;
                }
                None
            }
        }
    }

    /// The writer if the ring is open, without trying to open it.
    fn current(&self) -> Option<Arc<RingWriter<RingMapping>>> {
        self.state.lock().ok()?.writer.clone()
    }
}

/// Publish the Open Record picture in `format`.
fn stand_by(writer: &RingWriter<RingMapping>, format: &MediaFormat) -> bool {
    let Some(len) = format.frame_len() else {
        return false;
    };
    let mut picture = vec![0; len];
    placeholder::fill(format, &mut picture)
        && writer
            .publish(format, &picture, system::now_100ns())
            .inspect_err(|error| debug!("virtual camera: {error}"))
            .is_ok()
}

/// Converts frames to the requested format and publishes them. While no
/// application watches the camera, and until the first program picture
/// for the one that does, the ring holds the Open Record picture
/// (ADR-0412).
struct RingSink {
    link: Arc<RingLink>,
    converter: Converter,
    buffer: Vec<u8>,
    latest: Latest,
}

/// What the ring's latest frame is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Latest {
    /// Not known, or a program picture.
    Program,
    /// The Open Record picture, in this format.
    StandBy(MediaFormat),
}

impl RingSink {
    fn new(link: Arc<RingLink>) -> Self {
        Self {
            link,
            converter: Converter::default(),
            buffer: Vec::new(),
            latest: Latest::Program,
        }
    }
}

impl FrameSink for RingSink {
    fn deliver(&mut self, frame: &VideoFrame) {
        let Some(writer) = self.link.writer() else {
            return;
        };
        let now = system::now_100ns();
        writer.heartbeat(now);
        // The last pictures made for an application that left would be the
        // first the next one sees.
        if !writer.reader_streaming(now) {
            return;
        }
        let Some(format) = writer.requested_format(&MEDIA_FORMATS) else {
            return;
        };
        let Ok(source) = Source::new(frame) else {
            return;
        };
        if let Err(error) = self.converter.convert(
            &source,
            format.width,
            format.height,
            format.fourcc,
            &mut self.buffer,
        ) {
            debug!("virtual camera: {error}");
            return;
        }
        match writer.publish(&format, &self.buffer, now) {
            Ok(_) => self.latest = Latest::Program,
            Err(error) => debug!("virtual camera: {error}"),
        }
    }

    fn idle(&mut self) {
        let Some(writer) = self.link.writer() else {
            return;
        };
        let now = system::now_100ns();
        writer.heartbeat(now);
        let Some(format) = writer.requested_format(&MEDIA_FORMATS) else {
            return;
        };
        let stands_by = match self.latest {
            Latest::StandBy(shown) => shown != format,
            // A canvas being made again keeps its last picture meanwhile.
            Latest::Program => !writer.reader_streaming(now),
        };
        if stands_by && stand_by(&writer, &format) {
            self.latest = Latest::StandBy(format);
        }
    }

    fn finish(&mut self) {
        if let Some(writer) = self.link.current() {
            writer.set_running(false, std::process::id(), system::now_100ns());
        }
    }
}

/// A started camera.
#[derive(Debug)]
struct Running {
    session: Box<dyn CameraSession>,
    link: Arc<RingLink>,
    worker: FrameWorker,
}

/// [`VirtualCameraPort`] backed by a Media Foundation virtual camera.
#[derive(Debug)]
pub struct WindowsVirtualCamera<E = SystemEnvironment, M = SystemMf> {
    environment: E,
    media_foundation: M,
    names: Names,
    layout: Layout,
    os: OnceLock<Result<(), String>>,
    installation: Mutex<Option<(Instant, Result<(), String>)>>,
    running: Mutex<Option<Running>>,
    /// Whether `running` holds a camera. Written under the `running` lock,
    /// read without it, so that `status` never waits for a `start` or
    /// `stop` inside Media Foundation.
    active: AtomicBool,
    gpu_warned: AtomicBool,
}

impl WindowsVirtualCamera {
    /// The camera of this machine.
    #[must_use]
    pub fn system() -> Self {
        Self::new(SystemEnvironment, SystemMf, Names::default(), Layout::V1)
    }
}

impl<E: Environment, M: MfApi> WindowsVirtualCamera<E, M> {
    /// A camera reading facts from `environment`, creating the camera with
    /// `media_foundation`, and writing to the ring and mutex in `names`.
    pub fn new(environment: E, media_foundation: M, names: Names, layout: Layout) -> Self {
        Self {
            environment,
            media_foundation,
            names,
            layout,
            os: OnceLock::new(),
            installation: Mutex::new(None),
            running: Mutex::new(None),
            active: AtomicBool::new(false),
            gpu_warned: AtomicBool::new(false),
        }
    }

    fn running(&self) -> Result<MutexGuard<'_, Option<Running>>, ApplicationError> {
        self.running
            .lock()
            .map_err(|_| ApplicationError::Adapter("virtual camera state lock poisoned".into()))
    }

    /// Windows 11 and the Media Foundation virtual camera API, checked
    /// once.
    fn os_support(&self) -> Result<(), String> {
        self.os
            .get_or_init(|| {
                match self.environment.os_build() {
                    Some(build) if build >= system::MIN_BUILD => {}
                    _ => return Err(WINDOWS_11.into()),
                }
                self.media_foundation.check().map_err(|detail| {
                    format!(
                        "Media Foundation virtual cameras are not available on this edition of \
                         Windows ({detail}). Windows N editions need the Media Feature Pack."
                    )
                })
            })
            .clone()
    }

    /// The installed component and this account's permission.
    fn check_installation(&self) -> Result<(), String> {
        let env = &self.environment;
        let Some(path) = env.registered_server() else {
            return Err(NOT_INSTALLED.into());
        };
        if !env.file_exists(&path) {
            return Err(COMPONENT_MISSING.into());
        }
        let allowed = env.allowed_users().unwrap_or_default();
        let Some(user) = env.current_user().as_deref().and_then(Sid::parse) else {
            return Err(ACCOUNT_UNKNOWN.into());
        };
        if !allowed
            .iter()
            .filter_map(|sid| Sid::parse(sid))
            .any(|sid| sid == user)
        {
            return Err(ACCOUNT_NOT_ALLOWED.into());
        }
        Ok(())
    }

    /// [`Self::check_installation`], reused for [`INSTALL_CACHE`] unless
    /// `fresh`.
    fn installation(&self, fresh: bool) -> Result<(), String> {
        let Ok(mut cache) = self.installation.lock() else {
            return self.check_installation();
        };
        if let Some((at, result)) = cache.as_ref() {
            if !fresh && at.elapsed() < INSTALL_CACHE {
                return result.clone();
            }
        }
        let result = self.check_installation();
        *cache = Some((Instant::now(), result.clone()));
        result
    }

    fn status_when_stopped(&self, fresh: bool) -> VirtualCameraStatus {
        if let Err(reason) = self.os_support() {
            return VirtualCameraStatus::Unsupported { reason };
        }
        if let Err(reason) = self.installation(fresh) {
            return VirtualCameraStatus::NotInstalled { reason };
        }
        VirtualCameraStatus::Ready
    }

    fn request(&self, name: &str, lifetime: Lifetime) -> CameraRequest {
        CameraRequest {
            friendly_name: name.to_owned(),
            source_clsid: ids::SOURCE_CLSID.into(),
            writer_mutex: self.names.writer_mutex.clone(),
            lifetime,
        }
    }

    /// Start the camera `name`, kept by the system from then on. Where the
    /// system does not keep it, it is there while Open Record runs it.
    fn start_kept(&self, name: &str) -> Result<Box<dyn CameraSession>, ApplicationError> {
        let error = match self.keep(name, |request| self.media_foundation.start_camera(request)) {
            Ok(session) => return Ok(session),
            Err(error) => error,
        };
        let session = self
            .media_foundation
            .start_camera(&self.request(name, Lifetime::Session))?;
        warn!("the virtual camera will leave the list when Open Record closes: {error}");
        Ok(session)
    }

    /// Make the kept camera `name` with `create`, the only one this account
    /// keeps from then on. A name that was not kept before is forgotten when
    /// `create` fails.
    fn keep<T>(
        &self,
        name: &str,
        create: impl FnOnce(&CameraRequest) -> Result<T, ApplicationError>,
    ) -> Result<T, ApplicationError> {
        // An earlier name whose removal failed is tried again.
        let mut kept = self.remove_kept(Some(name)).0;
        let known = kept.iter().any(|listed| listed == name);
        if !known {
            kept.push(name.to_owned());
        }
        // Written first: a camera nobody remembers could not be removed.
        self.environment
            .set_kept_cameras(&kept)
            .map_err(|error| ApplicationError::Adapter(format!("virtual camera: {error}")))?;
        let made = create(&self.request(name, Lifetime::Kept));
        if made.is_err() && !known {
            kept.retain(|listed| listed != name);
            if let Err(error) = self.environment.set_kept_cameras(&kept) {
                warn!("the list of kept cameras could not be written: {error}");
            }
        }
        made
    }

    /// Remove every kept camera but `except`. Those still listed, and the
    /// first failure.
    fn remove_kept(&self, except: Option<&str>) -> (Vec<String>, Option<ApplicationError>) {
        let mut failure = None;
        let mut kept = self.environment.kept_cameras();
        kept.retain(|name| {
            if Some(name.as_str()) == except {
                return true;
            }
            match self
                .media_foundation
                .remove_camera(&self.request(name, Lifetime::Kept))
            {
                Ok(()) => false,
                Err(error) => {
                    warn!("a virtual camera could not be removed from the list: {error}");
                    failure.get_or_insert(error);
                    true
                }
            }
        });
        (kept, failure)
    }

    fn shut_down(running: Running) -> Result<(), ApplicationError> {
        let Running {
            session,
            link: _,
            mut worker,
        } = running;
        worker.stop();
        let dropped = worker.dropped();
        let result = session.shutdown();
        info!(dropped, "virtual camera stopped");
        result.map_err(|error| ApplicationError::Adapter(format!("virtual camera: {error}")))
    }
}

impl<E: Environment, M: MfApi> VirtualCameraPort for WindowsVirtualCamera<E, M> {
    /// Never waits for a `start` or `stop` inside Media Foundation: while
    /// `start` runs the status is still the stopped one, and `stop` reports
    /// the camera stopped from its beginning.
    fn status(&self) -> VirtualCameraStatus {
        if self.active.load(Ordering::Acquire) {
            VirtualCameraStatus::Running
        } else {
            self.status_when_stopped(false)
        }
    }

    fn start(&self, name: &CameraName) -> Result<(), ApplicationError> {
        let mut running = self.running()?;
        if running.is_some() {
            return Ok(());
        }
        match self.status_when_stopped(true) {
            VirtualCameraStatus::Ready => {}
            VirtualCameraStatus::Unsupported { reason }
            | VirtualCameraStatus::NotInstalled { reason } => {
                return Err(ApplicationError::Adapter(format!(
                    "virtual camera unavailable: {reason}"
                )));
            }
            VirtualCameraStatus::Running => return Ok(()),
        }
        let session = self.start_kept(name.as_str())?;
        let link = Arc::new(RingLink::new(self.names.ring.clone(), self.layout));
        let sink = RingSink::new(Arc::clone(&link));
        let worker = match FrameWorker::spawn("virtual camera writer", sink) {
            Ok(worker) => worker,
            Err(error) => {
                if let Err(shutdown) = session.shutdown() {
                    warn!("virtual camera: {shutdown}");
                }
                return Err(error);
            }
        };
        *running = Some(Running {
            session,
            link,
            worker,
        });
        self.active.store(true, Ordering::Release);
        info!("virtual camera started");
        Ok(())
    }

    fn stop(&self) -> Result<(), ApplicationError> {
        let running = {
            let mut running = self.running()?;
            self.active.store(false, Ordering::Release);
            running.take()
        };
        running.map_or(Ok(()), Self::shut_down)
    }

    fn list(&self, name: &CameraName) -> Result<bool, ApplicationError> {
        // Held so that no `start` or `forget` comes in between.
        let running = self.running()?;
        if running.is_some() {
            return Ok(true);
        }
        if self.status_when_stopped(true) != VirtualCameraStatus::Ready {
            return Ok(false);
        }
        self.keep(name.as_str(), |request| {
            self.media_foundation.list_camera(request)
        })?;
        info!("virtual camera listed, off");
        Ok(true)
    }

    fn forget(&self) -> Result<bool, ApplicationError> {
        self.stop()?;
        // Held so that no `start` comes in between.
        let _running = self.running()?;
        let before = self.environment.kept_cameras().len();
        if before == 0 {
            return Ok(false);
        }
        let (kept, failure) = self.remove_kept(None);
        self.environment
            .set_kept_cameras(&kept)
            .map_err(|error| ApplicationError::Adapter(format!("virtual camera: {error}")))?;
        failure.map_or(Ok(true), Err)
    }

    fn push_frame(&self, frame: &VideoFrame) -> Result<(), ApplicationError> {
        // Never wait for start() or stop(), which may take a while inside
        // Media Foundation: a frame offered meanwhile is dropped.
        let running = match self.running.try_lock() {
            Ok(running) => running,
            Err(TryLockError::WouldBlock) => return Ok(()),
            Err(TryLockError::Poisoned(_)) => {
                return Err(ApplicationError::Adapter(
                    "virtual camera state lock poisoned".into(),
                ))
            }
        };
        let Some(running) = running.as_ref() else {
            return Ok(());
        };
        check_frame(frame, &self.gpu_warned)?;
        // Cheap early return while no application watches the camera.
        let Some(writer) = running.link.writer() else {
            return Ok(());
        };
        if !writer.reader_streaming(system::now_100ns()) {
            return Ok(());
        }
        running.worker.offer(frame);
        Ok(())
    }

    /// The format the streaming consumer negotiated, read from the frame
    /// ring; `None` while stopped, before a consumer created the ring, or
    /// while none streams. Never waits for `start` or `stop`.
    fn feed_format(&self) -> Option<CameraFeedFormat> {
        if !self.active.load(Ordering::Acquire) {
            return None;
        }
        let writer = self.running.try_lock().ok()?.as_ref()?.link.writer()?;
        if !writer.reader_streaming(system::now_100ns()) {
            return None;
        }
        let format = writer.requested_format(&MEDIA_FORMATS)?;
        Some(CameraFeedFormat {
            width: format.width,
            height: format.height,
            frame_rate: FrameRate {
                num: format.fps_num,
                den: format.fps_den,
            },
        })
    }
}

impl<E, M> Drop for WindowsVirtualCamera<E, M> {
    fn drop(&mut self) {
        let running = self.running.get_mut().ok().and_then(Option::take);
        if let Some(running) = running {
            let Running {
                session,
                link: _,
                mut worker,
            } = running;
            worker.stop();
            if let Err(error) = session.shutdown() {
                warn!("virtual camera: {error}");
            }
        }
    }
}

#[cfg(test)]
mod tests;
