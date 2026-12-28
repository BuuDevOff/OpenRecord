//! Core Audio on the Mac running the tests (ADR-0387).
//!
//! Every test opens real devices and is ignored: run them with
//! `cargo test -p openrecord-audio-devices --test coreaudio_live -- --ignored --nocapture`.
//! They read the microphone and what the computer plays without keeping
//! either, and play silence or, on a device nobody hears, a tone.

#![cfg(target_os = "macos")]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use openrecord_application::ports::audio::{
    AudioDeviceBackend, AudioDeviceError, AudioDeviceEvent, AudioEndpointId, AudioEndpointInfo,
    AudioFlow, AudioInputSink, AudioOutputSource, BufferSize, EndpointSelector, InputPacket,
    PacketFlags, PendingAudioStream, RenderBuffer, RenderFormat, StreamEnd, StreamFormat,
};
use openrecord_audio_devices::coreaudio::CoreAudioBackend;
use openrecord_audio_devices::mac_audio::{endpoint_id, parse_endpoint};
use openrecord_media_core::{MediaClock, SystemMediaClock};

fn backend() -> (CoreAudioBackend, Arc<SystemMediaClock>) {
    let clock = Arc::new(SystemMediaClock::new());
    (CoreAudioBackend::new(clock.clone()), clock)
}

/// Said when a tap opened, and gave its sink back at once, without a
/// packet.
const HELD: &str = "SKIPPED: no sound came; macOS is still asking whether it may be recorded";

/// What a sink saw.
#[derive(Debug, Default, Clone)]
struct Seen {
    packets: u64,
    frames: u64,
    peak: f32,
    /// Zero crossings of the first channel, upwards.
    crossings: u64,
    last: f32,
    times: Vec<(i64, u64, u32)>,
    ends: Vec<StreamEnd>,
}

#[derive(Debug)]
struct Watcher(Arc<Mutex<Seen>>);

impl AudioInputSink for Watcher {
    fn on_packet(&mut self, packet: InputPacket<'_>) {
        let mut seen = self.0.lock().unwrap();
        assert_eq!(
            packet.samples.len(),
            packet.frames as usize * usize::from(packet.channels)
        );
        assert!(!packet.flags.contains(PacketFlags::TIMESTAMP_ERROR));
        seen.packets += 1;
        seen.frames += u64::from(packet.frames);
        for frame in packet.samples.chunks(usize::from(packet.channels)) {
            let sample = frame[0];
            seen.peak = seen.peak.max(sample.abs());
            if seen.last < 0.0 && sample >= 0.0 {
                seen.crossings += 1;
            }
            if sample != 0.0 {
                seen.last = sample;
            }
        }
        seen.times.push((
            packet.capture_time_ns,
            packet.device_position,
            packet.frames,
        ));
    }

    fn on_stream_end(&mut self, end: StreamEnd) {
        self.0.lock().unwrap().ends.push(end);
    }
}

/// Run `pending` for `length` and give what came, checked against the
/// clock.
fn record(
    pending: Box<dyn PendingAudioStream>,
    clock: &SystemMediaClock,
    length: Duration,
) -> (StreamFormat, Seen) {
    let format = *pending.format();
    let seen = Arc::new(Mutex::new(Seen::default()));
    let began = clock.now().as_nanos().unwrap();
    let handle = pending
        .start(Box::new(Watcher(Arc::clone(&seen))))
        .expect("start");
    std::thread::sleep(length);
    let metrics = handle.metrics();
    assert!(!handle.has_ended());
    let sink = handle.stop().expect("the sink comes back");
    let ended = clock.now().as_nanos().unwrap();
    drop(sink);
    let after = seen.lock().unwrap().packets;
    std::thread::sleep(Duration::from_millis(100));
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.packets, after, "nothing comes after the stop");
    assert_eq!(seen.ends, [StreamEnd::Stopped]);
    println!(
        "  {format:?}\n  {metrics:?}\n  peak {}, {} crossings",
        seen.peak, seen.crossings
    );
    for (time, ..) in &seen.times {
        assert!(
            (began - 200_000_000..ended + 200_000_000).contains(time),
            "{time} is not between {began} and {ended}"
        );
    }
    (format, seen)
}

