//! Sound served on the network as an input of the routing (TASK.md 6.1x,
//! ADR-0323), from a real server on this computer's loopback address:
//! nothing leaves it and no audio device is opened.

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openrecord_application::in_memory::{InMemoryAudioRoutingRepository, UnavailablePresetCodec};
use openrecord_application::ports::audio::{
    network_device, AudioDeviceBackend, AudioDeviceError, AudioInputSink, AudioStreamHandle,
    DeviceRef, EndpointSelector, InputPacket, NoRealtimeThreads, StreamEnd,
};
use openrecord_application::ports::audio_engine::{
    AudioEnginePort, SourceKey, SourceStatus, TapConfig, TapId,
};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_audio::network::NetworkBackend;
use openrecord_audio::testing::fake_backend::FakeDeviceBackend;
use openrecord_audio::testing::signal::goertzel_amplitude;
use openrecord_audio::{AudioEngine, AudioEngineConfig};
use openrecord_domain::audio_routing::{InputKind, NetworkSource};
use openrecord_media_core::{MediaClock, SystemMediaClock};

/// How long a test waits for what must come.
const PATIENCE: Duration = Duration::from_secs(60);

fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !done() {
        assert!(Instant::now() < deadline, "{what} never came");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A listener of this test's own, and the source it serves.
fn server() -> (TcpListener, NetworkSource) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let source = NetworkSource::parse(&format!("http://127.0.0.1:{port}/live.wav")).unwrap();
    (listener, source)
}

/// Take the next request and answer with `head`.
fn accept(listener: &TcpListener, head: &str) -> TcpStream {
    let (mut client, _) = listener.accept().unwrap();
    let mut asked = BufReader::new(client.try_clone().unwrap());
    let mut line = String::new();
    asked.read_line(&mut line).unwrap();
    assert_eq!(line, "GET /live.wav HTTP/1.0\r\n");
    while line != "\r\n" {
        line.clear();
        asked.read_line(&mut line).unwrap();
    }
    client.write_all(head.as_bytes()).unwrap();
    client.write_all(b"\r\n\r\n").unwrap();
    client
}

/// The WAV header of 16-bit samples, with no size known.
fn wav(rate: u32, channels: u16) -> Vec<u8> {
    let mut header = b"RIFF\xff\xff\xff\xffWAVEfmt \x10\0\0\0\x01\0".to_vec();
    header.extend(channels.to_le_bytes());
    header.extend(rate.to_le_bytes());
    header.extend((rate * 2 * u32::from(channels)).to_le_bytes());
    header.extend((2 * channels).to_le_bytes());
    header.extend(b"\x10\0data\xff\xff\xff\xff");
    header
}

fn level(samples: usize, level: i16) -> Vec<u8> {
    std::iter::repeat_n(level.to_le_bytes(), samples)
        .flatten()
        .collect()
}

/// What a sink was given.
#[derive(Debug, Default)]
struct Heard {
    samples: Vec<f32>,
    /// Position and frames of each packet.
    packets: Vec<(u64, u32)>,
    ended: Option<StreamEnd>,
}

#[derive(Debug)]
struct Sink(Arc<Mutex<Heard>>);

impl AudioInputSink for Sink {
    fn on_packet(&mut self, packet: InputPacket<'_>) {
        let mut heard = self.0.lock().unwrap();
        heard.samples.extend_from_slice(packet.samples);
        heard.packets.push((packet.device_position, packet.frames));
    }

    fn on_stream_end(&mut self, end: StreamEnd) {
        self.0.lock().unwrap().ended = Some(end);
    }
}

fn backend() -> NetworkBackend {
    NetworkBackend::new(
        Arc::new(FakeDeviceBackend::new()),
        Arc::new(SystemMediaClock::new()),
    )
}

