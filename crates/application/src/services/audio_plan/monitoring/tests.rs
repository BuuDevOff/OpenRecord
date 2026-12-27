use std::collections::HashMap;
use std::sync::Mutex;

use crossbeam_channel::Sender;
use openrecord_domain::audio_routing::{BusKind, ProcessorId, TapPoint};
use openrecord_domain::ids::AudioTrackId;
use openrecord_media_core::ChannelLayout;

use super::*;
use crate::ports::audio::{
    AudioDeviceEvent, AudioDeviceSubscription, DeviceRef, EndpointDetails, EndpointState,
    PendingAudioStream,
};
use crate::ports::audio_engine::{ConnectionPlan, NodePlan};

/// An in-memory backend that lists endpoints and their details and
/// opens nothing.
#[derive(Debug, Default)]
struct Devices {
    endpoints: Mutex<Vec<AudioEndpointInfo>>,
    details: HashMap<String, EndpointDetails>,
}

impl Devices {
    fn add(&mut self, id: &str, flow: AudioFlow, details: EndpointDetails) {
        let endpoints = self.endpoints.get_mut().unwrap();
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
        self.details.insert(id.to_owned(), details);
    }

    fn set_default(&self, id: &str) {
        let mut endpoints = self.endpoints.lock().unwrap();
        let flow = endpoints.iter().find(|e| e.id.as_str() == id).unwrap().flow;
        for endpoint in endpoints.iter_mut().filter(|e| e.flow == flow) {
            endpoint.is_default_console = endpoint.id.as_str() == id;
        }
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
        _events: Sender<AudioDeviceEvent>,
    ) -> Result<Box<dyn AudioDeviceSubscription>, AudioDeviceError> {
        Err(AudioDeviceError::Unsupported("test".into()))
    }

    fn endpoint_details(&self, id: &AudioEndpointId) -> Result<EndpointDetails, AudioDeviceError> {
        self.details
            .get(id.as_str())
            .cloned()
            .ok_or(AudioDeviceError::NotFound)
    }
}

fn range(min: u32, max: u32, step: u32, default: u32) -> BufferSizeRange {
    BufferSizeRange {
        sample_rate: 48_000,
        min_frames: min,
        max_frames: max,
        step_frames: step,
        default_frames: default,
    }
}

fn details(physical: Option<&str>, buffer: Option<BufferSizeRange>) -> EndpointDetails {
    EndpointDetails {
        buffer,
        physical_device: physical.map(PhysicalDeviceId::new),
    }
}

/// A laptop (speakers and microphone in one device), a USB headset
/// (same), and HDMI output that reports nothing.
fn devices() -> Devices {
    let mut devices = Devices::default();
    let laptop = Some(range(64, 4096, 1, 480));
    devices.add(
        "speakers",
        AudioFlow::Render,
        details(Some("laptop"), laptop),
    );
    devices.add(
        "laptop-mic",
        AudioFlow::Capture,
        details(Some("laptop"), laptop),
    );
    let headset = Some(range(128, 2048, 32, 256));
    devices.add("headset", AudioFlow::Render, details(Some("usb"), headset));
    devices.add(
        "headset-mic",
        AudioFlow::Capture,
        details(Some("usb"), headset),
    );
    devices.add("hdmi", AudioFlow::Render, EndpointDetails::default());
    devices
}

fn device(flow: AudioFlow, id: &str) -> EndpointSelector {
    EndpointSelector::Device(DeviceRef {
        flow,
        id: AudioEndpointId::new(id),
        name_hint: None,
    })
}

fn source(key: u64, label: &str, endpoint: EndpointSelector, mode: StreamMode) -> SourcePlan {
    SourcePlan {
        key: SourceKey(key),
        label: label.into(),
        endpoint,
        mode,
        gain: 1.0,
        muted: false,
        sync_offset: std::time::Duration::ZERO,
    }
}

const DESKTOP: SourceKey = SourceKey(1);
const MIC: SourceKey = SourceKey(2);
const HEADSET_MIC: SourceKey = SourceKey(3);