/// What came lasts about as long as it was read for.
fn assert_steady(format: &StreamFormat, seen: &Seen, length: Duration) {
    let seconds =
        |frames: u64| Duration::from_secs(frames).as_secs_f64() / f64::from(format.sample_rate);
    let got = seconds(seen.frames);
    assert!(
        (0.5 * length.as_secs_f64()..1.3 * length.as_secs_f64()).contains(&got),
        "{got} s of sound in {length:?}"
    );
    for pair in seen.times.windows(2) {
        assert_eq!(pair[0].1 + u64::from(pair[0].2), pair[1].1, "no gap");
    }
}

/// A sine of 1 kHz at a low level.
#[derive(Debug, Default)]
struct Tone {
    level: f32,
    position: u32,
    ends: Arc<Mutex<Vec<StreamEnd>>>,
}

impl AudioOutputSource for Tone {
    fn on_render(&mut self, buffer: RenderBuffer<'_>) -> u32 {
        for frame in buffer
            .samples
            .chunks_mut(usize::from(buffer.channels).max(1))
        {
            #[allow(clippy::cast_precision_loss)]
            let phase = (self.position % 48) as f32 / 48.0;
            frame.fill(self.level * (phase * std::f32::consts::TAU).sin());
            self.position += 1;
        }
        buffer.frames
    }

    fn on_stream_end(&mut self, end: StreamEnd) {
        self.ends.lock().unwrap().push(end);
    }
}

/// Whether nobody hears `endpoint`: the null or virtual device of a test
/// machine.
fn unheard(endpoint: &AudioEndpointInfo) -> bool {
    let name = endpoint.name.to_lowercase();
    name.contains("null") || name.contains("virtual") || name.contains("blackhole")
}

#[test]
#[ignore = "lists the real devices of this Mac"]
fn endpoints_are_listed_with_their_defaults_live() {
    let (backend, _) = backend();
    let endpoints = backend.enumerate().unwrap();
    for endpoint in &endpoints {
        println!("{endpoint:?}");
        let details = backend.endpoint_details(&endpoint.id).unwrap();
        println!("  {details:?}");
        assert!(details.physical_device.is_some());
        assert_eq!(
            details.buffer.is_some(),
            endpoint.flow == AudioFlow::Capture
        );
        assert_eq!(parse_endpoint(&endpoint.id).unwrap().1, endpoint.flow);
    }
    for flow in [AudioFlow::Render, AudioFlow::Capture] {
        let defaults = endpoints
            .iter()
            .filter(|endpoint| endpoint.flow == flow && endpoint.is_default_console)
            .count();
        assert!(defaults <= 1);
    }
    let missing = endpoint_id("nobody", AudioFlow::Capture);
    assert!(matches!(
        backend.endpoint_details(&missing),
        Err(AudioDeviceError::NotFound)
    ));
}

#[test]
#[ignore = "reads the real inputs of this Mac"]
fn every_input_gives_steady_packets_and_its_sink_back_live() {
    let (backend, clock) = backend();
    let length = Duration::from_secs(1);
    for endpoint in backend.enumerate().unwrap() {
        if endpoint.flow != AudioFlow::Capture {
            assert!(matches!(
                backend.open_capture(&endpoint.id),
                Err(AudioDeviceError::WrongFlow { .. })
            ));
            continue;
        }
        println!("{}", endpoint.name);
        let pending = match backend.open_capture(&endpoint.id) {
            Ok(pending) => pending,
            Err(AudioDeviceError::Unsupported(why)) => {
                println!("SKIPPED: {why}");
                return;
            }
            Err(error) => panic!("{error}"),
        };
        let (format, seen) = record(pending, &clock, length);
        assert_steady(&format, &seen, length);
    }
}

