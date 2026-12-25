use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use openrecord_domain::audio_routing::{
    DeviceRef as RoutingDevice, InputId, InputKind, MonitorMode, NodeRef, RoutingDocument,
};

use super::*;
use crate::in_memory::InMemoryAudioRoutingRepository;
use crate::ports::audio::{
    AudioDeviceEvent, AudioDeviceSubscription, AudioEndpointInfo, AudioFlow, AudioStreamMetrics,
    DeviceRole, EndpointDetails, EndpointState, PendingAudioStream, PhysicalDeviceId,
};
use crate::ports::audio_engine::{
    AudioEngineMetrics, AudioMeterSource, AudioTapStream, MeterReading, MixPlan,
    MonitorOutputMetrics, NodeKey, SourceKey, SourceMetrics, SourceStatus, SourceSyncMetrics,
    TapConfig, TapId,
};
use crate::services::audio_plan::monitoring::{feedback_reaching, feedback_risks};
use crate::services::audio_plan::node_key;
use crate::services::audio_routing::tests::MemoryCodec;

/// Laptop speakers (the default playback device) and its microphone,
/// a USB headset and its microphone; nothing is ever opened.
#[derive(Debug, Default)]
struct Devices {
    endpoints: Mutex<Vec<AudioEndpointInfo>>,
    physical: HashMap<String, &'static str>,
    subscribers: Mutex<Vec<Sender<AudioDeviceEvent>>>,
}

impl Devices {
    fn new() -> Arc<Self> {
        let mut devices = Self::default();
        for (id, flow, physical) in [
            ("speakers", AudioFlow::Render, "laptop"),
            ("laptop-mic", AudioFlow::Capture, "laptop"),
            ("headset", AudioFlow::Render, "usb"),
            ("headset-mic", AudioFlow::Capture, "usb"),
        ] {
            let endpoints = devices.endpoints.get_mut().unwrap();
            let first = !endpoints.iter().any(|e| e.flow == flow);
            endpoints.push(AudioEndpointInfo {
                id: AudioEndpointId::new(id),
                name: id.to_owned(),
                flow,
                state: EndpointState::Active,
                is_default_console: first,
                is_default_communications: first,
                device_format: None,
            });
            devices.physical.insert(id.to_owned(), physical);
        }
        Arc::new(devices)
    }

    fn emit(&self, event: &AudioDeviceEvent) {
        for subscriber in self.subscribers.lock().unwrap().iter() {
            let _ = subscriber.try_send(event.clone());
        }
    }

    /// Make `id` the default playback device, and say so.
    fn set_default(&self, id: &str) {
        for endpoint in self.endpoints.lock().unwrap().iter_mut() {
            if endpoint.flow == AudioFlow::Render {
                endpoint.is_default_console = endpoint.id.as_str() == id;
            }
        }
        self.emit(&AudioDeviceEvent::DefaultChanged {
            flow: AudioFlow::Render,
            role: DeviceRole::Console,
            id: Some(AudioEndpointId::new(id)),
        });
    }

    fn remove(&self, id: &str) {
        self.endpoints
            .lock()
            .unwrap()
            .retain(|e| e.id.as_str() != id);
        self.emit(&AudioDeviceEvent::Removed(AudioEndpointId::new(id)));
    }
}

#[derive(Debug)]
struct NoSubscription;

impl AudioDeviceSubscription for NoSubscription {
    fn take_missed_events(&self) -> bool {
        false
    }
}

impl AudioDeviceBackend for Devices {
    fn backend_id(&self) -> &'static str {
        "test"
    }

    fn enumerate(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
        Ok(self.endpoints.lock().unwrap().clone())
    }

    fn open_loopback(
        &self,
        _render: &AudioEndpointId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        Err(AudioDeviceError::Unsupported("test".into()))
    }

    fn open_capture(
        &self,
        _capture: &AudioEndpointId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        Err(AudioDeviceError::Unsupported("test".into()))
    }

    fn subscribe(
        &self,
        events: Sender<AudioDeviceEvent>,
    ) -> Result<Box<dyn AudioDeviceSubscription>, AudioDeviceError> {
        self.subscribers.lock().unwrap().push(events);
        Ok(Box::new(NoSubscription))
    }

    fn endpoint_details(&self, id: &AudioEndpointId) -> Result<EndpointDetails, AudioDeviceError> {
        if !self.enumerate()?.iter().any(|e| &e.id == id) {
            return Err(AudioDeviceError::NotFound);
        }
        Ok(EndpointDetails {
            buffer: None,
            physical_device: self
                .physical
                .get(id.as_str())
                .map(|p| PhysicalDeviceId::new(*p)),
        })
    }
}