/// Open `device` once it resolves.
fn listen(
    backend: &NetworkBackend,
    device: &DeviceRef,
) -> (Box<dyn AudioStreamHandle>, Arc<Mutex<Heard>>) {
    let selector = EndpointSelector::Device(device.clone());
    wait("the sound", || backend.resolve(&selector).is_ok());
    let heard = Arc::new(Mutex::new(Heard::default()));
    let pending = backend.open_capture(&device.id).unwrap();
    let handle = pending.start(Box::new(Sink(Arc::clone(&heard)))).unwrap();
    (handle, heard)
}

/// Every sample served after the stream opened, in the server's format,
/// each once and in order; then the server's end, and a new connection.
#[test]
fn a_served_sound_is_heard_whole_until_its_server_goes() {
    let (listener, source) = server();
    let backend = backend();
    let device = network_device(&source);
    let selector = EndpointSelector::Device(device.clone());
    // Asked, and not there before the server answers.
    assert_eq!(
        backend.resolve(&selector).err(),
        Some(AudioDeviceError::NotFound)
    );
    let mut client = accept(&listener, "HTTP/1.0 200 OK");
    client.write_all(&wav(44_100, 2)).unwrap();
    let (handle, heard) = listen(&backend, &device);
    assert_eq!(handle.format().sample_rate, 44_100);
    assert_eq!(handle.format().channels, 2);
    // 200 pieces of silence, then 200 at a half, cut unevenly.
    client.write_all(&level(88_000, 0)).unwrap();
    for piece in level(88_000, 16_384).chunks(1_001) {
        client.write_all(piece).unwrap();
    }
    // The last piece handed over is whole: nothing is cut off here.
    wait("the last sample", || {
        heard.lock().unwrap().samples.len() == 2 * 88_000
    });
    {
        let heard = heard.lock().unwrap();
        let (silent, loud) = heard.samples.split_at(88_000);
        assert!(silent.iter().all(|s| *s == 0.0));
        assert!(loud.iter().all(|s| (*s - 0.5).abs() < f32::EPSILON));
        let mut next = 0;
        for (position, frames) in &heard.packets {
            assert_eq!(*position, next);
            next += u64::from(*frames);
        }
        assert_eq!(handle.metrics().frames, next);
        assert_eq!(heard.ended, None);
    }

    // The server goes: the stream ends as a lost device, and the source
    // connects again once asked.
    drop(client);
    wait("the end", || handle.has_ended());
    wait("the word of it", || {
        heard.lock().unwrap().ended == Some(StreamEnd::DeviceLost)
    });
    assert!(handle.stop().is_some(), "the sink comes back");
    assert!(backend.resolve(&selector).is_err());
    let mut client = accept(&listener, "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked");
    let header = wav(48_000, 1);
    let size = format!("{:x}\r\n", header.len());
    client.write_all(size.as_bytes()).unwrap();
    client.write_all(&header).unwrap();
    client.write_all(b"\r\n").unwrap();
    let (handle, heard) = listen(&backend, &device);
    assert_eq!(handle.format().channels, 1);
    // Closed with its stream: the server sees it.
    handle.stop();
    assert_eq!(heard.lock().unwrap().ended, Some(StreamEnd::Stopped));
    client
        .set_read_timeout(Some(PATIENCE))
        .expect("a wait with an end");
    let gone = std::io::Read::read(&mut client, &mut [0; 1]);
    assert!(!matches!(gone, Ok(1..)), "the connection is closed");
}

/// What is no live sound says so without naming the server, and is not
/// asked again at once.
#[test]
fn a_server_of_something_else_is_refused_and_left_alone() {
    let (listener, source) = server();
    let backend = backend();
    let selector = EndpointSelector::Device(network_device(&source));
    assert!(backend.resolve(&selector).is_err());
    drop(accept(&listener, "HTTP/1.1 404 Not Found"));
    let mut said = String::new();
    wait("the refusal", || {
        let error = backend.resolve(&selector).expect_err("no sound");
        said = error.to_string();
        matches!(error, AudioDeviceError::UnsupportedFormat(_))
    });
    assert!(
        said.contains("WAV") && !said.contains("127.0.0.1"),
        "{said}"
    );
    listener.set_nonblocking(true).unwrap();
    assert!(backend.resolve(&selector).is_err());
    assert!(listener.accept().is_err(), "it is not asked again yet");
}

