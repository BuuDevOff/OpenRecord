//! WASAPI backend (Windows 10 1703 and later).
//!
//! - Enumeration and notifications use the MMDevice API, reading
//!   endpoint properties with `OpenPropertyStore(STGM_READ)` only.
//! - Every stream runs on its own device thread, which creates, uses and
//!   releases all of the stream's COM objects: nothing COM crosses a
//!   thread. The thread initialises an event-driven shared-mode
//!   `IAudioClient` (loopback on render endpoints, capture on capture
//!   endpoints) in the endpoint's mix format, reports the format, then
//!   waits for the engine's sink before starting.
//! - A capture stream may ask for a device period
//!   ([`WasapiBackend::open_with_period`]): it gets the closest one the
//!   engine takes through `IAudioClient3`, or the engine's own (ADR-0201).
//! - Per-application audio is a process loopback, activated with
//!   `ActivateAudioInterfaceAsync` ([`WasapiBackend::open_application`]),
//!   offered only on a Windows build that documents it (ADR-0201).
//! - Render (playback) streams work the other way on their own device
//!   thread: an event-driven shared-mode render client in the engine's
//!   float format, converted by the audio engine to the mix format, fed
//!   by the engine's source (ADR-0199).
//! - The device thread joins MMCSS "Pro Audio" through
//!   [`RealtimeThreads`](openrecord_application::ports::audio::RealtimeThreads)
//!   and maps WASAPI's QPC capture times to the media clock.
//!
//! Nothing here changes a system setting: no default device, volume,
//! format or exclusive-mode change.
//!
//! References:
//! <https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudioclient-initialize>,
//! <https://learn.microsoft.com/en-us/windows/win32/coreaudio/loopback-recording>,
//! <https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudiocaptureclient-getbuffer>,
//! <https://learn.microsoft.com/en-us/windows/win32/api/mmdeviceapi/nn-mmdeviceapi-immnotificationclient>,
//! <https://learn.microsoft.com/en-us/windows/win32/coreaudio/endpoint-id-strings>,
//! <https://learn.microsoft.com/en-us/windows/win32/api/avrt/nf-avrt-avsetmmthreadcharacteristicsw>.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

mod clock;
mod com;
mod details;
mod enumerate;
mod mmcss;
mod notify;
mod os_build;
mod process_loopback;
mod render;
mod sessions;
mod stream;

use std::sync::Arc;

use crossbeam_channel::Sender;
use openrecord_application::ports::audio::{
    AudioDeviceBackend, AudioDeviceError, AudioDeviceEvent, AudioDeviceSubscription,
    AudioEndpointId, AudioEndpointInfo, BufferSize, EndpointDetails, PendingAudioRender,
    PendingAudioStream, RealtimeThreads, RenderFormat, RunningApplication, StreamMode,
    StreamRequest,
};
use openrecord_application::ports::capture::{AudioCaptureSourceDescriptor, CaptureSourceId};
use openrecord_media_core::MediaClock;

use crate::app_audio::{
    group_sessions, offerable_application_sources, process_loopback_gate, running_applications,
    ApplicationAudio, ApplicationSourceId,
};
use stream::StreamTarget;

pub use mmcss::MmcssThreads;

/// Backend identifier.
pub const BACKEND_ID: &str = "wasapi";

/// The WASAPI device backend.
#[derive(Debug, Clone)]
pub struct WasapiBackend {
    clock: Arc<dyn MediaClock>,
    realtime: Arc<dyn RealtimeThreads>,
    windows_build: Option<u32>,
}

impl WasapiBackend {
    /// A backend stamping packets on `clock` and promoting device threads
    /// with `realtime`. It reads the Windows build once, to know whether
    /// per-application audio may be offered.
    #[must_use]
    pub fn new(clock: Arc<dyn MediaClock>, realtime: Arc<dyn RealtimeThreads>) -> Self {
        Self {
            clock,
            realtime,
            windows_build: os_build::windows_build(),
        }
    }

    /// The Windows build the backend checks per-application audio
    /// against, `None` when it could not be read.
    #[must_use]
    pub fn windows_build(&self) -> Option<u32> {
        self.windows_build
    }

    /// Open a `mode` stream on endpoint `id` at the device period closest
    /// to `period` that the engine takes (`None` for the engine's own,
    /// ADR-0201). Only a capture stream on an endpoint with
    /// `IAudioClient3` can ask for a period; a loopback stream, or one
    /// whose period the engine refuses, runs at the engine's period. The
    /// format's `device_period` is the period the stream got.
    ///
    /// # Errors
    ///
    /// As [`AudioDeviceBackend::open_capture`] and
    /// [`AudioDeviceBackend::open_loopback`].
    pub fn open_with_period(
        &self,
        id: &AudioEndpointId,
        mode: StreamMode,
        period: Option<BufferSize>,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        let pending = stream::open(
            id.clone(),
            StreamTarget::Endpoint { mode, period },
            Arc::clone(&self.clock),
            Arc::clone(&self.realtime),
        )?;
        Ok(Box::new(pending))
    }