/// A monitor output of [`Engine`].
#[derive(Debug)]
struct Output {
    endpoint: AudioEndpointId,
    ended: Arc<AtomicBool>,
    stopped: Arc<AtomicBool>,
}

impl MonitorOutputHandle for Output {
    fn endpoint(&self) -> &AudioEndpointId {
        &self.endpoint
    }

    fn metrics(&self) -> MonitorOutputMetrics {
        unimplemented!("not read by the owner")
    }

    fn has_ended(&self) -> bool {
        self.ended.load(Ordering::SeqCst)
    }

    fn stop(self: Box<Self>) {
        self.stopped.store(true, Ordering::SeqCst);
    }
}

/// One output the engine opened.
#[derive(Debug, Clone)]
struct Opened {
    endpoint: AudioEndpointId,
    ended: Arc<AtomicBool>,
    stopped: Arc<AtomicBool>,
}

impl Opened {
    fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }
}

#[derive(Debug)]
struct NoMeters;

impl AudioMeterSource for NoMeters {
    fn read(&self, out: &mut Vec<MeterReading>) {
        out.clear();
    }
}

/// An engine that keeps its plans and opens outputs as the real one
/// does: on the device the request resolves to, refused when a source
/// the bus hears records that device.
#[derive(Debug)]
struct Engine {
    devices: Arc<Devices>,
    plans: Mutex<Vec<MixPlan>>,
    opened: Mutex<Vec<Opened>>,
    refuse_next: Mutex<Option<AudioEngineError>>,
    /// The endpoint each source's stream records.
    recording: Mutex<HashMap<SourceKey, &'static str>>,
}

impl Engine {
    fn new(devices: &Arc<Devices>) -> Arc<Self> {
        Arc::new(Self {
            devices: Arc::clone(devices),
            plans: Mutex::default(),
            opened: Mutex::default(),
            refuse_next: Mutex::default(),
            recording: Mutex::default(),
        })
    }

    /// Say that the stream of `input` records `endpoint`.
    fn record(&self, input: InputId, endpoint: &'static str) {
        self.recording
            .lock()
            .unwrap()
            .insert(SourceKey(input.get()), endpoint);
    }

    fn last(&self) -> MixPlan {
        self.plans.lock().unwrap().last().cloned().unwrap()
    }

    fn opened(&self) -> Vec<Opened> {
        self.opened.lock().unwrap().clone()
    }

    fn playing(&self) -> Vec<String> {
        self.opened()
            .iter()
            .filter(|o| !o.is_stopped())
            .map(|o| o.endpoint.as_str().to_owned())
            .collect()
    }
}

impl AudioEnginePort for Engine {
    fn apply(&self, plan: MixPlan) -> Result<(), AudioEngineError> {
        plan.validate()?;
        self.plans.lock().unwrap().push(plan);
        Ok(())
    }

    fn open_tap(&self, _: TapId, _: TapConfig) -> Result<AudioTapStream, AudioEngineError> {
        Err(AudioEngineError::Stopped)
    }

    fn meters(&self) -> Arc<dyn AudioMeterSource> {
        Arc::new(NoMeters)
    }

    fn metrics(&self) -> AudioEngineMetrics {
        let sources = self.recording.lock().unwrap();
        AudioEngineMetrics {
            sources: sources
                .iter()
                .map(|(key, endpoint)| recording(*key, endpoint))
                .collect(),
            ..AudioEngineMetrics::default()
        }
    }

    fn endpoints(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
        self.devices.enumerate()
    }