/// Desktop audio of the default render device, the laptop microphone
/// and the headset microphone.
fn sources() -> Vec<SourcePlan> {
    vec![
        source(
            1,
            "Desktop Audio",
            EndpointSelector::Default(AudioFlow::Render),
            StreamMode::Loopback,
        ),
        source(
            2,
            "Laptop Mic",
            device(AudioFlow::Capture, "laptop-mic"),
            StreamMode::Capture,
        ),
        source(
            3,
            "Headset Mic",
            device(AudioFlow::Capture, "headset-mic"),
            StreamMode::Capture,
        ),
    ]
}

const MASTER: BusId = BusId::from_raw(10);
const MONITOR: BusId = BusId::from_raw(11);
const TRACK: AudioTrackId = AudioTrackId::from_raw(1);

fn node(key: NodeKey, kind: NodeKind) -> NodePlan {
    NodePlan {
        key,
        kind,
        layout: ChannelLayout::Stereo,
        gain: 1.0,
        muted: false,
        pan: 0.0,
    }
}

fn post(from: NodeKey, to: NodeKey) -> ConnectionPlan {
    ConnectionPlan {
        from,
        to,
        tap: TapPoint::PostFader,
        gain: 1.0,
        muted: false,
        map: None,
    }
}

/// Every source into Master, Master into the track; the headset
/// microphone also straight into the Monitor bus.
fn plan() -> MixPlan {
    let sources = sources();
    let master = NodeKey::Bus(MASTER);
    let monitor = NodeKey::Bus(MONITOR);
    let mut nodes: Vec<NodePlan> = sources
        .iter()
        .map(|s| node(NodeKey::Input(s.key), NodeKind::Input))
        .collect();
    nodes.push(node(master, NodeKind::Bus(BusKind::Master)));
    nodes.push(node(monitor, NodeKind::Bus(BusKind::Monitor)));
    nodes.push(node(NodeKey::Track(TRACK), NodeKind::Track));
    let mut connections: Vec<ConnectionPlan> = sources
        .iter()
        .map(|s| post(NodeKey::Input(s.key), master))
        .collect();
    connections.push(post(master, NodeKey::Track(TRACK)));
    connections.push(post(NodeKey::Input(HEADSET_MIC), monitor));
    let plan = MixPlan {
        sources,
        graph: Some(GraphPlan { nodes, connections }),
        effects: None,
    };
    plan.validate().unwrap();
    plan
}

fn connection(plan: &MixPlan, from: NodeKey, to: NodeKey) -> &ConnectionPlan {
    plan.graph
        .as_ref()
        .unwrap()
        .connections
        .iter()
        .find(|c| c.from == from && c.to == to)
        .unwrap()
}

// --- Buffer sizes --------------------------------------------------------

#[test]
fn a_buffer_size_is_checked_against_the_device_range() {
    let latency = Duration::from_millis(30);
    let headset = range(128, 2048, 32, 256);
    let default = validate_buffer_size(Some(&headset), BufferRole::Output, None, latency);
    assert_eq!(default.unwrap().unwrap().frames, 256);
    let asked = validate_buffer_size(Some(&headset), BufferRole::Output, Some(1024), latency);
    assert_eq!(
        asked.unwrap().unwrap().duration(),
        Duration::from_nanos(21_333_333)
    );
    assert_eq!(
        validate_buffer_size(Some(&headset), BufferRole::Output, Some(100), latency),
        Err(BufferSizeError::TooShort {
            frames: 100,
            min: 128
        })
    );
    assert_eq!(
        validate_buffer_size(Some(&headset), BufferRole::Output, Some(300), latency),
        Err(BufferSizeError::NotAStep {
            frames: 300,
            step: 32,
            min: 128,
            nearest: 288
        })
    );
}

