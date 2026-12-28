//! Audio devices of macOS through Core Audio (ADR-0387).
//!
//! - Microphones and other inputs are read by an I/O procedure on the
//!   device (`stream`), which only runs for the input side: a device
//!   with both directions does not start playing.
//! - Playback is Apple's output unit, which converts to the device's rate
//!   (`render`).
//! - What an output plays, and what an application plays, are process taps
//!   (macOS 14.4, `tap`) read the same way.
//! - The system owns the real-time threads, which Core Audio promotes
//!   itself: [`TimeConstraintThreads`] is for the engine's own.
//!
//! Nothing here changes a setting of the system: no default device, no
//! rate, no volume. The buffer size a stream asks for is this
//! application's own on the device, given back when the stream closes.
//!
//! Recording needs the user's permission, asked by macOS:
//! `NSMicrophoneUsageDescription` and `NSAudioCaptureUsageDescription`
//! must be in the application's `Info.plist`. A refusal of the microphone
//! is said ([`AudioDeviceError::Unsupported`]); macOS gives no way to read
//! that of the taps, whose sound is then silence.
//!
//! References:
//! <https://developer.apple.com/documentation/coreaudio>,
//! <https://developer.apple.com/documentation/coreaudio/capturing-system-audio-with-core-audio-taps>,
//! <https://developer.apple.com/documentation/technotes/tn2091-device-input-using-the-hal-output-audio-unit>.

use std::sync::Arc;

use crossbeam_channel::Sender;
use openrecord_application::ports::audio::{
    AudioDeviceBackend, AudioDeviceError, AudioDeviceEvent, AudioDeviceSubscription,
    AudioEndpointId, AudioEndpointInfo, AudioFlow, BufferSize, EndpointDetails, PendingAudioRender,
    PendingAudioStream, RenderFormat, RunningApplication, StreamMode, StreamRequest,
};
use openrecord_application::ports::capture::{AudioCaptureSourceDescriptor, CaptureSourceId};
use openrecord_media_core::MediaClock;

use crate::mac_audio::{
    application_source, group_processes, parse_application_source, running_application,
    AudioApplication,
};

mod clock;
mod enumerate;
mod gate;
mod notify;
mod permission;
mod property;
mod realtime;
mod render;
mod stream;
mod tap;

pub use realtime::TimeConstraintThreads;

/// Identifier of this backend.
pub const BACKEND_ID: &str = "coreaudio";

/// The rate application sources are announced at when no output says one.
const USUAL_RATE: u32 = 48_000;

/// [`AudioDeviceBackend`] over Core Audio.
#[derive(Debug)]
pub struct CoreAudioBackend {
    clock: Arc<dyn MediaClock>,
}

impl CoreAudioBackend {
    /// A backend whose packets are timed on `clock`.
    #[must_use]
    pub fn new(clock: Arc<dyn MediaClock>) -> Self {
        Self { clock }
    }

    /// Whether what the computer and its applications play can be
    /// recorded on this macOS.
    ///
    /// # Errors
    ///
    /// [`AudioDeviceError::Unsupported`] saying which macOS is needed.
    pub fn taps_available() -> Result<(), AudioDeviceError> {
        tap::available()
    }

    /// Open the input `endpoint` with an I/O buffer as close as the device
    /// takes to `period`, the device's current one for `None`.
    ///
    /// # Errors
    ///
    /// As [`AudioDeviceBackend::open_capture`].
    pub fn open_with_period(
        &self,
        endpoint: &AudioEndpointId,
        period: Option<BufferSize>,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        let device = enumerate::find(endpoint, AudioFlow::Capture)?;
        permission::microphone()?;
        Ok(Box::new(stream::open(
            endpoint.clone(),
            stream::Source::Device { device, period },
            self.clock.as_ref(),
        )?))
    }

    fn applications() -> Result<Vec<AudioApplication>, AudioDeviceError> {
        tap::available()?;
        Ok(group_processes(
            &enumerate::processes()?,
            std::process::id(),
        ))
    }
}