    fn open_monitor_output(
        &self,
        request: MonitorOutputRequest,
    ) -> Result<Box<dyn MonitorOutputHandle>, AudioEngineError> {
        if let Some(error) = self.refuse_next.lock().unwrap().take() {
            return Err(error);
        }
        let output = guard::resolve(self.devices.as_ref(), &request.device)?;
        let plan = self.last();
        let risks = feedback_risks(self.devices.as_ref(), &plan.sources, &output)?;
        if !feedback_reaching(&plan.effective_graph(), request.bus, &risks).is_empty() {
            return Err(AudioEngineError::Feedback("test".into()));
        }
        let opened = Opened {
            endpoint: output.endpoint.id,
            ended: Arc::default(),
            stopped: Arc::default(),
        };
        self.opened.lock().unwrap().push(opened.clone());
        Ok(Box::new(Output {
            endpoint: opened.endpoint,
            ended: opened.ended,
            stopped: opened.stopped,
        }))
    }
}

/// The metrics of a source whose stream records `endpoint`.
fn recording(key: SourceKey, endpoint: &str) -> SourceMetrics {
    SourceMetrics {
        key,
        status: SourceStatus::Running,
        endpoint: Some(AudioEndpointId::new(endpoint)),
        matched_by_name: false,
        format: None,
        device: AudioStreamMetrics::default(),
        packets: 0,
        frames: 0,
        overrun_frames: 0,
        underrun_blocks: 0,
        idle_blocks: 0,
        idle_resumes: 0,
        gap_frames: 0,
        discontinuities: 0,
        timestamp_errors: 0,
        resyncs: 0,
        reopens: 0,
        open_failures: 0,
        sync: SourceSyncMetrics::default(),
    }
}

struct Rig {
    devices: Arc<Devices>,
    engine: Arc<Engine>,
    routing: Arc<AudioRoutingService>,
    outputs: MonitorOutputs,
}

impl Rig {
    /// The owner without its watcher: each test says what changed.
    fn new() -> Self {
        let devices = Devices::new();
        let engine = Engine::new(&devices);
        let routing = Arc::new(
            AudioRoutingService::open(
                Arc::new(InMemoryAudioRoutingRepository::default()),
                Arc::new(MemoryCodec::default()),
            )
            .unwrap(),
        );
        let outputs = MonitorOutputs::attached(
            Arc::clone(&routing),
            Arc::clone(&engine) as _,
            Arc::clone(&devices) as _,
        )
        .unwrap();
        let rig = Self {
            devices,
            engine,
            routing,
            outputs,
        };
        rig.routing_changed();
        rig
    }

    fn routing_changed(&self) {
        self.outputs.owner.reconcile(Changes {
            routing: true,
            devices: false,
        });
    }

    fn devices_changed(&self) {
        self.outputs.owner.reconcile(Changes {
            routing: false,
            devices: true,
        });
    }

    fn nothing_changed(&self) {
        self.outputs.owner.reconcile(Changes::default());
    }

    /// Add an input reading `kind`, monitored only.
    fn monitor(&self, label: &str, kind: InputKind) -> InputId {
        let add = self.routing.draft().add_input_command(label, kind);
        self.routing.edit(&add).unwrap();
        let input = self.routing.document().inputs.last().unwrap().id;
        self.routing
            .set_input_monitoring(input, MonitorMode::MonitorOnly)
            .unwrap();
        input
    }

    fn desktop_audio(&self) -> InputId {
        self.routing.document().inputs[0].id
    }

    /// Whether every feed of `input` into the Monitor bus is muted in
    /// the plan the engine runs.
    fn muted_on_monitor(&self, input: InputId) -> bool {
        muted_on_monitor(&self.engine.last(), &self.routing.document(), input)
    }
}

fn muted_on_monitor(plan: &MixPlan, document: &RoutingDocument, input: InputId) -> bool {
    let bus = NodeKey::Bus(document.monitoring_bus().unwrap().id);
    let from = node_key(NodeRef::Input(input));
    let feeds: Vec<bool> = plan
        .effective_graph()
        .connections
        .iter()
        .filter(|c| c.from == from && c.to == bus)
        .map(|c| c.muted)
        .collect();
    assert!(!feeds.is_empty(), "the input feeds the Monitor bus");
    feeds.iter().all(|muted| *muted)
}

fn capture(id: &str) -> InputKind {
    InputKind::Capture(RoutingDevice {
        endpoint_id: id.into(),
        name_hint: None,
        stable_id: None,
    })
}

