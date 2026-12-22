//! Settings > Audio over a manually stepped engine and the fake device
//! backend: nothing real is opened.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use crossbeam_channel::Sender;
use openrecord_application::errors::ApplicationError;
use openrecord_application::in_memory::InMemoryAudioRoutingRepository;
use openrecord_application::ports::audio::{
    AudioDeviceEvent, AudioDeviceSubscription, AudioFlow, BufferSizeError, EndpointDetails,
    PendingAudioStream, PhysicalDeviceId,
};
use openrecord_application::ports::audio_device_settings::buffer_sizes::InMemoryBufferSizes;
use openrecord_application::ports::audio_device_settings::{
    BufferChoice, InputDeviceState, SharedBuffer,
};
use openrecord_application::ports::audio_routing::AudioPresetCodec;
use openrecord_domain::audio_routing::{
    default_document, AudioRoutingState, InputId, InputKind, MonitorMode, RoutingPreset,
};
use openrecord_media_core::{ManualMediaClock, MediaClock, Timestamp};

use super::*;
use crate::testing::fake_backend::{default_format, FakeDeviceBackend};
use crate::{AudioEngineConfig, ManualDriver};

/// Presets are not used here.
struct NoCodec;

impl AudioPresetCodec for NoCodec {
    fn encode(&self, _: &RoutingPreset) -> Result<Vec<u8>, ApplicationError> {
        Err(ApplicationError::Adapter("no preset codec".into()))
    }

    fn decode(&self, _: &[u8]) -> Result<RoutingPreset, ApplicationError> {
        Err(ApplicationError::Adapter("no preset codec".into()))
    }
}

/// The fake backend, counting what lists or reads the devices.
#[derive(Debug)]
struct Counting {
    inner: FakeDeviceBackend,
    reads: AtomicUsize,
    /// A device open at a short period opens a second stream that asks
    /// for another one at its default, as WASAPI does (ADR-0201).
    keeps_one_period: AtomicBool,
}

impl Counting {
    fn reads(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }
}

impl AudioDeviceBackend for Counting {
    fn backend_id(&self) -> &'static str {
        "counting"
    }

    fn enumerate(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.inner.enumerate()
    }

    fn open_loopback(
        &self,
        render: &AudioEndpointId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        self.inner.open_loopback(render)
    }

    fn open_capture(
        &self,
        capture: &AudioEndpointId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        self.inner.open_capture(capture)
    }

    fn open_stream(
        &self,
        endpoint: &AudioEndpointId,
        mode: StreamMode,
        request: StreamRequest,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        let default = Duration::from_millis(10);
        let kept = self.inner.running_streams().iter().any(|stream| {
            let period = stream.format().device_period;
            stream.endpoint() == endpoint
                && period != default
                && request
                    .period
                    .is_some_and(|asked| asked.duration() != period)
        });
        let request = if kept && self.keeps_one_period.load(Ordering::SeqCst) {
            StreamRequest::DEFAULT
        } else {
            request
        };
        self.inner.open_stream(endpoint, mode, request)
    }

    fn subscribe(
        &self,
        events: Sender<AudioDeviceEvent>,
    ) -> Result<Box<dyn AudioDeviceSubscription>, AudioDeviceError> {
        self.inner.subscribe(events)
    }

    fn endpoint_details(&self, id: &AudioEndpointId) -> Result<EndpointDetails, AudioDeviceError> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.inner.endpoint_details(id)
    }
}

/// A store whose file cannot be read or written.
struct Broken;

impl BufferSizeStore for Broken {
    fn load(&self) -> Result<ChosenBufferSizes, ApplicationError> {
        Err(ApplicationError::Adapter("unreadable".into()))
    }

    fn save(&self, _: &ChosenBufferSizes) -> Result<(), ApplicationError> {
        Err(ApplicationError::Adapter("unwritable".into()))
    }
}

fn range(min: u32, max: u32, step: u32) -> BufferSizeRange {
    BufferSizeRange {
        sample_rate: 48_000,
        min_frames: min,
        max_frames: max,
        step_frames: step,
        default_frames: 480,
    }
}

