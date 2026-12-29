//! The whole engine driven step by step against the fake device backend:
//! default-device following, hotplug, invalidation, format changes, taps
//! and meters. No hardware involved.

use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::audio::{
    AudioDeviceEvent, AudioEndpointId, AudioFlow, NoRealtimeThreads, PacketFlags, StreamMode,
};
use openrecord_application::ports::audio_engine::{
    AudioEnginePort, MeterReading, MeterTarget, MixPlan, SourceKey, SourceStatus, TapConfig, TapId,
};
use openrecord_application::ports::capture::CapturedAudioFrame;
use openrecord_audio::testing::fake_backend::{default_format, FakeDeviceBackend, FakeStream};
use openrecord_audio::testing::signal::goertzel_amplitude;
use openrecord_audio::testing::sim_device::SimDevice;
use openrecord_audio::{AudioEngine, AudioEngineConfig, ManualDriver};
use openrecord_domain::ids::AudioTrackId;
use openrecord_media_core::{ManualMediaClock, MediaClock, Timestamp};

const DESKTOP: SourceKey = SourceKey(1);

struct Rig {
    clock: Arc<ManualMediaClock>,
    backend: FakeDeviceBackend,
    engine: AudioEngine,
    driver: ManualDriver,
    streams_seen: usize,
    device: Option<(FakeStream, SimDevice)>,
    tap: Option<crossbeam_channel::Receiver<CapturedAudioFrame>>,
    frames: Vec<CapturedAudioFrame>,
}

impl Rig {
    fn new(backend: FakeDeviceBackend) -> Self {
        let clock = Arc::new(ManualMediaClock::new());
        clock.set(Timestamp::from_nanos(10_000_000_000)).unwrap();
        let (engine, driver) = AudioEngine::manual(
            &AudioEngineConfig::default(),
            Arc::new(backend.clone()),
            Arc::clone(&clock) as Arc<dyn MediaClock>,
        )
        .unwrap();
        Self {
            clock,
            backend,
            engine,
            driver,
            streams_seen: 0,
            device: None,
            tap: None,
            frames: Vec::new(),
        }
    }

    fn now_ns(&self) -> i64 {
        self.clock.now().ticks
    }

    fn open_master_tap(&mut self) {
        let stream = self
            .engine
            .open_tap(TapId::Master, TapConfig { queue_blocks: 1000 })
            .unwrap();
        assert_eq!(stream.sample_rate, 48_000);
        self.tap = Some(stream.frames);
    }

    /// Track the newest running stream with a 1 kHz simulated device.
    fn attach_new_streams(&mut self) {
        let streams = self.backend.streams();
        if streams.len() != self.streams_seen {
            self.streams_seen = streams.len();
            self.device = streams.last().filter(|s| s.is_running()).map(|stream| {
                let format = stream.format();
                let device = SimDevice::new(
                    format.sample_rate,
                    format.channels,
                    format.sample_rate / 100,
                    self.now_ns(),
                    1000.0,
                    0.5,
                );
                (stream.clone(), device)
            });
        }
    }

    /// Advance by `ms` milliseconds, 1 ms at a time, doing what the
    /// device, mixer, tap and control threads would.
    fn run_ms(&mut self, ms: u64) {
        for _ in 0..ms {
            self.clock.advance(Duration::from_millis(1));
            let now = self.now_ns();
            self.attach_new_streams();
            if let Some((stream, device)) = &mut self.device {
                while device.next_ready_ns() <= now {
                    stream.push(device.next_packet(PacketFlags::NONE));
                }
            }
            while self.driver.next_deadline_ns() <= now {
                self.driver.run_block();
            }
            self.driver.pump_taps();
            if let Some(tap) = &self.tap {
                self.frames.extend(tap.try_iter());
            }
            if now % 10_000_000 == 0 {
                self.driver.control_tick();
            }
        }
    }

    fn running(&self) -> Vec<String> {
        self.backend
            .running_streams()
            .iter()
            .map(|s| s.endpoint().as_str().to_owned())
            .collect()
    }

    fn desktop_status(&self) -> openrecord_application::ports::audio_engine::SourceMetrics {
        self.engine
            .metrics()
            .sources
            .into_iter()
            .find(|s| s.key == DESKTOP)
            .unwrap()
    }

