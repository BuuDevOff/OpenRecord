//! Modules of the server, players, and what records and measures.

use std::f64::consts::TAU;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openrecord_application::ports::audio::{
    AudioDeviceBackend, AudioEndpointId, AudioInputSink, AudioStreamHandle, InputPacket,
    PacketFlags, StreamEnd,
};
use openrecord_audio_devices::pulse::PulseBackend;
use openrecord_audio_devices::realtime::LinuxRealtimeThreads;
use openrecord_media_core::{MediaClock, SystemMediaClock};

pub const RATE: u32 = 48_000;

pub fn clock() -> Arc<SystemMediaClock> {
    Arc::new(SystemMediaClock::new())
}

pub fn backend_on(clock: Arc<SystemMediaClock>) -> PulseBackend {
    PulseBackend::new(clock, Arc::new(LinuxRealtimeThreads))
}

pub fn backend() -> PulseBackend {
    backend_on(clock())
}

pub fn pactl(arguments: &[&str]) -> String {
    let output = Command::new("pactl")
        .args(arguments)
        .output()
        .expect("pactl runs");
    assert!(
        output.status.success(),
        "pactl {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// A module of the server, unloaded when dropped.
pub struct Module(String);

impl Module {
    pub fn load(arguments: &[&str]) -> Self {
        let module = Self(pactl(&[&["load-module"], arguments].concat()));
        // PipeWire makes the device after it answered.
        std::thread::sleep(Duration::from_millis(300));
        module
    }

    /// A silent output of 32-bit floats.
    pub fn sink(name: &str, rate: u32) -> Self {
        Self::load(&[
            "module-null-sink",
            &format!("sink_name={name}"),
            "format=float32le",
            &format!("rate={rate}"),
            "channels=2",
        ])
    }
}

impl Drop for Module {
    fn drop(&mut self) {
        let _ = Command::new("pactl")
            .args(["unload-module", &self.0])
            .stderr(Stdio::null())
            .status();
    }
}

pub fn output(name: &str) -> AudioEndpointId {
    AudioEndpointId::new(format!("sink:{name}"))
}

pub fn input(name: &str) -> AudioEndpointId {
    AudioEndpointId::new(format!("source:{name}"))
}

/// The "frequency" of noise.
pub const NOISE: f64 = 0.0;

/// Frame `frame` of a noise that never repeats, from -1 to 1.
fn noise(frame: u32) -> f64 {
    let mut value = frame.wrapping_mul(0x9E37_79B9) ^ 0x5bd1_e995;
    value ^= value >> 15;
    value = value.wrapping_mul(0x2C1B_3C6D);
    value ^= value >> 12;
    value = value.wrapping_mul(0x297A_2D39);
    value ^= value >> 15;
    f64::from(value) / f64::from(u32::MAX) * 2.0 - 1.0
}

/// A program that plays a tone, ended when dropped.
pub struct Player {
    child: Child,
    folder: PathBuf,
}

impl Player {
    /// Play `seconds` of `hertz` at `level` on `sink`, by a copy of
    /// `pacat` called `program`.
    pub fn start(program: &str, sink: &str, hertz: f64, level: f64, seconds: u32) -> Self {
        let folder = std::env::temp_dir().join(format!(
            "or-linaudio-{}-{program}-{hertz}",
            std::process::id()
        ));
        std::fs::create_dir_all(&folder).unwrap();
        let tool = folder.join(program);
        std::fs::copy("/usr/bin/pacat", &tool).unwrap();
        let sound: Vec<u8> = (0..RATE * seconds)
            .flat_map(|frame| {
                let wave = if hertz == NOISE {
                    noise(frame)
                } else {
                    (TAU * hertz * f64::from(frame) / f64::from(RATE)).sin()
                };
                #[allow(clippy::cast_possible_truncation)]
                let sample = (level * wave) as f32;
                [sample.to_le_bytes(), sample.to_le_bytes()].concat()
            })
            .collect();
        let file = folder.join("tone.raw");
        std::fs::write(&file, sound).unwrap();
        let child = Command::new(&tool)
            .args(["--playback", "--raw", "--format=float32le", "--channels=2"])
            .arg(format!("--rate={RATE}"))
            .arg(format!("--device={sink}"))
            .arg("--latency-msec=60")
            .arg(&file)
            .spawn()
            .unwrap();
        Self { child, folder }
    }

    pub fn id(&self) -> u32 {
        self.child.id()
    }

    pub fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop();
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Packet {
    pub position: u64,
    pub time_ns: i64,
    pub received_ns: i64,
    pub frames: u32,
    pub flags: PacketFlags,
}

#[derive(Debug, Default)]
pub struct Recording {
    /// The first channel.
    pub samples: Vec<f32>,
    /// How far the second channel is from the first, at most.
    pub difference: f32,
    pub packets: Vec<Packet>,
    pub end: Option<StreamEnd>,
}

/// A sink that keeps everything. It allocates, which a real one must not.
#[derive(Debug)]
pub struct Recorder {
    clock: Arc<SystemMediaClock>,
    kept: Arc<Mutex<Recording>>,
}

impl Recorder {
    pub fn new(clock: &Arc<SystemMediaClock>) -> (Box<Self>, Arc<Mutex<Recording>>) {
        let kept = Arc::new(Mutex::new(Recording::default()));
        (
            Box::new(Self {
                clock: Arc::clone(clock),
                kept: Arc::clone(&kept),
            }),
            kept,
        )
    }
}

impl AudioInputSink for Recorder {
    fn on_packet(&mut self, packet: InputPacket<'_>) {
        let channels = usize::from(packet.channels);
        assert_eq!(packet.samples.len(), packet.frames as usize * channels);
        let mut kept = self.kept.lock().unwrap();
        for frame in packet.samples.chunks(channels) {
            kept.samples.push(frame[0]);
            let other = frame.get(1).copied().unwrap_or(frame[0]);
            kept.difference = kept.difference.max((frame[0] - other).abs());
        }
        kept.packets.push(Packet {
            position: packet.device_position,
            time_ns: packet.capture_time_ns,
            received_ns: self.clock.now().as_nanos().unwrap(),
            frames: packet.frames,
            flags: packet.flags,
        });
    }

    fn on_stream_end(&mut self, end: StreamEnd) {
        self.kept.lock().unwrap().end = Some(end);
    }
}

/// Wait until `done`, `seconds` at most.
pub fn wait_until(seconds: u64, mut done: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < end {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    done()
}

/// Wait for the first sound of `stream`. A silent output nobody listened
/// to has rendered up to two seconds ahead, and only then goes on.
pub fn wait_for_sound(stream: &dyn AudioStreamHandle) {
    let start = Instant::now();
    assert!(wait_until(5, || stream.metrics().frames > 0));
    println!("first sound after {} ms", start.elapsed().as_millis());
}

/// What a tone was measured to be.
#[derive(Debug)]
pub struct Tone {
    pub hertz: f64,
    pub level: f64,
    /// Largest distance between a sample and the tone.
    pub error: f64,
}

/// Fit one sine to `samples`, about `hertz` high. A missing, repeated or
/// silent piece anywhere shows as an error near the level itself.
#[allow(clippy::cast_precision_loss)]
pub fn measure(samples: &[f32], hertz: f64) -> Tone {
    // Whole periods of any tone that is a multiple of 10 Hz.
    let block = 4_800;
    let project = |samples: &[f32], start: usize, hertz: f64| {
        let step = TAU * hertz / f64::from(RATE);
        let (mut sine, mut cosine) = (0.0, 0.0);
        for (at, &sample) in samples.iter().enumerate() {
            let angle = step * (start + at) as f64;
            sine += f64::from(sample) * angle.sin();
            cosine += f64::from(sample) * angle.cos();
        }
        let scale = 2.0 / samples.len() as f64;
        (sine * scale, cosine * scale)
    };
    // The phase against the nominal tone turns by the frequency error.
    let mut turned = 0.0;
    let mut previous: Option<f64> = None;
    let blocks = samples.len() / block;
    for number in 0..blocks {
        let start = number * block;
        let (sine, cosine) = project(&samples[start..start + block], start, hertz);
        let phase = cosine.atan2(sine);
        if let Some(previous) = previous {
            let mut turn = phase - previous;
            turn -= TAU * (turn / TAU).round();
            turned += turn;
        }
        previous = Some(phase);
    }
    let seconds = ((blocks - 1) * block) as f64 / f64::from(RATE);
    let measured = hertz + turned / TAU / seconds;
    let (sine, cosine) = project(samples, 0, measured);
    let step = TAU * measured / f64::from(RATE);
    let error = samples
        .iter()
        .enumerate()
        .map(|(at, &sample)| {
            let angle = step * at as f64;
            (f64::from(sample) - sine * angle.sin() - cosine * angle.cos()).abs()
        })
        .fold(0.0, f64::max);
    Tone {
        hertz: measured,
        level: sine.hypot(cosine),
        error,
    }
}

/// Where the tone in `samples` breaks: the first sample and the length of
/// each broken piece. Between two breaks every sample follows from the
/// two before it.
pub fn breaks(samples: &[f32], hertz: f64) -> Vec<(usize, usize)> {
    let turn = 2.0 * (TAU * hertz / f64::from(RATE)).cos();
    let mut breaks: Vec<(usize, usize)> = Vec::new();
    for (at, three) in samples.windows(3).enumerate() {
        let expected = turn * f64::from(three[1]) - f64::from(three[0]);
        let silent = three.iter().all(|&sample| sample == 0.0);
        if silent || (f64::from(three[2]) - expected).abs() > 1e-3 {
            match breaks.last_mut() {
                Some((start, length)) if *start + *length + 4 > at => *length = at + 1 - *start,
                _ => breaks.push((at, 1)),
            }
        }
    }
    breaks
}

/// Try `record`, which says whether its recording has no break, up to
/// four times. A server on a busy computer misses its own deadlines now
/// and then, which its other clients hear too; a mistake of the backend
/// would break every attempt.
pub fn one_without_a_break(mut record: impl FnMut() -> bool) {
    let attempt = (1..=4).find(|_| record());
    println!("without a break at attempt {attempt:?}");
    assert!(attempt.is_some());
}

/// The amplitude of `hertz` in `samples`, whatever else they hold.
pub fn level_of(samples: &[f32], hertz: f64) -> f64 {
    measure(samples, hertz).level
}

/// The first sample above `level`.
pub fn onset(samples: &[f32], level: f32) -> Option<usize> {
    samples.iter().position(|sample| sample.abs() > level)
}

/// How regular the times of `packets` are.
#[derive(Debug)]
pub struct Times {
    /// Largest distance to the straight line through them.
    pub jitter_ns: f64,
    /// Rate against the nominal one, in parts per million.
    pub drift_ppm: f64,
    /// From the capture of the last frame of a packet to its delivery.
    pub delay_ms: (f64, f64),
}

/// Measure `packets`, whose positions must follow each other.
#[allow(clippy::cast_precision_loss)]
pub fn times(packets: &[Packet]) -> Times {
    for pair in packets.windows(2) {
        assert_eq!(
            pair[1].position,
            pair[0].position + u64::from(pair[0].frames),
            "positions follow each other"
        );
        assert!(pair[1].time_ns > pair[0].time_ns, "time goes on");
    }
    let origin = packets[0];
    let points: Vec<(f64, f64)> = packets
        .iter()
        .map(|packet| {
            let nominal = (packet.position - origin.position) as f64 * 1e9 / f64::from(RATE);
            (nominal, (packet.time_ns - origin.time_ns) as f64 - nominal)
        })
        .collect();
    let count = points.len() as f64;
    let mean_x = points.iter().map(|point| point.0).sum::<f64>() / count;
    let mean_y = points.iter().map(|point| point.1).sum::<f64>() / count;
    let slope = points
        .iter()
        .map(|(x, y)| (x - mean_x) * (y - mean_y))
        .sum::<f64>()
        / points
            .iter()
            .map(|(x, _)| (x - mean_x).powi(2))
            .sum::<f64>();
    let delays = packets.iter().map(|packet| {
        let end = packet.time_ns as f64 + f64::from(packet.frames) * 1e9 / f64::from(RATE);
        (packet.received_ns as f64 - end) / 1e6
    });
    Times {
        jitter_ns: points
            .iter()
            .map(|(x, y)| (y - mean_y - slope * (x - mean_x)).abs())
            .fold(0.0, f64::max),
        drift_ppm: slope * 1e6,
        delay_ms: delays.fold((f64::MAX, f64::MIN), |(least, most), delay| {
            (least.min(delay), most.max(delay))
        }),
    }
}

/// The media time of sample `at` of `recording`.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
pub fn time_of(recording: &Recording, at: usize) -> i64 {
    let mut before = 0;
    for packet in &recording.packets {
        let frames = packet.frames as usize;
        if at < before + frames {
            return packet.time_ns + ((at - before) as f64 * 1e9 / f64::from(RATE)) as i64;
        }
        before += frames;
    }
    panic!("sample {at} was not recorded");
}

/// How much later `other` places the same sound than `one` does, at media
/// time `at_ns`, in milliseconds. Both heard the same noise.
#[allow(clippy::cast_precision_loss)]
pub fn apart(one: &Recording, other: &Recording, at_ns: i64) -> Option<f64> {
    const PIECE: usize = 2_000;
    const REACH: usize = 4_800;
    let sample_at = |recording: &Recording| {
        let mut before = 0;
        recording.packets.iter().find_map(|packet| {
            before += packet.frames as usize;
            (packet.time_ns > at_ns).then_some(before)
        })
    };
    let (start, near) = (sample_at(one)?, sample_at(other)?);
    let piece = one.samples.get(start..start + PIECE)?;
    let from = near.checked_sub(REACH)?;
    let around = other.samples.get(from..near + REACH + PIECE)?;
    let found = around.windows(PIECE).position(|window| {
        let error: f32 = window
            .iter()
            .zip(piece)
            .step_by(7)
            .map(|(a, b)| (a - b).abs())
            .sum();
        error < 1.0
    })?;
    Some((time_of(other, from + found) - time_of(one, start)) as f64 / 1e6)
}

/// Which server answers, for the report.
pub fn print_server(backend: &impl AudioDeviceBackend) {
    let server = pactl(&["info"]);
    let name = server
        .lines()
        .find(|line| line.starts_with("Server Name"))
        .unwrap_or("unknown server")
        .to_owned();
    println!("{} on {name}", backend.backend_id());
}