#[test]
fn an_unknown_range_allows_only_the_default() {
    let latency = Duration::from_millis(30);
    assert_eq!(
        validate_buffer_size(None, BufferRole::Output, None, latency),
        Ok(None)
    );
    let error = validate_buffer_size(None, BufferRole::Input, Some(480), latency).unwrap_err();
    assert_eq!(error, BufferSizeError::RangeUnknown);
    assert_eq!(
        error.to_string(),
        "this device does not report the buffer sizes it accepts; its default is used"
    );
    let broken = range(512, 256, 1, 480);
    assert_eq!(
        validate_buffer_size(Some(&broken), BufferRole::Output, None, latency),
        Err(BufferSizeError::InvalidRange)
    );
}

#[test]
fn an_input_buffer_must_fit_in_the_engine_latency() {
    let latency = Duration::from_millis(30);
    let wide = range(64, 4096, 1, 480);
    // 1440 frames = 30 ms: exactly the latency, accepted.
    let fits = validate_buffer_size(Some(&wide), BufferRole::Input, Some(1440), latency);
    assert_eq!(fits.unwrap().unwrap().frames, 1440);
    let error =
        validate_buffer_size(Some(&wide), BufferRole::Input, Some(1441), latency).unwrap_err();
    assert_eq!(
        error,
        BufferSizeError::LongerThanEngineLatency {
            period: Duration::from_nanos(30_020_833),
            latency
        }
    );
    assert!(error
        .to_string()
        .contains("longer than the audio engine's latency"));
    // A device whose default is too long is refused as well...
    let slow = range(64, 4096, 1, 2400);
    assert!(matches!(
        validate_buffer_size(Some(&slow), BufferRole::Input, None, latency),
        Err(BufferSizeError::LongerThanEngineLatency { .. })
    ));
    // ...but an output buffer is not bounded by the engine's wait.
    assert_eq!(
        validate_buffer_size(Some(&wide), BufferRole::Output, Some(4096), latency)
            .unwrap()
            .unwrap()
            .frames,
        4096
    );
}

// --- The monitor output ----------------------------------------------------

#[test]
fn the_monitor_output_resolves_a_render_device_and_its_buffer() {
    let devices = devices();
    let output = resolve_monitor_output(
        &devices,
        &EndpointSelector::Default(AudioFlow::Render),
        None,
    )
    .unwrap();
    assert_eq!(output.endpoint.id.as_str(), "speakers");
    assert_eq!(output.buffer.unwrap().frames, 480);
    assert_eq!(
        output.physical_device,
        Some(PhysicalDeviceId::new("laptop"))
    );

    let headset =
        resolve_monitor_output(&devices, &device(AudioFlow::Render, "headset"), Some(512)).unwrap();
    assert_eq!(headset.buffer.unwrap().frames, 512);

    let hdmi = resolve_monitor_output(&devices, &device(AudioFlow::Render, "hdmi"), None).unwrap();
    assert_eq!(hdmi.buffer, None);
    assert_eq!(hdmi.physical_device, None);
}

#[test]
fn a_monitor_output_that_cannot_be_used_is_refused_with_the_reason() {
    let devices = devices();
    let error = resolve_monitor_output(&devices, &device(AudioFlow::Render, "headset"), Some(500))
        .unwrap_err();
    assert_eq!(
        error,
        MonitorError::Buffer(BufferSizeError::NotAStep {
            frames: 500,
            step: 32,
            min: 128,
            nearest: 512
        })
    );
    assert_eq!(
        resolve_monitor_output(&devices, &device(AudioFlow::Render, "hdmi"), Some(256)),
        Err(MonitorError::Buffer(BufferSizeError::RangeUnknown))
    );
    // A microphone is not something the monitor can play on.
    assert_eq!(
        resolve_monitor_output(&devices, &device(AudioFlow::Capture, "laptop-mic"), None),
        Err(MonitorError::Device(AudioDeviceError::WrongFlow {
            expected: AudioFlow::Render,
            actual: AudioFlow::Capture
        }))
    );
    assert_eq!(
        resolve_monitor_output(&devices, &device(AudioFlow::Render, "gone"), None),
        Err(MonitorError::Device(AudioDeviceError::NotFound))
    );
}

// --- Feedback ----------------------------------------------------------------

fn risk_of(risks: &[FeedbackRisk], source: SourceKey) -> Option<FeedbackReason> {
    risks.iter().find(|r| r.source == source).map(|r| r.reason)
}