    /// Samples of the left channel of the tap frames received so far.
    fn left(&self, from_frame: usize) -> Vec<f32> {
        self.frames[from_frame..]
            .iter()
            .flat_map(|f| {
                f.frame
                    .data
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                    .collect::<Vec<_>>()
            })
            .collect()
    }
}

fn two_outputs() -> FakeDeviceBackend {
    let backend = FakeDeviceBackend::new();
    backend.add_endpoint(
        "speakers",
        "Speakers",
        AudioFlow::Render,
        default_format(48_000, 2),
    );
    backend.add_endpoint(
        "headset",
        "Headset",
        AudioFlow::Render,
        default_format(44_100, 2),
    );
    backend.add_endpoint(
        "mic",
        "Microphone",
        AudioFlow::Capture,
        default_format(48_000, 1),
    );
    backend
}

fn assert_continuous(frames: &[CapturedAudioFrame]) {
    for pair in frames.windows(2) {
        assert_eq!(pair[1].frame.pts.ticks - pair[0].frame.pts.ticks, 480);
    }
}

#[test]
fn desktop_audio_reaches_the_tap_and_follows_the_default_output() {
    let mut rig = Rig::new(two_outputs());
    rig.engine.apply(MixPlan::desktop_audio()).unwrap();
    rig.open_master_tap();
    // Loopback of the default render endpoint only: the microphone is
    // never opened.
    assert_eq!(rig.running(), vec!["speakers"]);
    assert_eq!(rig.backend.streams()[0].mode(), StreamMode::Loopback);

    rig.run_ms(1000);
    let first = rig.frames.len();
    assert!((95..=100).contains(&first), "{first} frames in 1 s");
    let frame = &rig.frames[0].frame;
    assert_eq!(
        (frame.sample_rate, frame.samples_per_channel),
        (48_000, 480)
    );
    // The first block covers the capture time one latency ago.
    let start_pts = rig.frames[0].frame.pts.ticks;
    assert_eq!(
        start_pts,
        (10_000_000_000_i64 - 30_000_000) * 48 / 1_000_000
    );
    let left = rig.left(first / 2);
    let level = goertzel_amplitude(&left[..24_000], 1000.0, 48_000);
    assert!((level - 0.5).abs() < 0.005, "level {level}");

    // The user switches the default output.
    rig.backend.set_default("headset");
    rig.run_ms(1000);
    assert_eq!(rig.running(), vec!["headset"]);
    assert!(rig.backend.streams()[0].is_stopped());
    let status = rig.desktop_status();
    assert_eq!(status.status, SourceStatus::Running);
    assert_eq!(status.endpoint, Some(AudioEndpointId::new("headset")));
    assert_eq!(status.format.unwrap().sample_rate, 44_100);
    assert_eq!(status.reopens, 1);

    // Same tone, now resampled from 44.1 kHz, on an unbroken timeline.
    let left = rig.left(rig.frames.len() - 50);
    let level = goertzel_amplitude(&left[..24_000], 1000.0, 48_000);
    assert!((level - 0.5).abs() < 0.005, "level {level}");
    assert_continuous(&rig.frames);
    assert_eq!(
        rig.frames.iter().map(|f| f.dropped_since_last).sum::<u32>(),
        0
    );

    // Communications-only changes are ignored.
    rig.backend.emit(&AudioDeviceEvent::DefaultChanged {
        flow: AudioFlow::Render,
        role: openrecord_application::ports::audio::DeviceRole::Communications,
        id: Some(AudioEndpointId::new("speakers")),
    });
    rig.run_ms(100);
    assert_eq!(rig.running(), vec!["headset"]);
}