impl AudioDeviceBackend for CoreAudioBackend {
    fn backend_id(&self) -> &'static str {
        BACKEND_ID
    }

    fn enumerate(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
        enumerate::endpoints()
    }

    fn open_loopback(
        &self,
        render: &AudioEndpointId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        let device = enumerate::find(render, AudioFlow::Render)?;
        let tap = tap::Tap::of_output(device)?;
        Ok(Box::new(stream::open(
            render.clone(),
            stream::Source::Tap {
                tap,
                follow: stream::Follow::Output(device),
            },
            self.clock.as_ref(),
        )?))
    }

    fn open_capture(
        &self,
        capture: &AudioEndpointId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        self.open_with_period(capture, None)
    }

    fn open_stream(
        &self,
        endpoint: &AudioEndpointId,
        mode: StreamMode,
        request: StreamRequest,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        match mode {
            StreamMode::Loopback => self.open_loopback(endpoint),
            StreamMode::Capture => self.open_with_period(endpoint, request.period),
        }
    }

    fn application_sources(&self) -> Result<Vec<AudioCaptureSourceDescriptor>, AudioDeviceError> {
        let rate = enumerate::default_output_rate().unwrap_or(USUAL_RATE);
        Ok(Self::applications()?
            .iter()
            .map(|application| application_source(application, rate))
            .collect())
    }

    fn running_applications(&self) -> Result<Vec<RunningApplication>, AudioDeviceError> {
        Ok(Self::applications()?
            .iter()
            .map(running_application)
            .collect())
    }

    fn open_application(
        &self,
        source: &CaptureSourceId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        tap::available()?;
        let name = parse_application_source(source).ok_or(AudioDeviceError::NotFound)?;
        let application = Self::applications()?
            .into_iter()
            .find(|application| application.name == name)
            .ok_or(AudioDeviceError::NotFound)?;
        let tap = tap::Tap::of_processes(&application.objects)?;
        Ok(Box::new(stream::open(
            AudioEndpointId::new(source.as_str()),
            stream::Source::Tap {
                tap,
                follow: stream::Follow::Application(application),
            },
            self.clock.as_ref(),
        )?))
    }

    fn open_render(
        &self,
        render: &AudioEndpointId,
        format: RenderFormat,
    ) -> Result<Box<dyn PendingAudioRender>, AudioDeviceError> {
        let device = enumerate::find(render, AudioFlow::Render)?;
        Ok(Box::new(render::open(render.clone(), device, format)?))
    }

    fn subscribe(
        &self,
        events: Sender<AudioDeviceEvent>,
    ) -> Result<Box<dyn AudioDeviceSubscription>, AudioDeviceError> {
        Ok(Box::new(notify::subscribe(events)?))
    }

    fn endpoint_details(&self, id: &AudioEndpointId) -> Result<EndpointDetails, AudioDeviceError> {
        enumerate::details(id)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use objc2_core_audio::kAudioDevicePropertyNominalSampleRate;
    use openrecord_application::ports::audio::{AudioInputSink, InputPacket, StreamEnd};
    use openrecord_media_core::SystemMediaClock;

    use super::property::{global, set};
    use super::*;

    #[derive(Debug)]
    struct Nothing;

    impl AudioInputSink for Nothing {
        fn on_packet(&mut self, _packet: InputPacket<'_>) {}

        fn on_stream_end(&mut self, end: StreamEnd) {
            assert_eq!(end, StreamEnd::DeviceLost);
        }
    }

    #[test]
    #[ignore = "changes the rate of a null audio device for a moment"]
    fn a_new_rate_ends_the_stream_and_is_said_live() {
        let backend = CoreAudioBackend::new(Arc::new(SystemMediaClock::new()));
        let Some(null) = backend.enumerate().unwrap().into_iter().find(|endpoint| {
            endpoint.flow == AudioFlow::Capture && endpoint.name.contains("Null Audio")
        }) else {
            println!("SKIPPED: this Mac has no null audio device");
            return;
        };
        let (events, received) = crossbeam_channel::bounded(32);
        let subscription = backend.subscribe(events).unwrap();
        let pending = backend.open_capture(&null.id).unwrap();
        let rate = pending.format().sample_rate;
        let handle = pending.start(Box::new(Nothing)).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert!(!handle.has_ended());
        let device = enumerate::find(&null.id, AudioFlow::Capture).unwrap();
        let address = global(kAudioDevicePropertyNominalSampleRate);
        let other: f64 = if rate == 48_000 { 44_100.0 } else { 48_000.0 };
        set(device, address, other).unwrap();
        std::thread::sleep(Duration::from_secs(1));
        let ended = handle.has_ended();
        let sink = handle.stop();
        set(device, address, f64::from(rate)).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let events: Vec<_> = received.try_iter().collect();
        println!("{events:?}");
        assert!(ended && sink.is_some());
        assert!(events.contains(&AudioDeviceEvent::FormatChanged(null.id)));
        assert!(!subscription.take_missed_events());
    }
}