#[test]
#[ignore = "reads the real default input of this Mac"]
fn a_period_is_taken_for_the_stream_and_given_back_live() {
    let (backend, clock) = backend();
    let Ok(input) = backend.resolve(&EndpointSelector::Default(AudioFlow::Capture)) else {
        println!("SKIPPED: no input");
        return;
    };
    let id = input.info.id;
    let range = backend.endpoint_details(&id).unwrap().buffer.unwrap();
    let wanted = range
        .nearest(range.default_frames / 2)
        .expect("a well-formed range");
    println!("{range:?}, asked {wanted:?}");
    let pending = match backend.open_with_period(&id, Some(wanted)) {
        Ok(pending) => pending,
        Err(AudioDeviceError::Unsupported(why)) => {
            println!("SKIPPED: {why}");
            return;
        }
        Err(error) => panic!("{error}"),
    };
    let taken = BufferSize {
        frames: pending.format().buffer_frames,
        sample_rate: pending.format().sample_rate,
    };
    assert_eq!(taken, wanted);
    assert_eq!(pending.format().device_period, wanted.duration());
    let (_, seen) = record(pending, &clock, Duration::from_millis(500));
    println!("packets of {} frames", seen.times[1].2);
    assert_eq!(seen.times[1].2, wanted.frames);
    let after = backend.endpoint_details(&id).unwrap().buffer.unwrap();
    assert_eq!(after.default_frames, range.default_frames);
}

#[test]
#[ignore = "plays silence on the real outputs of this Mac"]
fn every_output_asks_for_frames_in_the_engines_format_live() {
    let (backend, _) = backend();
    for endpoint in backend.enumerate().unwrap() {
        if endpoint.flow != AudioFlow::Render {
            assert!(matches!(
                backend.open_render(&endpoint.id, RenderFormat::new(48_000, 2)),
                Err(AudioDeviceError::WrongFlow { .. })
            ));
            continue;
        }
        for format in [
            RenderFormat::new(48_000, 2),
            RenderFormat::new(48_000, 6),
            RenderFormat::new(44_100, 1),
        ] {
            let pending = backend.open_render(&endpoint.id, format).unwrap();
            assert!(format.matches(pending.format()));
            println!("{}: {:?}", endpoint.name, pending.format());
            let ends = Arc::default();
            let handle = pending
                .start(Box::new(Tone {
                    ends: Arc::clone(&ends),
                    ..Tone::default()
                }))
                .unwrap();
            std::thread::sleep(Duration::from_millis(600));
            let metrics = handle.metrics();
            println!("  {metrics:?}");
            assert!(!handle.has_ended());
            assert!(handle.stop().is_some());
            assert!(metrics.requests > 0);
            assert_eq!(metrics.underruns, 0);
            let seconds =
                Duration::from_secs(metrics.frames).as_secs_f64() / f64::from(format.sample_rate);
            assert!((0.2..1.2).contains(&seconds), "{seconds} s asked");
            assert_eq!(*ends.lock().unwrap(), [StreamEnd::Stopped]);
        }
    }
}

/// The output a test may play a tone on.
fn silent_output(backend: &CoreAudioBackend) -> Option<AudioEndpointInfo> {
    let mut outputs: Vec<_> = backend
        .enumerate()
        .unwrap()
        .into_iter()
        .filter(|endpoint| endpoint.flow == AudioFlow::Render && unheard(endpoint))
        .collect();
    outputs.sort_by_key(|endpoint| !endpoint.is_default_console);
    outputs.into_iter().next()
}