#[test]
fn monitoring_on_the_laptop_flags_its_loopback_and_its_microphone() {
    let devices = devices();
    let output = resolve_monitor_output(
        &devices,
        &EndpointSelector::Default(AudioFlow::Render),
        None,
    )
    .unwrap();
    let risks = feedback_risks(&devices, &sources(), &output).unwrap();
    assert_eq!(risks.len(), 2);
    assert_eq!(
        risk_of(&risks, DESKTOP),
        Some(FeedbackReason::LoopbackOfMonitorOutput)
    );
    assert_eq!(
        risk_of(&risks, MIC),
        Some(FeedbackReason::SamePhysicalDevice)
    );
    assert_eq!(risk_of(&risks, HEADSET_MIC), None);
    assert_eq!(risks[0].endpoint.as_str(), "speakers");
    assert_eq!(
        risks[0].to_string(),
        "Desktop Audio is not monitored: it records the device the monitor plays on, \
         so the monitor would hear itself over and over"
    );
    assert_eq!(
        risks[1].to_string(),
        "Laptop Mic is not monitored: its microphone is on the device the monitor plays on, \
         so the sound would feed back"
    );
}

#[test]
fn a_change_of_default_device_changes_the_verdict() {
    let devices = devices();
    let headset =
        resolve_monitor_output(&devices, &device(AudioFlow::Render, "headset"), None).unwrap();
    // Desktop audio follows the default render device: the speakers.
    let risks = feedback_risks(&devices, &sources(), &headset).unwrap();
    assert_eq!(risk_of(&risks, DESKTOP), None);
    assert_eq!(
        risk_of(&risks, HEADSET_MIC),
        Some(FeedbackReason::SamePhysicalDevice)
    );
    // The user makes the headset the default: desktop audio now records
    // what the monitor plays.
    devices.set_default("headset");
    let risks = feedback_risks(&devices, &sources(), &headset).unwrap();
    assert_eq!(
        risk_of(&risks, DESKTOP),
        Some(FeedbackReason::LoopbackOfMonitorOutput)
    );
    // A loopback of a named device is compared by id as well.
    let named = [source(
        7,
        "Headset loopback",
        device(AudioFlow::Render, "headset"),
        StreamMode::Loopback,
    )];
    devices.set_default("speakers");
    let risks = feedback_risks(&devices, &named, &headset).unwrap();
    assert_eq!(
        risk_of(&risks, SourceKey(7)),
        Some(FeedbackReason::LoopbackOfMonitorOutput)
    );
}

#[test]
fn an_unknown_physical_device_or_an_absent_source_is_not_flagged() {
    let devices = devices();
    let hdmi = resolve_monitor_output(&devices, &device(AudioFlow::Render, "hdmi"), None).unwrap();
    let risks = feedback_risks(&devices, &sources(), &hdmi).unwrap();
    assert_eq!(risks, Vec::new());
    let speakers =
        resolve_monitor_output(&devices, &device(AudioFlow::Render, "speakers"), None).unwrap();
    let absent = [source(
        8,
        "Unplugged Mic",
        device(AudioFlow::Capture, "unplugged"),
        StreamMode::Capture,
    )];
    assert_eq!(feedback_risks(&devices, &absent, &speakers), Ok(Vec::new()));
}