/// Speakers (the default playback device, periods of 480 frames only)
/// and a microphone (96 to 960 frames in steps of 48, 480 by default)
/// on one physical device.
fn devices() -> Arc<Counting> {
    let backend = FakeDeviceBackend::new();
    backend.add_endpoint(
        "speakers",
        "Speakers",
        AudioFlow::Render,
        default_format(48_000, 2),
    );
    backend.add_endpoint("mic", "Mic", AudioFlow::Capture, default_format(48_000, 1));
    let headset = Some(PhysicalDeviceId::new("headset"));
    backend.set_endpoint_details(
        "speakers",
        &EndpointDetails {
            buffer: Some(range(480, 480, 1)),
            physical_device: headset.clone(),
        },
    );
    backend.set_endpoint_details(
        "mic",
        &EndpointDetails {
            buffer: Some(range(96, 960, 48)),
            physical_device: headset,
        },
    );
    Arc::new(Counting {
        inner: backend,
        reads: AtomicUsize::new(0),
        keeps_one_period: AtomicBool::new(false),
    })
}

/// Desktop Audio and a microphone, in that order.
fn routing() -> (Arc<AudioRoutingService>, SourceKey, SourceKey) {
    let mut document = default_document();
    document
        .add_input_command("Mic", InputKind::DefaultCapture)
        .apply(&mut document)
        .unwrap();
    let desktop = SourceKey(document.inputs[0].id.get());
    let mic = SourceKey(document.inputs[1].id.get());
    let service = AudioRoutingService::open(
        Arc::new(InMemoryAudioRoutingRepository::with(AudioRoutingState {
            document,
            presets: Vec::new(),
            effect_presets: Vec::new(),
        })),
        Arc::new(NoCodec),
    )
    .unwrap();
    (Arc::new(service), desktop, mic)
}

fn engine(backend: &Arc<Counting>) -> (Arc<AudioEngine>, ManualDriver) {
    let clock = Arc::new(ManualMediaClock::new());
    clock.set(Timestamp::from_nanos(10_000_000_000)).unwrap();
    let (engine, driver) = AudioEngine::manual(
        &AudioEngineConfig {
            drift_correction: false,
            ..AudioEngineConfig::default()
        },
        Arc::clone(backend) as Arc<dyn AudioDeviceBackend>,
        clock as Arc<dyn MediaClock>,
    )
    .unwrap();
    (Arc::new(engine), driver)
}

/// The settings, attached to a new engine before the routing opens its
/// streams, as the app starts them.
struct Run {
    settings: EngineDeviceSettings,
    engine: Arc<AudioEngine>,
    _driver: ManualDriver,
}

fn run(
    backend: &Arc<Counting>,
    routing: &Arc<AudioRoutingService>,
    store: Arc<dyn BufferSizeStore>,
) -> Run {
    let settings = EngineDeviceSettings::new(
        Arc::clone(backend) as Arc<dyn AudioDeviceBackend>,
        Arc::clone(routing),
        store,
    );
    let (engine, driver) = engine(backend);
    settings.attach(&engine);
    routing
        .attach_engine(Arc::clone(&engine) as Arc<dyn AudioEnginePort>)
        .unwrap();
    Run {
        settings,
        engine,
        _driver: driver,
    }
}

/// The device periods of the microphone streams opened so far, oldest
/// first.
fn mic_periods(backend: &Counting) -> Vec<Duration> {
    backend
        .inner
        .streams()
        .iter()
        .filter(|stream| stream.endpoint().as_str() == "mic")
        .map(|stream| stream.format().device_period)
        .collect()
}

fn frames(frames: u32) -> BufferSize {
    BufferSize {
        frames,
        sample_rate: 48_000,
    }
}

fn input(report: &AudioDeviceReport, key: SourceKey) -> &InputDevice {
    report.inputs.iter().find(|i| i.source == key).unwrap()
}

#[test]
fn nothing_lists_a_device_before_the_report_and_no_report_comes_before_the_engine() {
    let backend = devices();
    let (routing, _, _) = routing();
    let settings = EngineDeviceSettings::new(
        Arc::clone(&backend) as Arc<dyn AudioDeviceBackend>,
        Arc::clone(&routing),
        Arc::new(InMemoryBufferSizes::default()),
    );
    let refused = settings.report().unwrap_err();
    assert!(matches!(refused, AudioDeviceError::Unsupported(_)));
    assert_eq!(backend.reads(), 0, "creating and asking early read nothing");
    let (engine, _driver) = engine(&backend);
    settings.attach(&engine);
    assert_eq!(backend.reads(), 0, "attaching reads the store only");
    assert!(backend.inner.streams().is_empty());
    engine.shutdown();
}