fn headset() -> RoutingDevice {
    RoutingDevice {
        endpoint_id: "headset".into(),
        name_hint: None,
        stable_id: None,
    }
}

#[test]
fn nothing_plays_until_the_user_monitors_an_input() {
    let rig = Rig::new();
    rig.nothing_changed();
    assert!(rig.engine.opened().is_empty());
    assert_eq!(rig.outputs.state(), MonitorOutputState::Off);

    // A Monitor bus that hears nothing opens nothing either.
    let add = rig.routing.draft().add_bus_command(
        "Monitor",
        openrecord_domain::audio_routing::BusKind::Monitor,
        openrecord_domain::audio_routing::ChannelLayout::Stereo,
    );
    rig.routing.edit(&add).unwrap();
    rig.routing_changed();
    assert!(rig.engine.opened().is_empty());

    // The headset's microphone: the default one is on the laptop, whose
    // speakers the monitor plays on, and would be muted.
    let mic = rig.monitor("Microphone", capture("headset-mic"));
    rig.routing_changed();
    assert_eq!(rig.engine.playing(), ["speakers"]);
    assert_eq!(
        rig.outputs.state(),
        MonitorOutputState::Playing(AudioEndpointId::new("speakers"))
    );
    assert!(!rig.muted_on_monitor(mic));

    // Monitoring turned off closes the device.
    rig.routing
        .set_input_monitoring(mic, MonitorMode::Off)
        .unwrap();
    rig.routing_changed();
    assert_eq!(rig.engine.playing(), Vec::<String>::new());
    assert_eq!(rig.outputs.state(), MonitorOutputState::Off);
}

#[test]
fn a_microphone_of_the_monitor_device_is_muted_on_the_monitor_bus() {
    let rig = Rig::new();
    let laptop = rig.monitor("Laptop microphone", capture("laptop-mic"));
    let usb = rig.monitor("Headset microphone", capture("headset-mic"));
    rig.routing_changed();
    // The monitor plays on the laptop speakers: the laptop microphone
    // would hear them.
    assert_eq!(rig.engine.playing(), ["speakers"]);
    assert!(rig.muted_on_monitor(laptop));
    assert!(!rig.muted_on_monitor(usb));

    // On the headset, it is the other way round. The plan sent by the
    // edit is guarded for both devices while the output still plays on
    // the speakers.
    rig.routing.set_monitoring_device(Some(&headset())).unwrap();
    assert!(
        rig.muted_on_monitor(laptop),
        "still playing on the speakers"
    );
    assert!(rig.muted_on_monitor(usb), "about to play on the headset");
    rig.routing_changed();
    assert_eq!(rig.engine.playing(), ["headset"]);
    assert!(!rig.muted_on_monitor(laptop));
    assert!(rig.muted_on_monitor(usb));
    // Recording and streaming are not changed: only feeds into the
    // Monitor bus are muted.
    let document = rig.routing.document();
    let bus = NodeKey::Bus(document.monitoring_bus().unwrap().id);
    assert!(rig
        .engine
        .last()
        .effective_graph()
        .connections
        .iter()
        .filter(|c| c.muted)
        .all(|c| c.to == bus));
}

#[test]
fn a_new_default_device_moves_the_output_and_the_guard() {
    let rig = Rig::new();
    let mic = rig.monitor("Microphone", capture("headset-mic"));
    rig.routing_changed();
    assert_eq!(rig.engine.playing(), ["speakers"]);
    assert!(!rig.muted_on_monitor(mic));
    let first = rig.engine.opened()[0].clone();

    rig.devices.set_default("headset");
    rig.devices_changed();
    assert!(first.is_stopped(), "closed first");
    assert_eq!(rig.engine.playing(), ["headset"]);
    assert!(
        rig.muted_on_monitor(mic),
        "the headset hears its microphone"
    );

    // Desktop Audio follows the default device: monitored while the
    // monitor plays on a fixed device, it feeds back once that device
    // becomes the default.
    rig.devices.set_default("speakers");
    rig.devices_changed();
    rig.routing.set_monitoring_device(Some(&headset())).unwrap();
    let desktop = rig.desktop_audio();
    rig.routing
        .set_input_monitoring(desktop, MonitorMode::MonitorOnly)
        .unwrap();
    rig.routing_changed();
    assert!(!rig.muted_on_monitor(desktop));
    rig.devices.set_default("headset");
    rig.devices_changed();
    assert!(rig.muted_on_monitor(desktop));
    assert_eq!(rig.engine.playing(), ["headset"]);
}