#[test]
fn a_removed_output_is_reopened_when_it_comes_back() {
    let backend = FakeDeviceBackend::new();
    backend.add_endpoint(
        "speakers",
        "Speakers",
        AudioFlow::Render,
        default_format(48_000, 2),
    );
    let mut rig = Rig::new(backend);
    rig.engine.apply(MixPlan::desktop_audio()).unwrap();
    rig.open_master_tap();
    rig.run_ms(200);

    rig.backend.remove_endpoint("speakers");
    rig.run_ms(3000);
    assert_eq!(rig.running(), Vec::<String>::new());
    let status = rig.desktop_status();
    assert_eq!(status.status, SourceStatus::Reconnecting);
    // Retries at 0.25, 0.75, 1.75 s after the loss, all failing.
    assert!(status.open_failures >= 3, "{status:?}");

    rig.backend.add_endpoint(
        "speakers",
        "Speakers",
        AudioFlow::Render,
        default_format(48_000, 2),
    );
    rig.run_ms(100);
    assert_eq!(rig.running(), vec!["speakers"]);
    let status = rig.desktop_status();
    assert_eq!(status.status, SourceStatus::Running);
    assert_eq!(status.reopens, 1);

    // The tap never stopped: silence while the device was away.
    rig.run_ms(500);
    assert_continuous(&rig.frames);
    let left = rig.left(rig.frames.len() - 25);
    assert!(goertzel_amplitude(&left[..9600], 1000.0, 48_000) > 0.49);
}

#[test]
fn an_invalidated_stream_is_reopened_after_the_first_backoff() {
    let backend = FakeDeviceBackend::new();
    backend.add_endpoint(
        "speakers",
        "Speakers",
        AudioFlow::Render,
        default_format(48_000, 2),
    );
    let mut rig = Rig::new(backend);
    rig.engine.apply(MixPlan::desktop_audio()).unwrap();
    rig.run_ms(100);
    rig.backend.streams()[0].end(openrecord_application::ports::audio::StreamEnd::DeviceLost);
    rig.run_ms(100);
    assert_eq!(rig.running(), Vec::<String>::new());
    assert_eq!(rig.desktop_status().status, SourceStatus::Reconnecting);
    rig.run_ms(250);
    assert_eq!(rig.running(), vec!["speakers"]);
    assert_eq!(rig.desktop_status().reopens, 1);
}

#[test]
fn a_format_change_reopens_with_the_new_format() {
    let backend = FakeDeviceBackend::new();
    backend.add_endpoint(
        "speakers",
        "Speakers",
        AudioFlow::Render,
        default_format(48_000, 2),
    );
    let mut rig = Rig::new(backend);
    rig.engine.apply(MixPlan::desktop_audio()).unwrap();
    rig.open_master_tap();
    rig.run_ms(300);
    rig.backend
        .set_format("speakers", default_format(96_000, 6));
    rig.run_ms(500);
    assert_eq!(rig.running(), vec!["speakers"]);
    let status = rig.desktop_status();
    assert_eq!(status.format.unwrap().sample_rate, 96_000);
    assert_eq!(status.format.unwrap().channels, 6);
    assert_eq!(status.reopens, 1);
    // 5.1 without a mask: front left/right at unity, centre at -3 dB,
    // surrounds at -3 dB on their side, LFE dropped. The simulated device
    // puts the same tone on all six channels: 1 + 0.707 + 0.707 = 2.414.
    let left = rig.left(rig.frames.len() - 25);
    let level = goertzel_amplitude(&left[..9600], 1000.0, 48_000);
    assert!((level - 0.5 * 2.414).abs() < 0.02, "level {level}");
    assert_continuous(&rig.frames);
}

#[test]
fn gains_mutes_and_meters() {
    let mut rig = Rig::new(two_outputs());
    let mut plan = MixPlan::desktop_audio();
    plan.sources[0].gain = 0.5;
    rig.engine.apply(plan.clone()).unwrap();
    rig.open_master_tap();
    let meters = rig.engine.meters();
    let mut readings: Vec<MeterReading> = Vec::new();
    rig.run_ms(500);
    // Start a fresh measurement window once the source runs.
    meters.read(&mut readings);
    rig.run_ms(500);
    meters.read(&mut readings);
    let master = readings
        .iter()
        .find(|r| r.target == MeterTarget::Master)
        .unwrap();
    // Sine of amplitude 0.25 after gain: peak -12 dBFS, RMS -15 dBFS.
    assert!((master.peak_dbfs[0] + 12.04).abs() < 0.1, "{master:?}");
    assert!((master.rms_dbfs[0] + 15.05).abs() < 0.1, "{master:?}");
    assert!(readings
        .iter()
        .any(|r| r.target == MeterTarget::Source(DESKTOP)));

    plan.sources[0].muted = true;
    rig.engine.apply(plan).unwrap();
    rig.run_ms(100);
    meters.read(&mut readings);
    rig.run_ms(100);
    meters.read(&mut readings);
    let master = readings
        .iter()
        .find(|r| r.target == MeterTarget::Master)
        .unwrap();
    assert_eq!(master.peak_dbfs[0], f32::NEG_INFINITY);
    // Gain changes did not reopen anything.
    assert_eq!(rig.desktop_status().reopens, 0);
    assert_eq!(rig.backend.streams().len(), 1);
}