#[test]
fn the_report_gives_each_input_its_state_and_the_sizes_its_device_takes() {
    let backend = devices();
    let (routing, desktop, mic) = routing();
    let run = run(&backend, &routing, Arc::new(InMemoryBufferSizes::default()));
    let report = run.settings.report().unwrap();
    assert_eq!(report.inputs.len(), 2);
    assert_eq!(report.inputs[0].source, desktop);
    assert_eq!(report.label(mic), Some("Mic"));
    assert_eq!(report.monitor, MonitorReport::Off);
    for item in &report.inputs {
        assert_eq!(item.state, InputDeviceState::Present);
        assert_eq!(item.monitor_latency, None);
    }
    // A loopback runs at its device's own period: one size only.
    assert_eq!(
        input(&report, desktop).buffer,
        BufferChoice::Offered {
            sizes: vec![frames(480)],
            current: frames(480),
            default: Some(frames(480)),
        }
    );
    let BufferChoice::Offered {
        sizes,
        current,
        default,
    } = &input(&report, mic).buffer
    else {
        panic!("the microphone offers sizes");
    };
    assert_eq!(*current, frames(480));
    assert_eq!(*default, Some(frames(480)));
    assert_eq!(sizes.first(), Some(&frames(96)));
    assert!(sizes.contains(&frames(480)));
    run.engine.shutdown();
}

#[test]
fn a_chosen_size_reopens_the_input_is_kept_and_opens_it_at_the_next_start() {
    let backend = devices();
    let (routing, _, mic) = routing();
    let store = Arc::new(InMemoryBufferSizes::default());
    let first = run(&backend, &routing, Arc::clone(&store) as _);
    assert_eq!(mic_periods(&backend), [Duration::from_millis(10)]);

    let set = first.settings.set_buffer_size(mic, Some(144)).unwrap();
    assert_eq!(set, Some(frames(144)));
    assert_eq!(
        mic_periods(&backend),
        [Duration::from_millis(10), Duration::from_millis(3)],
        "the microphone was opened again at the size chosen"
    );
    assert_eq!(
        store.load().unwrap(),
        ChosenBufferSizes::from([(mic, frames(144))])
    );
    let report = first.settings.report().unwrap();
    assert_eq!(
        input(&report, mic).buffer.current_index().map(|_| ()),
        Some(())
    );
    let BufferChoice::Offered { current, .. } = &input(&report, mic).buffer else {
        panic!("sizes offered");
    };
    assert_eq!(*current, frames(144));
    first.engine.shutdown();

    // The next start opens the microphone once, at the kept size.
    let backend = devices();
    let second = run(&backend, &routing, store);
    assert_eq!(mic_periods(&backend), [Duration::from_millis(3)]);
    second.engine.shutdown();
}

#[test]
fn two_inputs_of_one_device_at_two_sizes_both_run_and_the_second_says_at_which() {
    let backend = devices();
    backend.keeps_one_period.store(true, Ordering::SeqCst);
    let mut document = default_document();
    for name in ["Mic", "Mic again"] {
        document
            .add_input_command(name, InputKind::DefaultCapture)
            .apply(&mut document)
            .unwrap();
    }
    let first = SourceKey(document.inputs[1].id.get());
    let second = SourceKey(document.inputs[2].id.get());
    let routing = Arc::new(
        AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::with(AudioRoutingState {
                document,
                presets: Vec::new(),
                effect_presets: Vec::new(),
            })),
            Arc::new(NoCodec),
        )
        .unwrap(),
    );
    let run = run(&backend, &routing, Arc::new(InMemoryBufferSizes::default()));
    run.settings.set_buffer_size(first, Some(144)).unwrap();
    let report = run.settings.report().unwrap();
    assert_eq!(input(&report, first).shared, None, "it runs as chosen");
    assert_eq!(input(&report, second).shared, None, "nothing was chosen");

    run.settings.set_buffer_size(second, Some(240)).unwrap();
    let report = run.settings.report().unwrap();
    // Neither lost the device to the other.
    let open = backend.inner.running_streams();
    assert_eq!(
        open.iter()
            .filter(|s| s.endpoint().as_str() == "mic")
            .count(),
        2
    );
    assert_eq!(input(&report, first).shared, None);
    assert_eq!(
        input(&report, second).shared,
        Some(SharedBuffer {
            runs_at: frames(480),
            other: frames(144),
        })
    );

    // The same size for both is one period: nothing to say.
    run.settings.set_buffer_size(second, Some(144)).unwrap();
    let report = run.settings.report().unwrap();
    assert_eq!(input(&report, second).shared, None);
    run.engine.shutdown();
}