#[test]
fn a_loopback_still_recording_the_monitor_device_stays_muted_until_it_moves() {
    let rig = Rig::new();
    rig.routing.set_monitoring_device(Some(&headset())).unwrap();
    let desktop = rig.desktop_audio();
    rig.routing
        .set_input_monitoring(desktop, MonitorMode::MonitorOnly)
        .unwrap();
    rig.engine.record(desktop, "speakers");
    rig.routing_changed();
    assert_eq!(rig.engine.playing(), ["headset"]);
    assert!(!rig.muted_on_monitor(desktop));

    // The headset becomes the default device, and Desktop Audio records
    // it.
    rig.devices.set_default("headset");
    rig.engine.record(desktop, "headset");
    rig.devices_changed();
    assert!(rig.muted_on_monitor(desktop));

    // The speakers are the default again but do not open: the engine
    // keeps recording the headset, which the monitor plays on.
    rig.devices.set_default("speakers");
    rig.devices_changed();
    assert!(rig.muted_on_monitor(desktop));
    // An edit sends a plan guarded for it too.
    let strip = rig.routing.document().inputs[0].strip;
    rig.routing
        .set_strip(
            NodeRef::Input(desktop),
            openrecord_domain::audio_routing::Strip { gain: 0.5, ..strip },
            None,
        )
        .unwrap();
    assert!(rig.muted_on_monitor(desktop));

    // The switch succeeds later, with no device event: heard again.
    let sent = rig.engine.plans.lock().unwrap().len();
    rig.nothing_changed();
    assert_eq!(rig.engine.plans.lock().unwrap().len(), sent);
    rig.engine.record(desktop, "speakers");
    rig.nothing_changed();
    assert!(!rig.muted_on_monitor(desktop));
    assert_eq!(rig.engine.playing(), ["headset"]);
}

#[test]
fn a_stream_that_ends_is_opened_again_and_a_lost_device_waits() {
    let rig = Rig::new();
    rig.routing.set_monitoring_device(Some(&headset())).unwrap();
    rig.monitor("Microphone", InputKind::DefaultCapture);
    rig.routing_changed();
    assert_eq!(rig.engine.playing(), ["headset"]);
    let first = rig.engine.opened()[0].clone();
    first.ended.store(true, Ordering::SeqCst);
    rig.nothing_changed();
    assert!(first.is_stopped());
    assert_eq!(rig.engine.opened().len(), 2);
    assert_eq!(rig.engine.playing(), ["headset"]);

    rig.devices.remove("headset");
    rig.engine.opened()[1].ended.store(true, Ordering::SeqCst);
    rig.devices_changed();
    assert_eq!(rig.engine.playing(), Vec::<String>::new());
    assert_eq!(
        rig.outputs.state(),
        MonitorOutputState::Failed(MonitorFailure::NoDevice)
    );
}

#[test]
fn a_refusal_for_feedback_waits_for_a_change() {
    let rig = Rig::new();
    *rig.engine.refuse_next.lock().unwrap() = Some(AudioEngineError::Feedback("test".into()));
    rig.monitor("Microphone", InputKind::DefaultCapture);
    rig.routing_changed();
    assert_eq!(
        rig.outputs.state(),
        MonitorOutputState::Failed(MonitorFailure::Feedback)
    );
    rig.nothing_changed();
    assert!(rig.engine.opened().is_empty(), "not tried again");
    rig.routing_changed();
    assert_eq!(rig.engine.playing(), ["speakers"]);
}

#[test]
fn stop_closes_the_output_and_nothing_opens_after() {
    let rig = Rig::new();
    rig.monitor("Microphone", InputKind::DefaultCapture);
    rig.routing_changed();
    assert_eq!(rig.engine.playing(), ["speakers"]);
    rig.outputs.stop();
    assert_eq!(rig.engine.playing(), Vec::<String>::new());
    rig.routing_changed();
    rig.devices_changed();
    assert_eq!(rig.engine.opened().len(), 1);
    assert_eq!(rig.outputs.state(), MonitorOutputState::Off);
    rig.outputs.stop();
}

