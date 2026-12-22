//! A source's buffer size asked of its device through the engine
//! (ADR-0285): the engine opens the source's stream with the request, a
//! running stream is closed and opened again with a new one (retried
//! when that open fails), the same request again opens nothing, and a
//! request made before the source is in the plan is used at its first
//! open.

use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::audio::{
    AudioFlow, BufferSize, BufferSizeRange, EndpointDetails, EndpointSelector, StreamMode,
    StreamRequest,
};
use openrecord_application::ports::audio_engine::{
    AudioEnginePort, MixPlan, SourceKey, SourcePlan,
};
use openrecord_audio::testing::fake_backend::{default_format, FakeDeviceBackend, FakeStream};
use openrecord_audio::{AudioEngine, AudioEngineConfig, ManualDriver};
use openrecord_media_core::{ManualMediaClock, MediaClock, Timestamp};

const MIC: SourceKey = SourceKey(7);

/// A microphone that takes periods of 96 to 960 frames in steps of 48,
/// 480 by default, at 48 kHz.
fn microphone(backend: &FakeDeviceBackend) {
    backend.add_endpoint("mic", "Mic", AudioFlow::Capture, default_format(48_000, 2));
    backend.set_endpoint_details(
        "mic",
        &EndpointDetails {
            buffer: Some(BufferSizeRange {
                sample_rate: 48_000,
                min_frames: 96,
                max_frames: 960,
                step_frames: 48,
                default_frames: 480,
            }),
            physical_device: None,
        },
    );
}

fn engine(backend: &FakeDeviceBackend) -> (AudioEngine, ManualDriver) {
    engine_on(backend, &clock())
}

fn clock() -> Arc<ManualMediaClock> {
    let clock = Arc::new(ManualMediaClock::new());
    clock.set(Timestamp::from_nanos(10_000_000_000)).unwrap();
    clock
}

fn engine_on(
    backend: &FakeDeviceBackend,
    clock: &Arc<ManualMediaClock>,
) -> (AudioEngine, ManualDriver) {
    AudioEngine::manual(
        &AudioEngineConfig {
            drift_correction: false,
            ..AudioEngineConfig::default()
        },
        Arc::new(backend.clone()),
        Arc::clone(clock) as Arc<dyn MediaClock>,
    )
    .unwrap()
}

fn plan() -> MixPlan {
    MixPlan {
        sources: vec![SourcePlan {
            key: MIC,
            label: "Mic".into(),
            endpoint: EndpointSelector::Default(AudioFlow::Capture),
            mode: StreamMode::Capture,
            gain: 1.0,
            muted: false,
            sync_offset: Duration::ZERO,
        }],
        graph: None,
        effects: None,
    }
}

fn frames(frames: u32) -> StreamRequest {
    StreamRequest::with_period(BufferSize {
        frames,
        sample_rate: 48_000,
    })
}

fn running(backend: &FakeDeviceBackend) -> Vec<FakeStream> {
    backend.running_streams()
}

/// The device period of the one running stream.
fn period(backend: &FakeDeviceBackend) -> Duration {
    let streams = running(backend);
    assert_eq!(streams.len(), 1, "one stream runs");
    streams[0].format().device_period
}

#[test]
fn a_request_made_before_the_plan_opens_the_first_stream_with_it() {
    let backend = FakeDeviceBackend::new();
    microphone(&backend);
    let (engine, _driver) = engine(&backend);
    engine.set_stream_request(MIC, frames(144));
    assert!(backend.streams().is_empty(), "nothing opens before a plan");
    engine.apply(plan()).unwrap();
    assert_eq!(backend.streams().len(), 1);
    assert_eq!(period(&backend), Duration::from_millis(3));
    let metrics = engine.metrics();
    let source = metrics.sources.iter().find(|s| s.key == MIC).unwrap();
    assert_eq!(
        source.format.map(|format| format.device_period),
        Some(Duration::from_millis(3))
    );
    engine.shutdown();
}

#[test]
fn a_new_request_reopens_a_running_stream_and_the_same_one_does_not() {
    let backend = FakeDeviceBackend::new();
    microphone(&backend);
    let (engine, mut driver) = engine(&backend);
    engine.apply(plan()).unwrap();
    driver.control_tick();
    let first = running(&backend);
    assert_eq!(first.len(), 1);
    assert_eq!(period(&backend), Duration::from_millis(10));

    engine.set_stream_request(MIC, frames(240));
    driver.control_tick();
    assert_eq!(backend.streams().len(), 2, "one more stream was opened");
    assert!(first[0].is_stopped(), "the old stream stopped");
    assert_eq!(period(&backend), Duration::from_millis(5));

    engine.set_stream_request(MIC, frames(240));
    driver.control_tick();
    assert_eq!(backend.streams().len(), 2, "the same request opens nothing");

    engine.set_stream_request(MIC, StreamRequest::DEFAULT);
    driver.control_tick();
    assert_eq!(backend.streams().len(), 3);
    assert_eq!(period(&backend), Duration::from_millis(10));
    let metrics = engine.metrics();
    let source = metrics.sources.iter().find(|s| s.key == MIC).unwrap();
    assert_eq!(source.reopens, 2);
    engine.shutdown();
}

#[test]
fn a_request_is_kept_while_the_source_leaves_the_plan_and_comes_back() {
    let backend = FakeDeviceBackend::new();
    microphone(&backend);
    let (engine, _driver) = engine(&backend);
    engine.apply(plan()).unwrap();
    engine.set_stream_request(MIC, frames(96));
    assert_eq!(period(&backend), Duration::from_millis(2));
    engine.apply(MixPlan::default()).unwrap();
    assert!(running(&backend).is_empty(), "the source left the plan");
    engine.apply(plan()).unwrap();
    assert_eq!(period(&backend), Duration::from_millis(2));
    engine.shutdown();
}

#[test]
fn a_new_request_closes_the_stream_before_it_opens_the_next_and_retries_a_failure() {
    let backend = FakeDeviceBackend::new();
    microphone(&backend);
    let clock = clock();
    let (engine, mut driver) = engine_on(&backend, &clock);
    engine.apply(plan()).unwrap();
    assert_eq!(period(&backend), Duration::from_millis(10));

    backend.fail_next_opens(1);
    engine.set_stream_request(MIC, frames(240));
    assert!(
        running(&backend).is_empty(),
        "the old stream closed before the new one was opened"
    );
    clock.set(Timestamp::from_nanos(15_000_000_000)).unwrap();
    driver.control_tick();
    assert_eq!(period(&backend), Duration::from_millis(5));
    engine.shutdown();
}
