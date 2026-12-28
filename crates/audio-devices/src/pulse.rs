//! Linux backend: PulseAudio, and PipeWire through pipewire-pulse
//! (ADR-0384).
//!
//! Both answer the PulseAudio native protocol on a socket of the user's
//! session. This backend speaks it directly, with the message types of
//! the `pulseaudio` crate, so no system library is needed and the
//! program starts on a computer without a sound server.
//!
//! - Every call and every stream opens its own connection, a socket of
//!   this computer: nothing is shared, and a server that starts or starts
//!   again later is found by the next call. While none runs, calls fail
//!   with [`AudioDeviceError::Unsupported`] and a sentence that says so.
//! - Outputs and inputs are the endpoints. A loopback stream reads the
//!   monitor of its output.
//! - A stream is recorded in 32-bit floats at the device's rate on its
//!   own thread, promoted to real time, and its packets are timed with
//!   the latency the server reports.
//! - One application is captured by recording each stream it plays and
//!   mixing them, 48 kHz stereo.
//!
//! Nothing here changes a system setting: no default device, volume or
//! format, and no stream of another program is moved.
//!
//! References:
//! <https://www.freedesktop.org/wiki/Software/PulseAudio/Documentation/Developer/>,
//! <https://docs.pipewire.org/page_man_pipewire-pulse_1.html>.

mod address;
mod app_stream;
mod apps;
mod connection;
mod devices;
mod layout;
mod mix;
mod render;
mod stream;
mod thread;
mod timing;
mod wake;
mod watch;
mod wire;

use std::sync::Arc;

use crossbeam_channel::Sender;
use openrecord_application::ports::audio::{
    AudioDeviceBackend, AudioDeviceError, AudioDeviceEvent, AudioDeviceSubscription,
    AudioEndpointId, AudioEndpointInfo, AudioFlow, BufferSize, EndpointDetails, PendingAudioRender,
    PendingAudioStream, RealtimeThreads, RenderFormat, RunningApplication, StreamMode,
    StreamRequest,
};
use openrecord_application::ports::capture::{AudioCaptureSourceDescriptor, CaptureSourceId};
use openrecord_media_core::MediaClock;

use crate::app_audio::ApplicationAudio;
use app_stream::ApplicationStream;
use connection::{Connection, Failure};
use stream::DeviceStream;

/// Backend identifier.
pub const BACKEND_ID: &str = "pulse";

/// The PulseAudio and PipeWire device backend.
#[derive(Debug, Clone)]
pub struct PulseBackend {
    clock: Arc<dyn MediaClock>,
    realtime: Arc<dyn RealtimeThreads>,
}

/// `what` done on a connection of its own.
fn ask<R>(
    what: &str,
    request: impl FnOnce(&mut Connection) -> Result<R, Failure>,
) -> Result<R, AudioDeviceError> {
    Connection::open()
        .and_then(|mut connection| request(&mut connection))
        .map_err(|failure| failure.into_error(what))
}

impl PulseBackend {
    /// A backend stamping packets on `clock` and promoting device threads
    /// with `realtime`. Nothing is opened until it is used.
    #[must_use]
    pub fn new(clock: Arc<dyn MediaClock>, realtime: Arc<dyn RealtimeThreads>) -> Self {
        Self { clock, realtime }
    }

    /// Whether a sound server answers now.
    ///
    /// # Errors
    ///
    /// [`AudioDeviceError::Unsupported`] with a sentence that says what
    /// to start when none does, or why it refused this program.
    pub fn check_server(&self) -> Result<(), AudioDeviceError> {
        ask("connect", |_| Ok(()))
    }

    /// The applications that play sound, one per process, this one left
    /// out. Reads only: no stream is opened.
    ///
    /// # Errors
    ///
    /// The backend's error when what plays cannot be listed.
    pub fn applications(&self) -> Result<Vec<ApplicationAudio>, AudioDeviceError> {
        ask("list what plays", |connection| {
            let listing = apps::list(connection)?;
            apps::applications(connection, &listing)
        })
    }

    fn open(
        &self,
        endpoint: &AudioEndpointId,
        mode: StreamMode,
        period: Option<BufferSize>,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        devices::name_of(endpoint, mode.flow())?;
        let id = endpoint.clone();
        let name = match mode {
            StreamMode::Loopback => "or-pulse-loop",
            StreamMode::Capture => "or-pulse-mic",
        };
        let pending = thread::spawn(
            name,
            endpoint.clone(),
            Arc::clone(&self.clock),
            Arc::clone(&self.realtime),
            move || DeviceStream::open(&id, mode, period),
        )?;
        Ok(Box::new(pending))
    }
}

impl AudioDeviceBackend for PulseBackend {
    fn backend_id(&self) -> &'static str {
        BACKEND_ID
    }

    fn enumerate(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
        ask("list the devices", devices::list)
    }

    fn open_loopback(
        &self,
        render: &AudioEndpointId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        self.open(render, StreamMode::Loopback, None)
    }

    fn open_capture(
        &self,
        capture: &AudioEndpointId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        self.open(capture, StreamMode::Capture, None)
    }

    /// A capture stream is asked for in pieces of the request's period,
    /// moved onto the ones [`endpoint_details`](Self::endpoint_details)
    /// offers.
    fn open_stream(
        &self,
        endpoint: &AudioEndpointId,
        mode: StreamMode,
        request: StreamRequest,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        self.open(endpoint, mode, request.period)
    }

    fn application_sources(&self) -> Result<Vec<AudioCaptureSourceDescriptor>, AudioDeviceError> {
        Ok(apps::sources(&self.applications()?))
    }

    fn running_applications(&self) -> Result<Vec<RunningApplication>, AudioDeviceError> {
        Ok(apps::running(&self.applications()?))
    }

    /// Every stream the application plays and those of the processes it
    /// started, on every output, as 48 kHz stereo; silence while there is
    /// none, until it exits.
    ///
    /// # Errors
    ///
    /// [`AudioDeviceError::NotFound`] for an id that is not an
    /// application's or whose application plays nothing now.
    fn open_application(
        &self,
        source: &CaptureSourceId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        let saved = apps::parse_source(source).ok_or(AudioDeviceError::NotFound)?;
        let target =
            apps::resolve(&saved, &self.applications()?).ok_or(AudioDeviceError::NotFound)?;
        let pending = thread::spawn(
            "or-pulse-app",
            AudioEndpointId::new(source.as_str()),
            Arc::clone(&self.clock),
            Arc::clone(&self.realtime),
            move || ApplicationStream::open(target),
        )?;
        Ok(Box::new(pending))
    }

    /// The server converts `format` to the device's.
    fn open_render(
        &self,
        render: &AudioEndpointId,
        format: RenderFormat,
    ) -> Result<Box<dyn PendingAudioRender>, AudioDeviceError> {
        devices::name_of(render, AudioFlow::Render)?;
        let pending = render::open(render.clone(), format, Arc::clone(&self.realtime))?;
        Ok(Box::new(pending))
    }

    /// Works without a server too: its devices are reported as added when
    /// one starts.
    fn subscribe(
        &self,
        events: Sender<AudioDeviceEvent>,
    ) -> Result<Box<dyn AudioDeviceSubscription>, AudioDeviceError> {
        Ok(Box::new(watch::subscribe(events)?))
    }

    fn endpoint_details(&self, id: &AudioEndpointId) -> Result<EndpointDetails, AudioDeviceError> {
        ask("read the device", |connection| {
            devices::details(connection, id)
        })
    }
}