#[test]
fn removing_a_source_stops_its_stream_and_taps_close_with_their_receiver() {
    let mut rig = Rig::new(two_outputs());
    rig.engine.apply(MixPlan::desktop_audio()).unwrap();
    rig.open_master_tap();
    let track = rig
        .engine
        .open_tap(
            TapId::Track(AudioTrackId::from_raw(1)),
            TapConfig::default(),
        )
        .unwrap();
    assert!(rig
        .engine
        .open_tap(
            TapId::Track(AudioTrackId::from_raw(2)),
            TapConfig::default()
        )
        .is_err());
    rig.run_ms(200);
    assert_eq!(rig.engine.metrics().taps.len(), 2);
    drop(track);
    rig.run_ms(100);
    assert_eq!(rig.engine.metrics().taps.len(), 1);

    rig.engine.apply(MixPlan::default()).unwrap();
    rig.run_ms(100);
    assert_eq!(rig.running(), Vec::<String>::new());
    assert_eq!(rig.engine.metrics().sources.len(), 0);
    // The tap keeps delivering silence on the same timeline.
    let before = rig.frames.len();
    rig.run_ms(100);
    assert!(rig.frames.len() >= before + 9);
    assert_continuous(&rig.frames);
}

#[test]
fn lost_notifications_trigger_a_rescan() {
    let mut rig = Rig::new(two_outputs());
    rig.engine.apply(MixPlan::desktop_audio()).unwrap();
    // Overflow the event channel without the control thread running.
    for _ in 0..100 {
        rig.backend
            .emit(&AudioDeviceEvent::Added(AudioEndpointId::new("nothing")));
    }
    rig.backend.set_default("headset");
    rig.run_ms(100);
    assert_eq!(rig.engine.metrics().device_rescans, 1);
    // The rescan found the new default even though its event was lost.
    assert_eq!(rig.running(), vec!["headset"]);
}

#[test]
fn the_threaded_engine_runs_and_shuts_down() {
    let backend = FakeDeviceBackend::new();
    backend.add_endpoint(
        "speakers",
        "Speakers",
        AudioFlow::Render,
        default_format(48_000, 2),
    );
    let clock: Arc<dyn MediaClock> = Arc::new(openrecord_media_core::SystemMediaClock::new());
    let engine = AudioEngine::start(
        &AudioEngineConfig::default(),
        Arc::new(backend.clone()),
        Arc::clone(&clock),
        Arc::new(NoRealtimeThreads),
    )
    .unwrap();
    engine.apply(MixPlan::desktop_audio()).unwrap();
    // The tap thread sleeps by then; the tap opened below wakes it.
    std::thread::sleep(Duration::from_millis(50));
    let tap = engine
        .open_tap(TapId::Master, TapConfig::default())
        .unwrap();
    let stream = backend.running_streams().remove(0);
    let start = clock.now().ticks;
    let mut device = SimDevice::new(48_000, 2, 480, start, 1000.0, 0.5);
    let mut received = 0;
    // Until the engine has mixed and the tap has given what is asked, on a
    // busy machine too.
    let deadline = Instant::now() + Duration::from_secs(60);
    while engine.metrics().mixer.blocks < 20 || received < 15 {
        assert!(
            Instant::now() < deadline,
            "{received} frames, {:?}",
            engine.metrics()
        );
        while device.next_ready_ns() <= clock.now().ticks {
            stream.push(device.next_packet(PacketFlags::NONE));
        }
        received += tap.frames.try_iter().count();
        std::thread::sleep(Duration::from_millis(2));
    }
    let metrics = engine.metrics();
    assert!(!metrics.mixer.realtime);
    // Without a tap again, the engine still stops.
    drop(tap);
    std::thread::sleep(Duration::from_millis(50));
    engine.shutdown();
    assert!(stream.is_stopped());
    assert!(engine.apply(MixPlan::desktop_audio()).is_err());
}