#[test]
fn the_watcher_follows_the_routing_and_the_devices() {
    let devices = Devices::new();
    let engine = Engine::new(&devices);
    let routing = Arc::new(
        AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::default()),
            Arc::new(MemoryCodec::default()),
        )
        .unwrap(),
    );
    let outputs = MonitorOutputs::attach(
        Arc::clone(&routing),
        Arc::clone(&engine) as _,
        Arc::clone(&devices) as _,
    )
    .unwrap();
    let wait_for = |what: &[&str]| {
        let deadline = Instant::now() + Duration::from_secs(20);
        while engine.playing() != what {
            assert!(Instant::now() < deadline, "{:?}", engine.playing());
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let add = routing
        .draft()
        .add_input_command("Microphone", InputKind::DefaultCapture);
    routing.edit(&add).unwrap();
    let mic = routing.document().inputs.last().unwrap().id;
    routing
        .set_input_monitoring(mic, MonitorMode::MonitorOnly)
        .unwrap();
    wait_for(&["speakers"]);
    // The watcher has subscribed by the time it opened the output.
    devices.set_default("headset");
    wait_for(&["headset"]);
    outputs.stop();
    assert_eq!(engine.playing(), Vec::<String>::new());
}

#[test]
fn the_playback_devices_are_the_active_render_endpoints() {
    use crate::ports::audio_device_settings::{PlaybackDevice, PlaybackDevices};

    let devices = Devices::new();
    devices.endpoints.lock().unwrap().push(AudioEndpointInfo {
        id: AudioEndpointId::new("unplugged"),
        name: "unplugged".into(),
        flow: AudioFlow::Render,
        state: EndpointState::Unplugged,
        is_default_console: false,
        is_default_communications: false,
        device_format: None,
    });
    devices.set_default("headset");
    let listed = BackendPlaybackDevices::new(devices)
        .playback_devices()
        .unwrap();
    let device = |id: &str, is_default| PlaybackDevice {
        endpoint_id: id.into(),
        name: id.into(),
        is_default,
    };
    assert_eq!(listed, [device("speakers", false), device("headset", true)]);
}

#[test]
fn an_input_heard_through_another_bus_turns_monitoring_on() {
    use openrecord_domain::audio_routing::{BusKind, ChannelLayout, TapPoint};

    let rig = Rig::new();
    // Monitoring an input names the monitoring bus; turned off again,
    // the bus hears nothing and nothing plays.
    let first = rig.monitor("Microphone", capture("headset-mic"));
    rig.routing
        .set_input_monitoring(first, MonitorMode::Off)
        .unwrap();
    rig.routing_changed();
    assert_eq!(rig.engine.playing(), Vec::<String>::new());
    let monitor = rig.routing.document().monitoring_bus().unwrap().id;

    // The microphone reaches the monitoring bus through an Aux bus.
    let mut draft = rig.routing.draft();
    rig.routing
        .edit(&draft.add_bus_command("Aux", BusKind::Aux, ChannelLayout::Stereo))
        .unwrap();
    let aux = rig.routing.document().buses.last().unwrap().id;
    for (from, to) in [
        (NodeRef::Input(first), NodeRef::Bus(aux)),
        (NodeRef::Bus(aux), NodeRef::Bus(monitor)),
    ] {
        let connect = rig
            .routing
            .draft()
            .connect_command(from, to, TapPoint::PostFader);
        rig.routing.edit(&connect).unwrap();
    }
    rig.routing_changed();
    assert_eq!(rig.engine.playing(), ["speakers"]);
}

fn device(id: &str) -> RoutingDevice {
    RoutingDevice {
        endpoint_id: id.into(),
        name_hint: None,
        stable_id: None,
    }
}

impl Rig {
    /// A device output that plays on `on` and hears `from`.
    fn play_on(&self, on: &str, from: InputId) -> BusId {
        use openrecord_domain::audio_routing::{BusKind, ChannelLayout, TapPoint};

        let mut draft = self.routing.draft();
        let add = draft.add_bus_command(on, BusKind::Output, ChannelLayout::Stereo);
        self.routing.edit(&add).unwrap();
        let bus = self.routing.document().buses.last().unwrap().id;
        let mut draft = self.routing.draft();
        let (from, to) = (NodeRef::Input(from), NodeRef::Bus(bus));
        let connect = draft.connect_command(from, to, TapPoint::PostFader);
        self.routing.edit(&connect).unwrap();
        self.routing
            .set_device_output(bus, Some(&device(on)))
            .unwrap();
        bus
    }

    fn add(&self, label: &str, kind: InputKind) -> InputId {
        let add = self.routing.draft().add_input_command(label, kind);
        self.routing.edit(&add).unwrap();
        self.routing.document().inputs.last().unwrap().id
    }

    /// Whether the feed of `input` into `bus` is muted in the plan the
    /// engine runs.
    fn muted_on(&self, bus: BusId, input: InputId) -> bool {
        let plan = self.engine.last();
        let graph = plan.effective_graph();
        let (from, to) = (node_key(NodeRef::Input(input)), NodeKey::Bus(bus));
        let feed = graph
            .connections
            .iter()
            .find(|c| c.from == from && c.to == to);
        feed.expect("the input feeds the bus").muted
    }
}

/// A device output plays beside the monitor, each on its own device, and
/// one that fails or goes leaves the other as it is.
#[test]
fn a_device_output_plays_beside_the_monitor() {
    let rig = Rig::new();
    // Desktop Audio is what the speakers play: not on the monitor there.
    let music = rig.add("Music", InputKind::DefaultCapture);
    let bus = rig.play_on("headset", music);
    rig.routing_changed();
    assert_eq!(rig.engine.playing(), ["headset"]);
    assert_eq!(rig.outputs.state(), MonitorOutputState::Off);
    let playing = |id: &str| MonitorOutputState::Playing(AudioEndpointId::new(id));
    assert_eq!(rig.outputs.state_of(bus), playing("headset"));
    let first = rig.engine.opened()[0].clone();

    rig.monitor("Voice", capture("headset-mic"));
    rig.routing_changed();
    assert_eq!(rig.engine.playing(), ["headset", "speakers"]);
    assert_eq!(rig.outputs.state(), playing("speakers"));

    // Moved to a device that is not there: the monitor plays on.
    rig.routing
        .set_device_output(bus, Some(&device("cable")))
        .unwrap();
    rig.routing_changed();
    assert!(first.is_stopped());
    assert_eq!(rig.engine.playing(), ["speakers"]);
    let gone = MonitorOutputState::Failed(MonitorFailure::NoDevice);
    assert_eq!(rig.outputs.state_of(bus), gone);
    // Tried again while it fails, with the plan still guarded.
    rig.devices_changed();
    assert_eq!(rig.outputs.state(), playing("speakers"));

    rig.routing
        .set_device_output(bus, Some(&headset()))
        .unwrap();
    rig.routing_changed();
    assert_eq!(rig.engine.playing(), ["speakers", "headset"]);
    // Nothing chosen, or nothing heard: no device is open.
    rig.routing.set_device_output(bus, None).unwrap();
    rig.routing_changed();
    assert_eq!(rig.engine.playing(), ["speakers"]);
    rig.routing
        .set_device_output(bus, Some(&headset()))
        .unwrap();
    rig.routing_changed();
    rig.routing
        .edit(&openrecord_domain::audio_routing::RoutingCommand::Remove {
            node: NodeRef::Input(music),
        })
        .unwrap();
    rig.routing_changed();
    assert_eq!(rig.engine.playing(), ["speakers"]);
    rig.outputs.stop();
    assert_eq!(rig.engine.playing(), Vec::<String>::new());
}

/// What records the output's device stays off its bus, and off it only.
#[test]
fn a_device_output_never_hears_its_own_device() {
    let rig = Rig::new();
    let desktop = rig.desktop_audio();
    let bus = rig.play_on("speakers", desktop);
    rig.routing_changed();
    assert_eq!(rig.engine.playing(), ["speakers"]);
    assert!(rig.muted_on(bus, desktop), "it is what the speakers play");
    let bus_key = NodeKey::Bus(bus);
    let plan = rig.engine.last();
    let muted = plan.effective_graph();
    assert!(muted
        .connections
        .iter()
        .all(|c| !c.muted || c.to == bus_key));

    // Taken off its device, it plays there until the outputs' owner sees
    // it: still guarded.
    rig.routing.set_device_output(bus, None).unwrap();
    assert!(rig.muted_on(bus, desktop));
    rig.routing_changed();
    assert_eq!(rig.engine.playing(), Vec::<String>::new());

    // On another device it is heard; the guard follows the default.
    rig.routing
        .set_device_output(bus, Some(&headset()))
        .unwrap();
    rig.routing_changed();
    assert!(!rig.muted_on(bus, desktop));
    rig.devices.set_default("headset");
    rig.devices_changed();
    assert!(rig.muted_on(bus, desktop));
}

/// Two outputs that each hear what the other plays are one loop, which no
/// output closes alone.
#[test]
fn two_outputs_do_not_hear_each_other_in_a_circle() {
    let rig = Rig::new();
    let loopback = |id: &str| InputKind::Loopback(device(id));
    let headset = rig.add("Headset", loopback("headset"));
    let speakers = rig.add("Speakers", loopback("speakers"));
    // The speakers play what the headset plays: no loop yet.
    let on_speakers = rig.play_on("speakers", headset);
    rig.routing_changed();
    assert!(!rig.muted_on(on_speakers, headset));
    let on_headset = rig.play_on("headset", speakers);
    rig.routing_changed();
    assert_eq!(rig.engine.playing(), ["speakers", "headset"]);
    assert!(rig.muted_on(on_speakers, headset));
    assert!(rig.muted_on(on_headset, speakers));
}

#[test]
fn the_monitor_plays_on_two_headsets_and_keeps_what_either_would_feed_back() {
    let rig = Rig::new();
    let laptop = rig.monitor("Laptop microphone", capture("laptop-mic"));
    let usb = rig.monitor("Headset microphone", capture("headset-mic"));
    let file = rig.monitor("Network", InputKind::Capture(device("absent")));
    rig.routing
        .set_monitoring_devices(None, &[headset()])
        .unwrap();
    rig.routing_changed();
    let mut playing = rig.engine.playing();
    playing.sort();
    assert_eq!(playing, ["headset", "speakers"]);
    // Both play one mix: neither microphone may be in it.
    assert!(rig.muted_on_monitor(laptop));
    assert!(rig.muted_on_monitor(usb));
    assert!(!rig.muted_on_monitor(file));
    let on = |id: &str| MonitorOutputState::Playing(AudioEndpointId::new(id));
    assert_eq!(
        rig.outputs.monitor_states(),
        [on("speakers"), on("headset")]
    );

    // One headset unplugged: the speakers play on, and are still guarded.
    rig.devices.remove("headset");
    rig.devices_changed();
    assert_eq!(rig.engine.playing(), ["speakers"]);
    assert!(rig.muted_on_monitor(laptop));
    assert_eq!(
        rig.outputs.monitor_states(),
        [
            on("speakers"),
            MonitorOutputState::Failed(MonitorFailure::NoDevice)
        ]
    );
    assert_eq!(rig.outputs.state(), on("speakers"));

    // The other device taken away: nothing of it is left.
    rig.routing.set_monitoring_devices(None, &[]).unwrap();
    rig.routing_changed();
    assert_eq!(rig.outputs.monitor_states(), [on("speakers")]);
    assert!(!rig.muted_on_monitor(usb));
}

#[test]
fn a_device_the_monitor_plays_on_already_is_not_played_on_twice() {
    let rig = Rig::new();
    rig.monitor("Network", InputKind::Capture(device("absent")));
    rig.routing
        .set_monitoring_devices(None, &[headset()])
        .unwrap();
    rig.routing_changed();
    assert_eq!(rig.engine.playing().len(), 2);

    // The headset becomes the default device: once on it, not twice.
    rig.devices.set_default("headset");
    rig.devices_changed();
    assert_eq!(rig.engine.playing(), ["headset"]);
    assert_eq!(
        rig.outputs.monitor_states()[0],
        MonitorOutputState::Failed(MonitorFailure::AlreadyPlaying)
    );

    // And both again once the default device is another.
    rig.devices.set_default("speakers");
    rig.devices_changed();
    let mut playing = rig.engine.playing();
    playing.sort();
    assert_eq!(playing, ["headset", "speakers"]);
}
