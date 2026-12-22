//! A WASAPI render stream on the default playback device of the machine
//! running the tests (ADR-0199). It opens and starts a real device
//! stream, so it is ignored and runs only when asked for:
//! `cargo test -p openrecord-audio-devices --test wasapi_render_live -- --ignored`.
//! It plays silence only.

#![cfg(windows)]

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::audio::{
    AudioDeviceBackend, AudioFlow, AudioOutputSource, EndpointSelector, RenderBuffer, RenderFormat,
    StreamEnd,
};
use openrecord_audio_devices::wasapi::{MmcssThreads, WasapiBackend};
use openrecord_media_core::SystemMediaClock;

/// Fills every request with silence and counts the frames asked for.
#[derive(Debug)]
struct Silence {
    frames: Arc<AtomicU64>,
}

impl AudioOutputSource for Silence {
    fn on_render(&mut self, buffer: RenderBuffer<'_>) -> u32 {
        buffer.samples.fill(0.0);
        self.frames
            .fetch_add(u64::from(buffer.frames), Ordering::Relaxed);
        buffer.frames
    }

    fn on_stream_end(&mut self, _end: StreamEnd) {}
}

#[test]
#[ignore = "opens and starts a render stream on the real default playback device"]
fn the_default_device_takes_the_engine_format_and_asks_for_frames() {
    let backend = WasapiBackend::new(Arc::new(SystemMediaClock::new()), Arc::new(MmcssThreads));
    let endpoint = backend
        .resolve(&EndpointSelector::Default(AudioFlow::Render))
        .unwrap()
        .info
        .id;
    let format = RenderFormat::new(48_000, 2);
    let pending = backend.open_render(&endpoint, format).unwrap();
    assert!(format.matches(pending.format()));
    assert!(pending.format().buffer_frames > 0);
    let frames = Arc::new(AtomicU64::new(0));
    let handle = pending
        .start(Box::new(Silence {
            frames: Arc::clone(&frames),
        }))
        .unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let metrics = handle.metrics();
    assert!(!handle.has_ended());
    assert!(handle.stop().is_some());
    println!("{metrics:?}");
    assert!(metrics.requests > 0);
    assert_eq!(metrics.underruns, 0);
    assert_eq!(metrics.frames, frames.load(Ordering::Relaxed));
}

#[test]
#[ignore = "reads the real default capture endpoint; activates nothing"]
fn a_capture_endpoint_is_refused_for_playback() {
    let backend = WasapiBackend::new(Arc::new(SystemMediaClock::new()), Arc::new(MmcssThreads));
    let Ok(capture) = backend.resolve(&EndpointSelector::Default(AudioFlow::Capture)) else {
        return;
    };
    let refused = backend
        .open_render(&capture.info.id, RenderFormat::new(48_000, 2))
        .unwrap_err();
    assert!(matches!(
        refused,
        openrecord_application::ports::audio::AudioDeviceError::WrongFlow { .. }
    ));
}