#[test]
#[ignore = "plays a tone on an output nobody hears and records it"]
fn what_an_output_plays_is_recorded_live() {
    let (backend, clock) = backend();
    if let Err(error) = CoreAudioBackend::taps_available() {
        println!("SKIPPED: {error}");
        return;
    }
    let Some(output) = silent_output(&backend) else {
        println!("SKIPPED: this Mac has only outputs somebody may hear");
        return;
    };
    println!("{}", output.name);
    let playing = backend
        .open_render(&output.id, RenderFormat::new(48_000, 2))
        .unwrap()
        .start(Box::new(Tone {
            level: 0.25,
            ..Tone::default()
        }))
        .unwrap();
    let before = backend.enumerate().unwrap().len();
    let pending = backend.open_loopback(&output.id).expect("open the tap");
    assert_eq!(
        backend.enumerate().unwrap().len(),
        before,
        "the device of a tap is not listed"
    );
    let length = Duration::from_secs(2);
    let (format, seen) = record(pending, &clock, length);
    drop(playing);
    if seen.packets == 0 {
        println!("{HELD}");
        return;
    }
    // The user may have refused the recording of the computer's sound,
    // which macOS answers with silence.
    println!(
        "  tone {}",
        if seen.peak > 0.2 {
            "heard"
        } else {
            "NOT heard"
        }
    );
    assert_steady(&format, &seen, length);
    if seen.peak > 0.0 {
        assert!((0.2..0.3).contains(&seen.peak), "{}", seen.peak);
        assert!((1_500..=2_300).contains(&seen.crossings));
    }
}

#[test]
#[ignore = "starts a player on an output nobody hears and records it"]
fn an_application_is_recorded_until_it_ends_live() {
    let (backend, _) = backend();
    if let Err(error) = CoreAudioBackend::taps_available() {
        println!("SKIPPED: {error}");
        return;
    }
    if silent_output(&backend).is_none_or(|output| !output.is_default_console) {
        println!("SKIPPED: the default output may be heard");
        return;
    }
    let mut player = std::process::Command::new("/usr/bin/afplay")
        .args(["--time", "4", "/System/Library/Sounds/Submarine.aiff"])
        .args(["--rate", "0.3"])
        .spawn()
        .expect("afplay is part of macOS");
    let found = (0..40).find_map(|_| {
        std::thread::sleep(Duration::from_millis(50));
        backend
            .running_applications()
            .unwrap()
            .into_iter()
            .find(|application| application.name == "afplay")
    });
    let source = found.expect("afplay is listed").source;
    assert!(backend
        .application_sources()
        .unwrap()
        .iter()
        .any(|listed| listed.id == source));
    let pending = backend.open_application(&source).expect("open the tap");
    println!("  {:?}", pending.format());
    assert_eq!(pending.format().channels, 2);
    let seen = Arc::new(Mutex::new(Seen::default()));
    let handle = pending.start(Box::new(Watcher(Arc::clone(&seen)))).unwrap();
    player.wait().unwrap();
    for _ in 0..60 {
        if handle.has_ended() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    println!("  {:?}", handle.metrics());
    assert!(handle.has_ended(), "the stream ends with its application");
    assert!(handle.stop().is_some());
    let seen = seen.lock().unwrap();
    println!("  {} packets, peak {}", seen.packets, seen.peak);
    assert_eq!(seen.ends, [StreamEnd::DeviceLost]);
    if seen.packets == 0 {
        println!("{HELD}");
    }
    assert!(matches!(
        backend.open_application(&source),
        Err(AudioDeviceError::NotFound)
    ));
}

#[test]
#[ignore = "opens two streams on the real devices of this Mac"]
fn notifications_start_and_stop_and_miss_nothing_at_rest_live() {
    let (backend, _) = backend();
    let (events, received) = crossbeam_channel::bounded::<AudioDeviceEvent>(32);
    let subscription = backend.subscribe(events).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    println!("{:?}", received.try_iter().collect::<Vec<_>>());
    assert!(!subscription.take_missed_events());
    drop(subscription);
    assert!(received.recv().is_err(), "nothing holds the sender");
    let missing = AudioEndpointId::new("coreaudio-output:nobody");
    assert!(matches!(
        backend.open_render(&missing, RenderFormat::new(48_000, 2)),
        Err(AudioDeviceError::NotFound)
    ));
}