/// The command the user guide gives, on the loopback address: a tone
/// served live by `ffmpeg` itself. Skipped, saying so, without `ffmpeg`.
#[test]
fn what_ffmpeg_serves_is_heard() {
    let (listener, source) = server();
    // The port is `ffmpeg`'s now.
    drop(listener);
    let serving = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-re", "-f", "lavfi"])
        .args(["-i", "sine=frequency=1000:sample_rate=48000"])
        .args(["-f", "wav", "-listen", "1", source.address()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut serving) = serving else {
        println!("skipped: ffmpeg is not installed");
        return;
    };
    let backend = backend();
    let (handle, heard) = listen(&backend, &network_device(&source));
    assert_eq!(handle.format().sample_rate, 48_000);
    assert_eq!(handle.format().channels, 1);
    // Half a second of it, as `sine` makes it: an eighth of full scale.
    wait("the tone", || heard.lock().unwrap().samples.len() >= 24_000);
    let tone = heard.lock().unwrap().samples.clone();
    let level = goertzel_amplitude(&tone[..24_000], 1000.0, 48_000);
    assert!((level - 0.125).abs() < 0.005, "{level}");
    handle.stop();
    // It may have ended with its only client.
    let _ = serving.kill();
    serving.wait().unwrap();
}

/// From the routing service to the Master mix of the running engine.
#[test]
fn a_network_input_added_to_the_routing_reaches_the_mix() {
    let (listener, source) = server();
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let engine = AudioEngine::start(
        &AudioEngineConfig::default(),
        Arc::new(FakeDeviceBackend::new()),
        clock,
        Arc::new(NoRealtimeThreads),
    )
    .unwrap();
    let engine = Arc::new(engine);
    let routing = AudioRoutingService::open(
        Arc::new(InMemoryAudioRoutingRepository::default()),
        Arc::new(UnavailablePresetCodec),
    )
    .unwrap();
    routing
        .attach_engine(Arc::clone(&engine) as Arc<dyn AudioEnginePort>)
        .unwrap();
    routing
        .add_input("Console", InputKind::Network(source))
        .unwrap();
    let key = SourceKey(routing.document().inputs[1].id.get());

    // A live sender: 10 ms of a quarter's level every 10 ms.
    let stop = Arc::new(AtomicBool::new(false));
    let sending = {
        let stop = Arc::clone(&stop);
        std::thread::spawn(move || {
            let mut client = accept(&listener, "HTTP/1.0 200 OK");
            client.write_all(&wav(48_000, 2)).unwrap();
            let piece = level(960, 8_192);
            let start = Instant::now();
            let mut sent = 0;
            while !stop.load(Ordering::Acquire) {
                client.write_all(&piece).unwrap();
                sent += 1;
                let next = start + Duration::from_millis(10) * sent;
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
            }
        })
    };
    let tap = engine
        .open_tap(TapId::Master, TapConfig::default())
        .unwrap();
    let mut loudest = 0.0_f32;
    wait("the sound in the mix", || {
        for frame in tap.frames.try_iter() {
            let (samples, _) = frame.frame.data.as_chunks::<4>();
            loudest = samples
                .iter()
                .map(|bytes| f32::from_le_bytes(*bytes).abs())
                .fold(0.0, f32::max);
        }
        (loudest - 0.25).abs() < 0.01
    });
    let status = |engine: &AudioEngine| {
        let sources = engine.metrics().sources;
        sources.iter().find(|s| s.key == key).unwrap().status
    };
    assert_eq!(status(&engine), SourceStatus::Running);
    // The sender goes: the source is one that comes back later.
    stop.store(true, Ordering::Release);
    sending.join().unwrap();
    wait("the loss", || status(&engine) == SourceStatus::Reconnecting);
    // No address in what the engine reports.
    let metrics = format!("{:?}", engine.metrics().sources);
    assert!(!metrics.contains("127.0.0.1"), "{metrics}");
    engine.shutdown();
}
