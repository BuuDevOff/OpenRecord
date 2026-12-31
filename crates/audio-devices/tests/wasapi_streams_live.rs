//! WASAPI streams asked for a device period, and process loopback
//! streams, on the machine running the tests (ADR-0201).
//!
//! Every test that opens a stream is ignored and runs only when asked
//! for: `cargo test -p openrecord-audio-devices --test wasapi_streams_live -- --ignored`.
//! They initialise audio clients on real devices (the capture one turns
//! on the microphone indicator) but never start a stream. The one test
//! that is not ignored refuses a source id before anything is listed or
//! activated.

#![cfg(windows)]

use std::sync::Arc;

use openrecord_application::ports::audio::{
    AudioDeviceBackend, AudioDeviceError, AudioFlow, EndpointSelector, SampleEncoding, StreamMode,
};
use openrecord_application::ports::capture::CaptureSourceId;
use openrecord_audio_devices::app_audio::process_loopback_documented;
use openrecord_audio_devices::wasapi::{MmcssThreads, WasapiBackend};
use openrecord_media_core::SystemMediaClock;

fn backend() -> WasapiBackend {
    WasapiBackend::new(Arc::new(SystemMediaClock::new()), Arc::new(MmcssThreads))
}

/// Touches no device: the build check runs first, then the id is
/// refused before any session is listed.
#[test]
fn an_id_that_is_not_an_application_is_refused_before_anything_is_activated() {
    let backend = backend();
    let opened = backend.open_application(&CaptureSourceId::new("wasapi-loopback:speakers"));
    let expected = match backend.windows_build() {
        Some(build) if process_loopback_documented(build) => "not found",
        _ => "unsupported",
    };
    match opened {
        Err(AudioDeviceError::NotFound) => assert_eq!(expected, "not found"),
        Err(AudioDeviceError::Unsupported(_)) => assert_eq!(expected, "unsupported"),
        other => panic!("unexpected: {other:?}"),
    }
}

#[test]
#[ignore = "initialises an audio client on the default microphone"]
fn a_capture_stream_asked_for_the_shortest_period_runs_at_one_the_engine_takes() {
    let backend = backend();
    let microphone = backend
        .resolve(&EndpointSelector::Default(AudioFlow::Capture))
        .unwrap()
        .info
        .id;
    let Some(range) = backend.endpoint_details(&microphone).unwrap().buffer else {
        println!("the microphone reports no range");
        return;
    };
    let shortest = range.nearest(0).unwrap();
    let pending = backend
        .open_with_period(&microphone, StreamMode::Capture, Some(shortest))
        .unwrap();
    let format = *pending.format();
    println!(
        "asked {:?}, running at {:?}, buffer {} frames",
        shortest.duration(),
        format.device_period,
        format.buffer_frames
    );
    assert!(!format.device_period.is_zero());
    drop(pending);
}

#[test]
#[ignore = "initialises a process loopback client for the first application with sound"]
fn the_first_application_with_sessions_opens_as_a_48_khz_stereo_process_loopback() {
    let backend = backend();
    let sources = match backend.application_sources() {
        Ok(sources) => sources,
        Err(AudioDeviceError::Unsupported(reason)) => {
            println!("{reason}");
            return;
        }
        Err(error) => panic!("{error}"),
    };
    let Some(source) = sources.first() else {
        println!("no application has an audio session");
        return;
    };
    let pending = backend.open_application(&source.id).unwrap();
    let format = *pending.format();
    assert_eq!(format.sample_rate, 48_000);
    assert_eq!(format.channels, 2);
    assert_eq!(format.encoding, SampleEncoding::Int16);
    assert!(format.buffer_frames > 0);
    println!(
        "period {:?}, buffer {} frames",
        format.device_period, format.buffer_frames
    );
    drop(pending);
}

/// Counts what a stream delivers; keeps no sample.
#[derive(Debug, Default)]
struct Counting;

impl openrecord_application::ports::audio::AudioInputSink for Counting {
    fn on_packet(&mut self, _packet: openrecord_application::ports::audio::InputPacket<'_>) {}

    fn on_stream_end(&mut self, _end: openrecord_application::ports::audio::StreamEnd) {}
}

#[test]
#[ignore = "runs a process loopback stream of every application with sound for a second"]
fn every_application_with_sessions_runs_and_stops() {
    let backend = backend();
    let sources = match backend.application_sources() {
        Ok(sources) => sources,
        Err(AudioDeviceError::Unsupported(reason)) => {
            println!("{reason}");
            return;
        }
        Err(error) => panic!("{error}"),
    };
    println!("{} applications", sources.len());
    for (index, source) in sources.iter().enumerate() {
        let pending = match backend.open_application(&source.id) {
            Ok(pending) => pending,
            Err(error) => {
                println!("{index}: not opened: {error}");
                continue;
            }
        };
        let running = pending.start(Box::new(Counting)).unwrap();
        std::thread::sleep(std::time::Duration::from_secs(1));
        let metrics = running.metrics();
        let ended = running.has_ended();
        drop(running.stop());
        println!(
            "{index}: {} packets, {} frames, ended early: {ended}",
            metrics.packets, metrics.frames
        );
    }
}