#[test]
fn a_direct_feed_is_muted_on_the_monitor_only() {
    let devices = devices();
    let headset =
        resolve_monitor_output(&devices, &device(AudioFlow::Render, "headset"), None).unwrap();
    let mut plan = plan();
    let before = plan.clone();
    let muted = guard_monitoring(&devices, &mut plan, MONITOR, &headset).unwrap();
    assert_eq!(muted.len(), 1);
    assert_eq!(muted[0].from, NodeKey::Input(HEADSET_MIC));
    assert_eq!(muted[0].causes.len(), 1);
    assert_eq!(muted[0].causes[0].source, HEADSET_MIC);
    assert_eq!(muted[0].also_silenced, Vec::new());
    let monitor = NodeKey::Bus(MONITOR);
    assert!(connection(&plan, NodeKey::Input(HEADSET_MIC), monitor).muted);
    // The microphone still reaches Master and the recorded track.
    assert!(!connection(&plan, NodeKey::Input(HEADSET_MIC), NodeKey::Bus(MASTER)).muted);
    assert!(!connection(&plan, NodeKey::Bus(MASTER), NodeKey::Track(TRACK)).muted);
    // Nothing else changed.
    let changed = before
        .graph
        .as_ref()
        .unwrap()
        .connections
        .iter()
        .zip(&plan.graph.as_ref().unwrap().connections)
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(changed, 1);
    assert_eq!(
        before.graph.as_ref().unwrap().nodes,
        plan.graph.as_ref().unwrap().nodes
    );
    assert_eq!(before.sources, plan.sources);
    plan.validate().unwrap();
}

#[test]
fn a_feed_through_a_mixed_bus_is_muted_and_names_what_it_carried() {
    let devices = devices();
    let speakers =
        resolve_monitor_output(&devices, &device(AudioFlow::Render, "speakers"), None).unwrap();
    let mut plan = plan();
    let monitor = NodeKey::Bus(MONITOR);
    // Master into the Monitor bus through a gain processor: desktop audio
    // (a loopback of the speakers) reaches the monitor two nodes away.
    let gain = NodeKey::Processor(ProcessorId::from_raw(20));
    let graph = plan.graph.as_mut().unwrap();
    graph.nodes.push(node(gain, NodeKind::Gain));
    graph.connections.push(post(NodeKey::Bus(MASTER), gain));
    graph.connections.push(post(gain, monitor));
    plan.validate().unwrap();

    let muted = guard_monitoring(&devices, &mut plan, MONITOR, &speakers).unwrap();
    assert_eq!(muted.len(), 1, "{muted:?}");
    assert_eq!(muted[0].from, gain);
    let causes: Vec<_> = muted[0]
        .causes
        .iter()
        .map(|r| (r.source, r.reason))
        .collect();
    assert_eq!(
        causes,
        vec![
            (DESKTOP, FeedbackReason::LoopbackOfMonitorOutput),
            (MIC, FeedbackReason::SamePhysicalDevice),
        ]
    );
    assert_eq!(muted[0].also_silenced, vec![HEADSET_MIC]);
    assert!(muted[0]
        .to_string()
        .ends_with("(1 other source(s) mixed with it in processor-20 are not monitored either)"));
    assert!(connection(&plan, gain, monitor).muted);
    assert!(!connection(&plan, NodeKey::Bus(MASTER), gain).muted);
    // The headset microphone's own feed into the monitor is safe here.
    assert!(!connection(&plan, NodeKey::Input(HEADSET_MIC), monitor).muted);
}

#[test]
fn nothing_changes_without_a_risk_or_a_monitor_bus() {
    let devices = devices();
    let hdmi = resolve_monitor_output(&devices, &device(AudioFlow::Render, "hdmi"), None).unwrap();
    let mut plan = plan();
    let before = plan.clone();
    assert_eq!(
        guard_monitoring(&devices, &mut plan, MONITOR, &hdmi),
        Ok(Vec::new())
    );
    assert_eq!(plan, before);
    // The default plan has no Monitor bus and no graph of its own.
    let speakers =
        resolve_monitor_output(&devices, &device(AudioFlow::Render, "speakers"), None).unwrap();
    let mut desktop = MixPlan::desktop_audio();
    assert_eq!(
        guard_monitoring(&devices, &mut desktop, MONITOR, &speakers),
        Ok(Vec::new())
    );
    assert_eq!(desktop, MixPlan::desktop_audio());
}

// --- Latency -----------------------------------------------------------------

const MS: Duration = Duration::from_millis(1);

fn chains(key: NodeKey) -> usize {
    match key {
        NodeKey::Input(DESKTOP) => 240,
        NodeKey::Bus(b) if b == MASTER => 480,
        NodeKey::Bus(b) if b == MONITOR => 96,
        _ => 0,
    }
}