#[test]
fn refused_sizes_change_nothing_and_the_default_comes_back_when_asked() {
    let backend = devices();
    let (routing, desktop, mic) = routing();
    let store = Arc::new(InMemoryBufferSizes::default());
    let run = run(&backend, &routing, Arc::clone(&store) as _);
    run.settings.set_buffer_size(mic, Some(192)).unwrap();
    let opened = mic_periods(&backend).len();

    let between = run.settings.set_buffer_size(mic, Some(100)).unwrap_err();
    assert!(matches!(
        between,
        BufferChangeError::Refused(BufferSizeError::NotAStep { nearest: 96, .. })
    ));
    assert!(matches!(
        run.settings.set_buffer_size(SourceKey(9_999), Some(96)),
        Err(BufferChangeError::UnknownInput)
    ));
    assert!(matches!(
        run.settings.set_buffer_size(desktop, Some(240)),
        Err(BufferChangeError::Refused(BufferSizeError::TooShort { .. }))
    ));
    // The loopback's own size is accepted, and neither kept nor asked.
    assert_eq!(
        run.settings.set_buffer_size(desktop, Some(480)).unwrap(),
        Some(frames(480))
    );
    assert_eq!(mic_periods(&backend).len(), opened, "nothing reopened");
    assert_eq!(
        store.load().unwrap(),
        ChosenBufferSizes::from([(mic, frames(192))])
    );

    assert_eq!(
        run.settings.set_buffer_size(mic, None).unwrap(),
        Some(frames(480))
    );
    assert!(store.load().unwrap().is_empty(), "the default is not kept");
    assert_eq!(
        mic_periods(&backend).last(),
        Some(&Duration::from_millis(10))
    );
    run.engine.shutdown();
}

#[test]
fn sizes_that_cannot_be_kept_still_apply_for_the_run() {
    let backend = devices();
    let (routing, _, mic) = routing();
    let run = run(&backend, &routing, Arc::new(Broken));
    assert_eq!(mic_periods(&backend), [Duration::from_millis(10)]);
    run.settings.set_buffer_size(mic, Some(240)).unwrap();
    assert_eq!(
        mic_periods(&backend).last(),
        Some(&Duration::from_millis(5))
    );
    run.engine.shutdown();
}

#[test]
fn the_monitor_report_names_its_buffer_the_feeds_kept_off_it_and_each_latency() {
    let backend = devices();
    let (routing, _, mic) = routing();
    let run = run(&backend, &routing, Arc::new(InMemoryBufferSizes::default()));
    routing
        .set_input_monitoring(InputId::from_raw(mic.0), MonitorMode::MonitorOnly)
        .unwrap();
    let report = run.settings.report().unwrap();
    let MonitorReport::On { output, refused } = &report.monitor else {
        panic!("the monitor plays: {:?}", report.monitor);
    };
    assert_eq!(*output, Some(frames(480)));
    // The microphone is on the speakers' device: kept off the monitor,
    // so no path from it reaches the monitor.
    assert_eq!(refused.len(), 1);
    assert_eq!(refused[0].causes[0].source, mic);
    assert_eq!(input(&report, mic).monitor_latency, None);

    // On a microphone of another device, the path is there and timed.
    backend.inner.set_endpoint_details(
        "mic",
        &EndpointDetails {
            buffer: Some(range(96, 960, 48)),
            physical_device: Some(PhysicalDeviceId::new("desk")),
        },
    );
    let report = run.settings.report().unwrap();
    let MonitorReport::On { refused, .. } = &report.monitor else {
        panic!("the monitor plays");
    };
    assert_eq!(refused.as_slice(), []);
    let latency = input(&report, mic).monitor_latency.unwrap();
    assert_eq!(latency.input, Some(Duration::from_millis(10)));
    assert_eq!(latency.output, Some(Duration::from_millis(10)));
    run.engine.shutdown();
}
