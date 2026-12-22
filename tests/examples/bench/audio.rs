//! The audio scenario: the threaded audio engine of the app mixing four
//! simulated devices into eight recorded tracks in real time, its taps
//! read as a recording reads them. No audio device is opened: the
//! devices are the engine's fake backend, fed by a thread with packets of
//! a sine as their simulated clocks complete them (ADR-0281).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use openrecord_application::ports::audio::{
    AudioEndpointId, AudioFlow, DeviceRef, EndpointSelector, NoRealtimeThreads, PacketFlags,
    StreamMode,
};
use openrecord_application::ports::audio_engine::{
    AudioEngineMetrics, AudioEnginePort, ConnectionPlan, GraphPlan, MixPlan, NodeKey, NodeKind,
    NodePlan, SourceKey, SourcePlan, TapConfig, TapId,
};
use openrecord_audio::testing::fake_backend::{default_format, FakeDeviceBackend};
use openrecord_audio::testing::sim_device::SimDevice;
use openrecord_audio::{AudioEngine, AudioEngineConfig};
use openrecord_domain::audio_routing::{BusId, BusKind, TapPoint};
use openrecord_domain::ids::AudioTrackId;
use openrecord_media_core::{ChannelLayout, MediaClock, SystemMediaClock};
use serde_json::{json, Value};

use crate::scenarios::Running;

/// Recorded tracks, each fed by the Master bus.
pub const TRACKS: u64 = 8;
/// The Master bus.
const MASTER: u64 = 1;
/// Frames of one device packet: 10 ms.
const PACKET_MS: u32 = 10;

/// One simulated endpoint: its id, direction, rate and the drift of its
/// clock against the media clock.
struct Device {
    id: &'static str,
    flow: AudioFlow,
    rate: u32,
    drift_ppm: f64,
}

/// Two loopbacks at 48 kHz, two microphones at 44.1 kHz whose clocks
/// drift by +60 and −40 ppm.
const DEVICES: [Device; 4] = [
    Device {
        id: "loopback-a",
        flow: AudioFlow::Render,
        rate: 48_000,
        drift_ppm: 0.0,
    },
    Device {
        id: "loopback-b",
        flow: AudioFlow::Render,
        rate: 48_000,
        drift_ppm: 0.0,
    },
    Device {
        id: "mic-a",
        flow: AudioFlow::Capture,
        rate: 44_100,
        drift_ppm: 60.0,
    },
    Device {
        id: "mic-b",
        flow: AudioFlow::Capture,
        rate: 44_100,
        drift_ppm: -40.0,
    },
];

fn node(key: NodeKey, kind: NodeKind) -> NodePlan {
    NodePlan {
        key,
        kind,
        layout: ChannelLayout::Stereo,
        gain: 0.8,
        muted: false,
        pan: 0.0,
    }
}

fn link(from: NodeKey, to: NodeKey) -> ConnectionPlan {
    ConnectionPlan {
        from,
        to,
        tap: TapPoint::PostFader,
        gain: 0.5,
        muted: false,
        map: None,
    }
}

/// Every device into the Master bus, the Master bus into every track.
fn plan() -> MixPlan {
    let master = NodeKey::Bus(BusId::from_raw(MASTER));
    let mut graph = GraphPlan {
        nodes: vec![node(master, NodeKind::Bus(BusKind::Master))],
        connections: Vec::new(),
    };
    let mut sources = Vec::new();
    for (device, key) in DEVICES.iter().zip(1_u64..) {
        let input = NodeKey::Input(SourceKey(key));
        graph.nodes.push(node(input, NodeKind::Input));
        graph.connections.push(link(input, master));
        sources.push(SourcePlan {
            key: SourceKey(key),
            label: device.id.to_owned(),
            endpoint: EndpointSelector::Device(DeviceRef {
                flow: device.flow,
                id: AudioEndpointId::new(device.id),
                name_hint: None,
            }),
            mode: match device.flow {
                AudioFlow::Render => StreamMode::Loopback,
                AudioFlow::Capture => StreamMode::Capture,
            },
            gain: 1.0,
            muted: false,
            sync_offset: Duration::ZERO,
        });
    }
    for track in 1..=TRACKS {
        let key = NodeKey::Track(AudioTrackId::from_raw(track));
        graph.nodes.push(node(key, NodeKind::Track));
        graph.connections.push(link(master, key));
    }
    MixPlan {
        sources,
        graph: Some(graph),
        ..MixPlan::default()
    }
}

pub struct AudioRun {
    engine: AudioEngine,
    stop: Arc<AtomicBool>,
    feeder: Option<JoinHandle<()>>,
    readers: Vec<JoinHandle<()>>,
    frames_read: Arc<AtomicU64>,
    at_start: Option<AudioEngineMetrics>,
    measure_from: std::time::Instant,
}