/// Every source into Master, Master and the desktop audio's input into
/// the Monitor bus: two routes of different effect latency.
fn latency_graph() -> GraphPlan {
    let mut graph = plan().graph.unwrap();
    let monitor = NodeKey::Bus(MONITOR);
    graph.connections.push(post(NodeKey::Bus(MASTER), monitor));
    graph
        .connections
        .push(post(NodeKey::Input(DESKTOP), monitor));
    graph
}

#[test]
fn each_path_adds_input_wait_block_effects_and_output() {
    let graph = latency_graph();
    let output = Some(BufferSize {
        frames: 256,
        sample_rate: 48_000,
    });
    let paths = monitor_path_latencies(
        &graph,
        MONITOR,
        &|_| Some(10 * MS),
        &chains,
        30 * MS,
        output,
    );
    assert_eq!(
        paths.iter().map(|p| p.source).collect::<Vec<_>>(),
        vec![DESKTOP, MIC, HEADSET_MIC]
    );
    let desktop = paths[0];
    // Slowest route: input 240 + Master 480 + Monitor 96 = 816 samples.
    assert_eq!(desktop.effects, 17 * MS);
    assert_eq!(desktop.input, Some(10 * MS));
    // The rest of the 30 ms wait, one 10 ms block and the effects.
    assert_eq!(desktop.processing, 20 * MS + 10 * MS + 17 * MS);
    assert_eq!(desktop.output, Some(Duration::from_nanos(5_333_333)));
    assert_eq!(desktop.total(), Some(Duration::from_nanos(62_333_333)));
    assert!(!desktop.input_late);
    // The laptop microphone: Master 480 + Monitor 96 = 576 samples, 12 ms.
    assert_eq!(paths[1].effects, 12 * MS);
    // The headset microphone's slowest route is through Master as well.
    assert_eq!(paths[2].effects, 12 * MS);
    assert_eq!(paths[2].total(), Some(Duration::from_nanos(57_333_333)));
}

#[test]
fn a_route_that_reads_a_strip_before_its_effects_leaves_them_out() {
    let mut graph = latency_graph();
    let effects = |graph: &GraphPlan| {
        monitor_path_latencies(graph, MONITOR, &|_| None, &chains, 30 * MS, None)
            .iter()
            .map(|path| path.effects)
            .collect::<Vec<_>>()
    };
    assert_eq!(effects(&graph)[0], 17 * MS);
    // The desktop audio's own 240 samples are off both its routes.
    for connection in &mut graph.connections {
        if connection.from == NodeKey::Input(DESKTOP) {
            connection.tap = TapPoint::PreEffects;
        }
    }
    assert_eq!(effects(&graph)[0], 12 * MS, "Master 480 + Monitor 96");
    // Master's 480 off the way too: the Monitor bus's 96 are left.
    for connection in &mut graph.connections {
        if connection.from == NodeKey::Bus(MASTER) {
            connection.tap = TapPoint::PreEffects;
        }
    }
    assert_eq!(effects(&graph)[0], 2 * MS);
}

#[test]
fn two_links_of_a_feed_that_would_feed_back_are_both_muted_and_said_once() {
    let devices = devices();
    let headset =
        resolve_monitor_output(&devices, &device(AudioFlow::Render, "headset"), None).unwrap();
    let mut plan = plan();
    let graph = plan.graph.as_mut().unwrap();
    let monitor = NodeKey::Bus(MONITOR);
    let mut twin = graph
        .connections
        .iter()
        .find(|c| c.to == monitor)
        .unwrap()
        .clone();
    twin.tap = TapPoint::PreEffects;
    graph.connections.push(twin);
    let muted = guard_monitoring(&devices, &mut plan, MONITOR, &headset).unwrap();
    assert_eq!(muted.len(), 1);
    let graph = plan.graph.unwrap();
    let feeds: Vec<_> = graph
        .connections
        .iter()
        .filter(|c| c.to == monitor)
        .collect();
    assert_eq!(feeds.len(), 2);
    assert!(feeds.iter().all(|c| c.muted));
}