    /// The applications that have audio sessions on an active render
    /// endpoint, one per process, this process left out (ADR-0137).
    /// Reads the audio policy only: no stream is opened. Each can be
    /// described as a capture source with
    /// [`application_source`](crate::app_audio::application_source).
    pub fn applications(&self) -> Result<Vec<ApplicationAudio>, AudioDeviceError> {
        let rows = com::with_mta(sessions::list)?;
        Ok(group_sessions(
            &rows,
            std::process::id(),
            sessions::executable_of,
        ))
    }
}

impl AudioDeviceBackend for WasapiBackend {
    fn backend_id(&self) -> &'static str {
        BACKEND_ID
    }

    fn enumerate(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
        com::with_mta(enumerate::list)
    }

    fn open_loopback(
        &self,
        render: &AudioEndpointId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        self.open_with_period(render, StreamMode::Loopback, None)
    }

    fn open_capture(
        &self,
        capture: &AudioEndpointId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        self.open_with_period(capture, StreamMode::Capture, None)
    }

    /// [`open_with_period`](WasapiBackend::open_with_period) with the
    /// request's period.
    fn open_stream(
        &self,
        endpoint: &AudioEndpointId,
        mode: StreamMode,
        request: StreamRequest,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        self.open_with_period(endpoint, mode, request.period)
    }

    /// The applications that may be offered as capture sources on this
    /// Windows build (ADR-0137, ADR-0201): [`applications`](Self::applications),
    /// each described as a source, once the build check lets them
    /// through. Reads the audio policy only: no stream is opened.
    ///
    /// # Errors
    ///
    /// [`AudioDeviceError::Unsupported`] on a build before process
    /// loopback is documented, or one that could not be read (checked
    /// before any session is listed); the backend's error when the
    /// sessions cannot be listed.
    fn application_sources(&self) -> Result<Vec<AudioCaptureSourceDescriptor>, AudioDeviceError> {
        process_loopback_gate(self.windows_build)?;
        offerable_application_sources(self.windows_build, &self.applications()?)
    }

    /// The applications an input can name by executable (ADR-0323), once
    /// the build check lets them through. Reads the audio policy only.
    fn running_applications(&self) -> Result<Vec<RunningApplication>, AudioDeviceError> {
        process_loopback_gate(self.windows_build)?;
        running_applications(self.windows_build, &self.applications()?)
    }

    /// Negotiate a process loopback stream for the application capture
    /// source `source` (an id [`application_sources`](Self::application_sources)
    /// gave, ADR-0201): its process, found again by executable after a
    /// restart, and its children, mixed on every endpoint, as 48 kHz
    /// stereo. The stream is reported under the source id.
    ///
    /// # Errors
    ///
    /// [`AudioDeviceError::Unsupported`] on a Windows build the check
    /// refuses (before anything is listed or activated);
    /// [`AudioDeviceError::NotFound`] for an id that is not an
    /// application's or whose application no longer has audio sessions;
    /// the backend's error when activation or initialisation fails.
    fn open_application(
        &self,
        source: &CaptureSourceId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        process_loopback_gate(self.windows_build)?;
        let id = ApplicationSourceId::parse(source).ok_or(AudioDeviceError::NotFound)?;
        let target = id
            .resolve(&self.applications()?)
            .ok_or(AudioDeviceError::NotFound)?;
        let pending = stream::open(
            AudioEndpointId::new(source.as_str()),
            StreamTarget::Process(target),
            Arc::clone(&self.clock),
            Arc::clone(&self.realtime),
        )?;
        Ok(Box::new(pending))
    }

    /// An event-driven shared-mode render client that takes `format` as
    /// interleaved float and lets the audio engine convert it to the
    /// endpoint's mix format (ADR-0199).
    fn open_render(
        &self,
        render: &AudioEndpointId,
        format: RenderFormat,
    ) -> Result<Box<dyn PendingAudioRender>, AudioDeviceError> {
        let pending = render::open(render.clone(), format, Arc::clone(&self.realtime))?;
        Ok(Box::new(pending))
    }

    fn subscribe(
        &self,
        events: Sender<AudioDeviceEvent>,
    ) -> Result<Box<dyn AudioDeviceSubscription>, AudioDeviceError> {
        Ok(Box::new(notify::subscribe(events)?))
    }

    /// The container id from the property store and the shared-mode
    /// periods of an activated, never initialised, audio client
    /// (ADR-0137).
    fn endpoint_details(&self, id: &AudioEndpointId) -> Result<EndpointDetails, AudioDeviceError> {
        com::with_mta(|| details::read(id))
    }
}

/// `HRESULT_FROM_WIN32(ERROR_NOT_FOUND)`, returned by
/// `IMMDeviceEnumerator::GetDevice` for an unknown id.
const E_NOTFOUND: ::windows::core::HRESULT =
    ::windows::core::HRESULT(i32::from_ne_bytes(0x8007_0490_u32.to_ne_bytes()));

/// A backend error with context.
fn backend_error(what: &str, error: &::windows::core::Error) -> AudioDeviceError {
    let code = error.code();
    if code == ::windows::Win32::Media::Audio::AUDCLNT_E_DEVICE_INVALIDATED {
        AudioDeviceError::DeviceLost
    } else if code == E_NOTFOUND {
        AudioDeviceError::NotFound
    } else {
        AudioDeviceError::Backend {
            backend: BACKEND_ID,
            message: format!("{what}: {error}"),
        }
    }
}