impl AudioRun {
    pub fn start(measure_from: std::time::Instant) -> Result<Self, String> {
        let backend = FakeDeviceBackend::new();
        for device in &DEVICES {
            backend.add_endpoint(
                device.id,
                device.id,
                device.flow,
                default_format(device.rate, 2),
            );
        }
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        let engine = AudioEngine::start(
            &AudioEngineConfig::default(),
            Arc::new(backend.clone()),
            Arc::clone(&clock),
            Arc::new(NoRealtimeThreads),
        )
        .map_err(|error| format!("the audio engine did not start: {error}"))?;
        engine
            .apply(plan())
            .map_err(|error| format!("the mix did not apply: {error}"))?;
        let stop = Arc::new(AtomicBool::new(false));
        let frames_read = Arc::new(AtomicU64::new(0));
        let mut readers = Vec::new();
        for track in 1..=TRACKS {
            let tap = engine
                .open_tap(
                    TapId::Track(AudioTrackId::from_raw(track)),
                    TapConfig::default(),
                )
                .map_err(|error| format!("tap {track} did not open: {error}"))?;
            let (stop, frames_read) = (Arc::clone(&stop), Arc::clone(&frames_read));
            readers.push(std::thread::spawn(move || {
                while !stop.load(Ordering::Acquire) {
                    if tap.frames.recv_timeout(Duration::from_millis(50)).is_ok() {
                        frames_read.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }));
        }
        let origin = clock.now().ticks;
        let mut streams: Vec<_> = backend
            .running_streams()
            .into_iter()
            .filter_map(|stream| {
                let device = DEVICES
                    .iter()
                    .find(|device| device.id == stream.endpoint().as_str())?;
                let format = stream.format();
                let simulated = SimDevice::new(
                    format.sample_rate,
                    format.channels,
                    format.sample_rate * PACKET_MS / 1000,
                    origin,
                    440.0,
                    0.1,
                )
                .with_drift_ppm(device.drift_ppm);
                Some((stream, simulated))
            })
            .collect();
        if streams.len() != DEVICES.len() {
            return Err(format!(
                "{} of {} simulated devices opened",
                streams.len(),
                DEVICES.len()
            ));
        }
        let feeder = {
            let stop = Arc::clone(&stop);
            std::thread::spawn(move || {
                while !stop.load(Ordering::Acquire) {
                    let now = clock.now().ticks;
                    for (stream, device) in &mut streams {
                        while device.next_ready_ns() <= now {
                            stream.push(device.next_packet(PacketFlags::NONE));
                        }
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
            })
        };
        Ok(Self {
            engine,
            stop,
            feeder: Some(feeder),
            readers,
            frames_read,
            at_start: None,
            measure_from,
        })
    }

    /// Read the engine's counters at the start of the measured window.
    pub fn mark_window(&mut self) {
        std::thread::sleep(
            self.measure_from
                .saturating_duration_since(std::time::Instant::now()),
        );
        self.at_start = Some(self.engine.metrics());
    }
}

fn underruns(metrics: &AudioEngineMetrics) -> u64 {
    metrics
        .sources
        .iter()
        .map(|source| source.underrun_blocks)
        .sum()
}

fn overflows(metrics: &AudioEngineMetrics) -> u64 {
    metrics.taps.iter().map(|tap| tap.overflow_blocks).sum()
}

impl Running for AudioRun {
    fn finish(mut self: Box<Self>, _measured: Duration) -> Result<Value, String> {
        let end = self.engine.metrics();
        let start = self.at_start.take().ok_or("the window was not marked")?;
        self.stop.store(true, Ordering::Release);
        if let Some(feeder) = self.feeder.take() {
            let _ = feeder.join();
        }
        for reader in self.readers.drain(..) {
            let _ = reader.join();
        }
        self.engine.shutdown();
        Ok(json!({
            "window": "from the start of the measured window to the stop, half a sample interval after its end; *_total over the whole run",
            "devices": DEVICES.len(),
            "tracks": TRACKS,
            "engine_latency_ms": end.latency.as_secs_f64() * 1e3,
            "blocks": end.mixer.blocks.saturating_sub(start.mixer.blocks),
            "late_blocks": end.mixer.late_blocks.saturating_sub(start.mixer.late_blocks),
            "max_late_us_total": end.mixer.max_late_us,
            "source_underrun_blocks": underruns(&end).saturating_sub(underruns(&start)),
            "tap_overflow_blocks": overflows(&end).saturating_sub(overflows(&start)),
            "tap_frames_read_total": self.frames_read.load(Ordering::Relaxed),
        }))
    }
}