#[test]
fn the_engine_wait_covers_the_input_and_a_slow_input_is_flagged() {
    let graph = latency_graph();
    let no_chains = |_| 0;
    // Before the stream opens, the whole wait counts as processing.
    let paths = monitor_path_latencies(&graph, MONITOR, &|_| None, &no_chains, 30 * MS, None);
    assert_eq!(paths[0].input, None);
    assert_eq!(paths[0].processing, 40 * MS);
    assert_eq!(paths[0].total(), None, "the output buffer is unknown");
    // An input period longer than the latency is not hidden in the wait.
    let paths = monitor_path_latencies(
        &graph,
        MONITOR,
        &|_| Some(45 * MS),
        &no_chains,
        30 * MS,
        Some(BufferSize {
            frames: 480,
            sample_rate: 48_000,
        }),
    );
    assert!(paths[0].input_late);
    assert_eq!(paths[0].processing, 10 * MS);
    assert_eq!(paths[0].total(), Some(65 * MS));
}

#[test]
fn only_unmuted_routes_to_the_monitor_count() {
    let mut plan = plan();
    // Only the headset microphone reaches the Monitor bus.
    let paths = monitor_path_latencies(
        plan.graph.as_ref().unwrap(),
        MONITOR,
        &|_| None,
        &chains,
        30 * MS,
        None,
    );
    assert_eq!(paths.len(), 1);
    assert_eq!(paths[0].source, HEADSET_MIC);
    assert_eq!(paths[0].effects, Duration::from_millis(2));
    // Muted by the feedback guard: no path is left.
    let devices = devices();
    let headset =
        resolve_monitor_output(&devices, &device(AudioFlow::Render, "headset"), None).unwrap();
    guard_monitoring(&devices, &mut plan, MONITOR, &headset).unwrap();
    let paths = monitor_path_latencies(
        plan.graph.as_ref().unwrap(),
        MONITOR,
        &|_| None,
        &chains,
        30 * MS,
        None,
    );
    assert_eq!(paths, Vec::new());
    // No such bus, or a graph with a loop: nothing to report.
    let graph = latency_graph();
    let none = |_| None;
    assert_eq!(
        monitor_path_latencies(&graph, BusId::from_raw(99), &none, &chains, 30 * MS, None),
        Vec::new()
    );
    let mut looped = graph;
    looped
        .connections
        .push(post(NodeKey::Bus(MONITOR), NodeKey::Bus(MASTER)));
    assert_eq!(
        monitor_path_latencies(&looped, MONITOR, &none, &chains, 30 * MS, None),
        Vec::new()
    );
}

#[test]
fn an_engine_block_is_ten_milliseconds() {
    assert_eq!(engine_block(), 10 * MS);
}

#[test]
fn the_guard_runs_on_a_plan_built_from_a_document_with_solo() {
    use openrecord_domain::audio_routing::{
        default_document, validate, NodeRef, RoutingCommand, Strip,
    };

    use crate::services::audio_plan::{build_plan, node_key};

    let devices = devices();
    let output = resolve_monitor_output(
        &devices,
        &EndpointSelector::Default(AudioFlow::Render),
        None,
    )
    .unwrap();
    let mut document = default_document();
    let master = NodeRef::Bus(document.master().unwrap().id);
    let desktop = NodeRef::Input(document.inputs[0].id);
    document
        .add_bus_command("Monitor", BusKind::Monitor, ChannelLayout::Stereo)
        .apply(&mut document)
        .unwrap();
    let monitor_bus = document.buses[1].id;
    let monitor = NodeRef::Bus(monitor_bus);
    document
        .connect_command(master, monitor, TapPoint::PostFader)
        .apply(&mut document)
        .unwrap();

    // Master into the Monitor bus carries desktop audio of the default
    // speakers, which the monitor plays on.
    let mut plan = build_plan(&validate(&document).unwrap());
    let muted = guard_monitoring(&devices, &mut plan, monitor_bus, &output).unwrap();
    assert_eq!(muted.len(), 1);
    assert_eq!(muted[0].from, node_key(master));
    assert_eq!(
        muted[0].causes[0].reason,
        FeedbackReason::LoopbackOfMonitorOutput
    );
    plan.validate().unwrap();

    // Solo replaces what the Monitor bus hears with the soloed input; the
    // guard still finds it.
    RoutingCommand::SetStrip {
        node: desktop,
        strip: Strip {
            gain: 1.0,
            muted: false,
            solo: true,
            pan: 0.0,
        },
    }
    .apply(&mut document)
    .unwrap();
    let mut plan = build_plan(&validate(&document).unwrap());
    let muted = guard_monitoring(&devices, &mut plan, monitor_bus, &output).unwrap();
    assert_eq!(muted.len(), 1);
    assert_eq!(muted[0].from, node_key(desktop));
    let into_monitor: Vec<bool> = plan
        .graph
        .as_ref()
        .unwrap()
        .connections
        .iter()
        .filter(|c| c.to == node_key(monitor))
        .map(|c| c.muted)
        .collect();
    assert_eq!(into_monitor, vec![true]);
}

#[test]
fn the_monitor_output_plays_the_monitoring_bus_on_the_routing_device_or_the_default() {
    use openrecord_domain::audio_routing::{default_document, DeviceRef as RoutedDevice};

    let mut document = default_document();
    assert_eq!(monitor_output_request(&document), None);
    let add = document.add_bus_command("Monitor", BusKind::Monitor, ChannelLayout::Stereo);
    add.apply(&mut document).unwrap();
    let bus = document.buses.last().unwrap().id;
    // A monitoring bus that is not the route plays nowhere.
    assert_eq!(monitor_output_request(&document), None);
    document.routes.monitoring.bus = Some(bus);
    let request = monitor_output_request(&document).unwrap();
    assert_eq!(request.bus, bus);
    assert_eq!(request.device, EndpointSelector::Default(AudioFlow::Render));
    assert_eq!(
        request.prime_frames,
        MonitorOutputRequest::DEFAULT_PRIME_FRAMES
    );

    document.routes.monitoring.device = Some(RoutedDevice {
        endpoint_id: "phones".into(),
        name_hint: Some("Headphones".into()),
        stable_id: None,
    });
    assert_eq!(
        monitor_output_request(&document).unwrap().device,
        EndpointSelector::Device(DeviceRef {
            flow: AudioFlow::Render,
            id: AudioEndpointId::new("phones"),
            name_hint: Some("Headphones".into()),
        })
    );
}

#[test]
fn only_the_risks_the_monitor_bus_hears_would_feed_back() {
    let devices = devices();
    let headset =
        resolve_monitor_output(&devices, &device(AudioFlow::Render, "headset"), None).unwrap();
    let mut plan = plan();
    let risks = feedback_risks(&devices, &plan.sources, &headset).unwrap();
    assert_eq!(risks.len(), 1);
    // The headset microphone goes straight into the Monitor bus.
    let graph = plan.graph.clone().unwrap();
    assert_eq!(feedback_reaching(&graph, MONITOR, &risks), risks);
    // Muted there, it is heard no more, though it still reaches Master.
    guard_monitoring(&devices, &mut plan, MONITOR, &headset).unwrap();
    let guarded = plan.graph.clone().unwrap();
    assert_eq!(feedback_reaching(&guarded, MONITOR, &risks), Vec::new());

    // On the speakers, Desktop Audio and the laptop microphone are risks
    // but reach Master only: nothing the Monitor bus hears.
    let speakers =
        resolve_monitor_output(&devices, &device(AudioFlow::Render, "speakers"), None).unwrap();
    let risks = feedback_risks(&devices, &plan.sources, &speakers).unwrap();
    assert_eq!(risks.len(), 2);
    assert_eq!(feedback_reaching(&graph, MONITOR, &risks), Vec::new());
    // Master into the Monitor bus: both are heard through it.
    let mut through_master = graph.clone();
    through_master
        .connections
        .push(post(NodeKey::Bus(MASTER), NodeKey::Bus(MONITOR)));
    assert_eq!(feedback_reaching(&through_master, MONITOR, &risks), risks);
}
