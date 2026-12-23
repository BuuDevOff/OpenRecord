//! Long Instant Delay sessions (TASK.md 17.11b): 2, 8 and 24 hours at a
//! 20-minute delay through the real packet store, the ring file in a
//! temporary folder (sized and made as activation makes it, behind its
//! RAM window) and the delay controller behind the leak guard, with
//! hundreds of delay changes.
//!
//! Three sessions run on a simulated clock: the clock jumps from one
//! event to the next (a packet captured, a packet due, a command), so
//! hours of content take seconds. The stream is 29.97 fps video with a
//! keyframe every 2 s and 48 kHz AAC in frames of 1024 samples, so no
//! frame or audio time is a whole number of nanoseconds; each capture
//! time is computed from its index, never accumulated. Packets are small
//! (about 70 kbit/s with headers), so a day of content wraps the ring
//! about sixty times in under a gigabyte of writes.
//!
//! A fourth runs on one that wakes late now and then, as a loaded machine
//! does. `wall_clock_session` runs the same session in real time. It is
//! ignored by default; its length is `OPENRECORD_DELAY_SOAK_HOURS` hours
//! (2 when unset):
//!
//! ```text
//! OPENRECORD_DELAY_SOAK_HOURS=2 cargo test -p openrecord-storage --test delay_long_session -- --ignored --nocapture
//! ```
//!
//! Each session checks:
//!
//! - **nothing leaves early**: the leak guard refuses nothing, and the
//!   lane behind it checks again on its own that every packet of the
//!   delayed stream and of a Replay Loop left no earlier than the
//!   protection in force allowed;
//! - **no fault**: no gap, overrun, corrupt record or failed read of the
//!   delayed content in the whole session, every payload read back whole
//!   after many wraps. A Replay Loop is another reader: near the longest
//!   delay it plays the oldest moments the store holds, so a machine that
//!   wakes a second late finds them let go of. The loop then goes on from
//!   the oldest still held: viewers see moments they saw already jump,
//!   and nothing of the delayed stream is lost or early. These overruns
//!   are counted on their own, and none happens on the simulated clock;
//! - **no drift**: within a segment every delayed packet, video and
//!   audio, leaves the same lag after its capture, exactly on the
//!   simulated clock. In real time a machine that wakes late sends one
//!   packet late and the next on time, so the least lag of every ten
//!   seconds of stream is compared with that of the segment's first ten;
//!   the latest single packet is a figure of its own. Whenever the output is delayed its effective
//!   delay lies between the target and one GOP more, in the first hour
//!   as in the last;
//! - **no memory growth**: the bytes this test's thread holds (a counting
//!   allocator, per thread, so sessions that run at the same time are
//!   not mixed) are sampled every ten minutes from the first hour on and
//!   do not grow;
//! - **many ring wraps** and hundreds of delay changes.
//!
//! The figures are printed (`--nocapture` shows them).

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use openrecord_application::ports::encoding::{
    AudioCodec, EncodedPacket, PacketFraming, VideoCodec,
};
use openrecord_application::ports::muxing::{AudioTrackConfig, TrackConfig, VideoTrackConfig};
use openrecord_application::ports::packet_store::PacketMedium;
use openrecord_application::ports::volume_space::{SpaceThresholds, VolumeSpace};
use openrecord_application::services::delay_controller::guarded::GuardedLane;
use openrecord_application::services::delay_controller::store_source::{StorePacket, StoreSource};
use openrecord_application::services::delay_controller::{
    Content, ControllerSettings, DelayController, DelayEvent, DelayLane, DelayMailbox, LaneRefusal,
    Lowering, ProtectionChange, Segment, SourceFault, TargetCommand,
};
use openrecord_application::services::packet_store::{PacketStore, StoreSettings, StoreWriter};
use openrecord_application::stand_ins::InMemoryVolumeSpace;
use openrecord_domain::stream::delay::state::{OutputState, ProtectionState, StorageHealth};
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::{ColorSpace, FrameRate, Timestamp};
use openrecord_storage::delay_ring::{
    estimate, FsDelayRing, RingHealth, StreamRates, DEFAULT_BLOCK, DEFAULT_READ_BLOCKS,
};

// ---------------------------------------------------------------------
// Memory: the bytes each thread holds.

struct Counting;

thread_local! {
    static HELD: Cell<i64> = const { Cell::new(0) };
}

fn held_change(bytes: usize, grow: bool) {
    let bytes = i64::try_from(bytes).unwrap_or(i64::MAX);
    // During a thread's teardown the counter may be gone: nothing to
    // count then.
    let _ = HELD.try_with(|held| {
        held.set(if grow {
            held.get().saturating_add(bytes)
        } else {
            held.get().saturating_sub(bytes)
        });
    });
}

/// Bytes allocated by this thread and not freed by it.
fn held_bytes() -> i64 {
    HELD.with(Cell::get)
}

// SAFETY: every call forwards to the system allocator with the caller's
// arguments; counting touches only a thread-local integer.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        held_change(layout.size(), true);
        // SAFETY: the caller's contract is forwarded as is.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        held_change(layout.size(), true);
        // SAFETY: the caller's contract is forwarded as is.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        held_change(layout.size(), false);
        held_change(new_size, true);
        // SAFETY: the caller's contract is forwarded as is.
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        held_change(layout.size(), false);
        // SAFETY: the caller's contract is forwarded as is.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

// ---------------------------------------------------------------------
// The stream.

const SECOND: i64 = 1_000_000_000;
const MINUTE: i64 = 60 * SECOND;
const HOUR: i64 = 60 * MINUTE;
/// The media clock when the session starts.
const START: i64 = 10 * SECOND;
/// The session's delay: 20 minutes.
const DELAY_SECONDS: u32 = 1200;
/// Video frames per keyframe: 2.002 s at 29.97 fps.
const GOP: i64 = 60;
/// The longest GOP, in nanoseconds (rounded up).
const GOP_NS: i64 = 2_002_000_000;
/// [`GOP_NS`] as a duration.
const GOP_TIME: Duration = Duration::from_millis(2_002);
/// The largest video packet: a keyframe.
const KEYFRAME_BYTES: usize = 400;
const FRAME_BYTES: usize = 100;
const AUDIO_BYTES: usize = 20;

fn video_capture(index: i64) -> i64 {
    // 1001/30000 s a frame, rounded down to the nanosecond.
    START + i64::try_from(i128::from(index) * 1_001 * 1_000_000_000 / 30_000).unwrap()
}

fn audio_capture(index: i64) -> i64 {
    // 1024/48000 s a frame, rounded down to the nanosecond.
    START + i64::try_from(i128::from(index) * 1_024 * 1_000_000_000 / 48_000).unwrap()
}

fn tracks() -> Vec<TrackConfig> {
    vec![
        TrackConfig::Video(VideoTrackConfig {
            codec: VideoCodec::H264,
            width: 16,
            height: 16,
            frame_rate: FrameRate {
                num: 30_000,
                den: 1_001,
            },
            timescale: 30_000,
            codec_config: Some(vec![1, 0x64, 0, 0x1f].into()),
            color_space: ColorSpace::BT709_SDR,
        }),
        TrackConfig::Audio(AudioTrackConfig {
            codec: AudioCodec::Aac,
            sample_rate: 48_000,
            channels: 2,
            timescale: 48_000,
            codec_config: Some(vec![0x11, 0x90].into()),
            priming_samples: 0,
            frame_samples: 1024,
            name: "Program".into(),
            language: *b"und",
            default: true,
            avg_bitrate: 160_000,
            max_bitrate: 160_000,
        }),
    ]
}

/// Byte `at` of the payload of packet `index` of a track: the bytes name
/// both.
fn payload_byte(index: i64, video: bool, at: usize) -> u8 {
    index.to_le_bytes()[at % 8]
        ^ u8::from(video).wrapping_mul(0x5a)
        ^ u8::try_from(at % 251).unwrap()
}

/// The payload of packet `index` of a track, `size` long.
fn payload(index: i64, video: bool, size: usize) -> Vec<u8> {
    (0..size).map(|at| payload_byte(index, video, at)).collect()
}

/// Whether `data` is the payload of packet `index` of a track.
fn is_payload(data: &[u8], index: i64, video: bool, size: usize) -> bool {
    data.len() == size
        && data
            .iter()
            .enumerate()
            .all(|(at, byte)| *byte == payload_byte(index, video, at))
}

fn video_size(index: i64) -> usize {
    if index % GOP == 0 {
        KEYFRAME_BYTES
    } else {
        FRAME_BYTES
    }
}

fn video_packet(index: i64) -> EncodedPacket {
    let at = Timestamp::new(index * 1_001, 30_000);
    EncodedPacket {
        video_codec: Some(VideoCodec::H264),
        framing: PacketFraming::LengthPrefixed4,
        data: payload(index, true, video_size(index)).into(),
        pts: at,
        dts: at,
        is_keyframe: index % GOP == 0,
    }
}

fn audio_packet(index: i64) -> EncodedPacket {
    let at = Timestamp::new(index * 1_024, 48_000);
    EncodedPacket {
        video_codec: None,
        framing: PacketFraming::Raw,
        data: payload(index, false, AUDIO_BYTES).into(),
        pts: at,
        dts: at,
        is_keyframe: false,
    }
}

/// The synthetic encoder: appends every packet captured by `now`, in
/// capture order.
struct Encoder {
    writer: StoreWriter,
    video: i64,
    audio: i64,
}

impl Encoder {
    fn next_capture(&self) -> i64 {
        video_capture(self.video).min(audio_capture(self.audio))
    }

    /// Append what was captured at or before `now`; whether anything was.
    fn until(&mut self, now: i64) -> bool {
        let mut wrote = false;
        loop {
            let (video, audio) = (video_capture(self.video), audio_capture(self.audio));
            if video.min(audio) > now {
                return wrote;
            }
            if video <= audio {
                let packet = video_packet(self.video);
                self.writer
                    .append(0, &packet, Timestamp::from_nanos(video))
                    .unwrap();
                self.video += 1;
            } else {
                let packet = audio_packet(self.audio);
                self.writer
                    .append(1, &packet, Timestamp::from_nanos(audio))
                    .unwrap();
                self.audio += 1;
            }
            wrote = true;
        }
    }
}

// ---------------------------------------------------------------------
// The destination behind the leak guard: it checks and measures, and
// keeps nothing per packet.

/// The stream time whose least lag is one reading of the drift.
const DRIFT_WINDOW: i64 = 10 * SECOND;

#[derive(Debug, Default)]
struct Probe {
    /// The protection in force: boundary and delay, in nanoseconds.
    protection: Option<(i64, i64)>,
    /// The kind of the current segment.
    segment: Option<Segment>,
    /// Lags (`now - capture`) of the current delayed segment.
    lag_min: i64,
    lag_max: i64,
    /// The largest spread of lags within one delayed segment: the packet
    /// that left the latest.
    spread: i64,
    /// The current window of the segment: the capture it began at, and
    /// its least lag.
    window: Option<(i64, i64)>,
    /// The least lag of the segment's first window.
    settled: Option<i64>,
    /// The largest distance of a window's least lag from the first one's.
    drift: i64,
    delayed: u64,
    replayed: u64,
    slate_steps: u64,
    suspends: u64,
    splices: u64,
    /// Packets that left before the protection allowed, by this lane's
    /// own count.
    early: u64,
    /// Payloads that did not read back as written.
    damaged: u64,
}

impl Probe {
    fn close_segment(&mut self) {
        if self.segment == Some(Segment::Delayed) && self.lag_max >= self.lag_min {
            self.spread = self.spread.max(self.lag_max - self.lag_min);
        }
        self.lag_min = i64::MAX;
        self.lag_max = i64::MIN;
        // A window the segment's end cut short may hold only late packets.
        self.window = None;
        self.settled = None;
    }

    /// Count the lag of a delayed packet in its window.
    fn follow(&mut self, capture_ns: i64, lag: i64) {
        match &mut self.window {
            Some((from, least)) if capture_ns - *from < DRIFT_WINDOW => {
                *least = (*least).min(lag);
            }
            window => {
                if let Some((_, least)) = window.replace((capture_ns, lag)) {
                    let settled = *self.settled.get_or_insert(least);
                    self.drift = self.drift.max((least - settled).abs());
                }
            }
        }
    }
}

impl DelayLane<StorePacket> for Probe {
    fn protect(&mut self, change: ProtectionChange) {
        let seconds = |delay: StreamDelay| i64::from(delay.seconds()) * SECOND;
        self.protection = match change {
            ProtectionChange::Activate { boundary_ns, delay } => {
                Some((boundary_ns, seconds(delay)))
            }
            ProtectionChange::Raise(delay) | ProtectionChange::Lower(delay) => {
                if delay.is_off() {
                    None
                } else {
                    self.protection
                        .map(|(boundary, _)| (boundary, seconds(delay)))
                }
            }
        };
    }

    fn splice(&mut self, segment: Segment) {
        self.close_segment();
        self.segment = Some(segment);
        self.splices += 1;
    }

    fn send(
        &mut self,
        packet: StorePacket,
        content: Content,
        capture_ns: i64,
        now_ns: i64,
    ) -> Result<(), (StorePacket, LaneRefusal)> {
        if let Some((boundary, delay)) = self.protection {
            if capture_ns >= boundary && capture_ns + delay > now_ns {
                self.early += 1;
            }
        }
        let video = packet.packet.video_codec.is_some();
        let index = if video {
            packet.packet.dts.ticks / 1_001
        } else {
            packet.packet.dts.ticks / 1_024
        };
        let capture = if video {
            video_capture(index)
        } else {
            audio_capture(index)
        };
        let size = if video {
            video_size(index)
        } else {
            AUDIO_BYTES
        };
        if capture != capture_ns
            || packet.track != usize::from(!video)
            || !is_payload(&packet.packet.data, index, video, size)
        {
            self.damaged += 1;
        }
        match content {
            Content::Delayed => {
                self.delayed += 1;
                let lag = now_ns - capture_ns;
                self.lag_min = self.lag_min.min(lag);
                self.lag_max = self.lag_max.max(lag);
                self.follow(capture_ns, lag);
            }
            Content::Replay => self.replayed += 1,
        }
        Ok(())
    }

    fn slate_ready(&self) -> bool {
        true
    }

    fn slate(&mut self, _until_ns: i64) {
        self.slate_steps += 1;
    }

    fn suspend(&mut self) {
        self.suspends += 1;
    }

    fn end(&mut self) {}
}

// ---------------------------------------------------------------------
// Clocks.

trait Clock {
    fn now(&self) -> i64;
    /// Go on at `at` (never before the current time).
    fn wait_until(&mut self, at: i64);
}

/// Jumps to each event.
struct Simulated(i64);

impl Clock for Simulated {
    fn now(&self) -> i64 {
        self.0
    }

    fn wait_until(&mut self, at: i64) {
        self.0 = self.0.max(at);
    }
}

/// Simulated time on a machine that wakes late: by up to 20 ms, and one
/// time in 500 by up to a second and a half.
struct Late {
    now: i64,
    generator: Rng,
}

impl Clock for Late {
    fn now(&self) -> i64 {
        self.now
    }

    fn wait_until(&mut self, at: i64) {
        let most = if self.generator.below(500) == 0 {
            1_500
        } else {
            20
        };
        let late = i64::try_from(self.generator.below(most)).unwrap() * SECOND / 1_000;
        self.now = self.now.max(at + late);
    }
}

/// Real time, from `START` when the session begins.
struct Wall(Instant);

impl Clock for Wall {
    fn now(&self) -> i64 {
        START + i64::try_from(self.0.elapsed().as_nanos()).unwrap_or(i64::MAX)
    }

    fn wait_until(&mut self, at: i64) {
        let left = at - self.now();
        if left > 0 {
            std::thread::sleep(Duration::from_nanos(u64::try_from(left).unwrap_or(0)));
        }
    }
}

// ---------------------------------------------------------------------
// The session.

/// A folder under the system temporary folder, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "openrecord-storage-delay-long-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn is_empty(&self) -> bool {
        std::fs::read_dir(&self.0).unwrap().next().is_none()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A small deterministic generator (xorshift64*).
struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: u64) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) % bound.max(1)
    }
}

/// What a session measured.
#[derive(Debug, Default)]
struct Report {
    packets: u64,
    delayed: u64,
    replayed: u64,
    changes: u32,
    skips: u32,
    gradual: u32,
    raises: u32,
    wraps: u64,
    ring_blocks: u32,
    blocks_read: u64,
    /// Bytes held by this thread at the first sample (one hour in) and
    /// the largest and last after it.
    memory_first: i64,
    memory_max: i64,
    memory_last: i64,
    ring_memory: u64,
    /// The largest change of the least lag within one delayed segment.
    drift: Duration,
    /// How much later than the others the latest packet of a delayed
    /// segment left.
    latest: Duration,
    /// Effective delay above the target while delayed: smallest and
    /// largest, over the first hour and the last.
    over_first: (Duration, Duration),
    over_last: (Duration, Duration),
    delayed_checks: u64,
    faults: u64,
    violations: u64,
    early: u64,
    damaged: u64,
    /// Reads of a Replay Loop that found their moments let go of. One of
    /// the delayed content is a fault.
    replay_overruns: u64,
    store_short_bytes: u64,
    elapsed: Duration,
}

fn widen(range: &mut Option<(i64, i64)>, value: i64) {
    *range = Some(match *range {
        Some((low, high)) => (low.min(value), high.max(value)),
        None => (value, value),
    });
}

fn as_duration(ns: i64) -> Duration {
    Duration::from_nanos(u64::try_from(ns).unwrap_or(0))
}

/// The delay of command `count` around 20 minutes, `max_below` seconds
/// at most below it, and a deeper drop every 48th.
fn next_target(generator: &mut Rng, count: u32, max_below: u64) -> u32 {
    if count % 48 == 47 {
        return 900;
    }
    DELAY_SECONDS - u32::try_from(generator.below(max_below + 1)).unwrap()
}

/// The ring file of a 20-minute delay of this stream, made as activation
/// makes it, in `folder`.
fn activate(folder: &TempDir) -> (Box<dyn PacketMedium>, RingHealth, u32) {
    let rates = StreamRates {
        video_bits_per_second: 32_000,
        audio_bits_per_second: 8_000,
        buffer_bits: 32_000,
        packets_per_second: 77,
        gop: GOP_TIME,
    };
    let estimate = estimate(
        &rates,
        StreamDelay::from_seconds(DELAY_SECONDS).unwrap(),
        StoreSettings::DEFAULT_GOP_MARGIN,
        DEFAULT_BLOCK,
        DEFAULT_READ_BLOCKS,
        256 * 1024,
    )
    .unwrap();
    let space = InMemoryVolumeSpace::new(Ok(VolumeSpace {
        available: 1 << 40,
        total: 1 << 41,
    }));
    let active = FsDelayRing::default()
        .activate(&folder.0, &estimate, &space, SpaceThresholds::DEFAULT, 0)
        .unwrap();
    (active.medium, active.health, estimate.layout.blocks())
}

/// A session under way.
struct Session {
    ctl: DelayController<StoreSource, GuardedLane<Probe>>,
    mailbox: DelayMailbox,
    store: PacketStore,
    encoder: Encoder,
    health: RingHealth,
    end: i64,
    interval: i64,
    max_below: u64,
    generator: Rng,
    target: u32,
    next_change: i64,
    next_sample: i64,
    wake: Option<i64>,
    sampled: bool,
    first_hour: Option<(i64, i64)>,
    last_hour: Option<(i64, i64)>,
    /// Overruns of the delayed content.
    lost: u64,
    report: Report,
}

impl Session {
    /// A session of `hours` from `now`, its ring in `folder`.
    fn new(folder: &TempDir, hours: u32, now: i64) -> Self {
        let (medium, health, blocks) = activate(folder);
        let (store, mut writer) = PacketStore::new(medium, StoreSettings::default());
        writer.begin_epoch(tracks()).unwrap();
        let mailbox = DelayMailbox::new(false);
        let mut ctl = DelayController::new(
            StoreSource::new(store.clone()),
            GuardedLane::new(Probe::default()),
            mailbox.clone(),
            ControllerSettings::default(),
        )
        .unwrap();
        let delay = StreamDelay::from_seconds(DELAY_SECONDS).unwrap();
        mailbox.post_target(TargetCommand::to(delay)).unwrap();
        ctl.tick(now);
        ctl.went_live(now);
        let end = START + i64::from(hours) * HOUR;
        // About 240 changes, whatever the length, once the delay is built.
        let first_change = START + i64::from(DELAY_SECONDS) * SECOND + MINUTE;
        let interval = ((end - first_change) / 240).max(15 * SECOND);
        Self {
            ctl,
            mailbox,
            store,
            encoder: Encoder {
                writer,
                video: 0,
                audio: 0,
            },
            health,
            end,
            interval,
            max_below: u64::try_from(interval / SECOND / 2).unwrap().min(60),
            generator: Rng(0x0dd_ba11 ^ u64::from(hours)),
            target: DELAY_SECONDS,
            next_change: first_change,
            next_sample: START + HOUR,
            wake: Some(now),
            sampled: false,
            first_hour: None,
            last_hour: None,
            lost: 0,
            report: Report {
                ring_blocks: blocks,
                ..Report::default()
            },
        }
    }

    /// Post the next delay change; whether the target changed.
    fn change(&mut self) -> bool {
        let count = self.report.changes;
        let to = next_target(&mut self.generator, count, self.max_below);
        self.next_change += self.interval;
        if to == self.target {
            return false;
        }
        let below = self.target.saturating_sub(to);
        // A gradual decrease only when it ends well before the next.
        let short = i64::from(below) * 9 * SECOND <= self.interval / 2;
        let lowering = if below > 0 && short && count.is_multiple_of(2) {
            self.report.gradual += 1;
            Lowering::Gradual
        } else {
            if below > 0 {
                self.report.skips += 1;
            } else {
                self.report.raises += 1;
            }
            Lowering::Skip
        };
        let command = TargetCommand::to(StreamDelay::from_seconds(to).unwrap())
            .by(lowering)
            .confirmed();
        self.mailbox.post_target(command).unwrap();
        self.target = to;
        self.report.changes += 1;
        true
    }

    /// Tick the controller at `now` and check what it reports.
    fn tick(&mut self, now: i64) {
        self.wake = self.ctl.tick(now);
        for event in self.ctl.events() {
            match event {
                DelayEvent::Fault(fault) => {
                    self.report.faults += 1;
                    self.lost += u64::from(matches!(fault, SourceFault::Overrun(_)));
                }
                DelayEvent::Violation { .. } => self.report.violations += 1,
                _ => {}
            }
        }
        let status = self.ctl.status(now);
        assert_ne!(status.state.output, OutputState::Failed);
        assert_ne!(status.state.protection, ProtectionState::Violated);
        if status.state.output != OutputState::Delayed {
            return;
        }
        let effective = status.effective.expect("a delayed output has a lag");
        let over = i64::try_from(effective.as_nanos()).unwrap()
            - i64::from(status.target.seconds()) * SECOND;
        assert!(
            (0..=GOP_NS).contains(&over),
            "effective delay {effective:?} for a target of {:?}",
            status.target
        );
        self.report.delayed_checks += 1;
        if now < START + HOUR {
            widen(&mut self.first_hour, over);
        }
        if now >= self.end - HOUR {
            widen(&mut self.last_hour, over);
        }
    }

    /// Note the bytes this thread holds.
    fn sample(&mut self) {
        let held = held_bytes();
        if !self.sampled {
            self.sampled = true;
            self.report.memory_first = held;
            self.report.memory_max = held;
        }
        self.report.memory_max = self.report.memory_max.max(held);
        self.report.memory_last = held;
        self.next_sample += 10 * MINUTE;
    }

    /// Do what is due at `now`; the time of the next event.
    fn step(&mut self, now: i64) -> i64 {
        let wrote = self.encoder.until(now);
        let posted = now >= self.next_change && self.change();
        // The controller is woken when it asked, by a command, and by new
        // data when it waits for nothing else.
        if self.wake.is_some_and(|at| at <= now) || (self.wake.is_none() && wrote) || posted {
            self.tick(now);
        }
        if now >= self.next_sample {
            self.sample();
        }
        [
            self.encoder.next_capture(),
            self.next_change,
            self.next_sample,
            self.wake.unwrap_or(i64::MAX),
            self.end,
        ]
        .into_iter()
        .min()
        .unwrap()
    }

    /// The report, once the session is over.
    fn finish(mut self) -> Report {
        let probe = self.ctl.lane().inner();
        let mut last = Probe {
            segment: probe.segment,
            lag_min: probe.lag_min,
            lag_max: probe.lag_max,
            ..Probe::default()
        };
        last.close_segment();
        let ring = self.health.report();
        let stats = self.store.stats();
        let to_durations = |range: Option<(i64, i64)>| {
            range.map_or((Duration::ZERO, Duration::ZERO), |(low, high)| {
                (as_duration(low), as_duration(high))
            })
        };
        let report = &mut self.report;
        report.packets = stats.packets;
        report.delayed = probe.delayed;
        report.replayed = probe.replayed;
        report.early = probe.early;
        report.damaged = probe.damaged;
        report.drift = as_duration(probe.drift);
        report.latest = as_duration(probe.spread.max(last.spread));
        report.wraps = ring.blocks_written / u64::from(report.ring_blocks);
        report.blocks_read = ring.blocks_read;
        report.ring_memory = ring.memory;
        report.replay_overruns = stats.overruns.saturating_sub(self.lost);
        report.store_short_bytes = stats.short_bytes;
        report.over_first = to_durations(self.first_hour);
        report.over_last = to_durations(self.last_hour);
        assert_eq!(self.ctl.state().storage, StorageHealth::Healthy);
        self.report
    }
}

/// Run a session of `hours` on `clock`; its ring file goes in a folder
/// named after `name`.
fn session(clock: &mut dyn Clock, hours: u32, name: &str) -> Report {
    let wall = Instant::now();
    let folder = TempDir::new(name);
    let mut session = Session::new(&folder, hours, clock.now());
    let mut spins = 0_u32;
    let mut last_now = i64::MIN;
    loop {
        let now = clock.now();
        if now >= session.end {
            break;
        }
        spins = if now == last_now { spins + 1 } else { 0 };
        assert!(spins < 64, "the controller asked again and again at {now}");
        last_now = now;
        let next = session.step(now);
        clock.wait_until(next);
    }
    let mut report = session.finish();
    // The store's last handle went with the session: the ring file too.
    assert!(folder.is_empty(), "the ring file outlived its store");
    report.elapsed = wall.elapsed();
    println!("{name}: {report:#?}");
    report
}

/// The checks every session must pass.
fn check(report: &Report, exact: bool) {
    assert_eq!(report.violations, 0, "the leak guard refused a packet");
    assert_eq!(report.early, 0, "a packet left before its delay");
    assert_eq!(report.damaged, 0, "a payload did not read back whole");
    assert_eq!(report.faults, 0, "the session met a fault");
    if exact {
        assert_eq!(report.replay_overruns, 0, "a replay lost its moments");
    }
    assert_eq!(report.store_short_bytes, 0, "the ring was too small");
    assert!(report.changes >= 200, "{} delay changes", report.changes);
    assert!(report.skips > 0 && report.gradual > 0 && report.raises > 0);
    assert!(report.delayed_checks > 0);
    // Every delayed packet of a segment leaves the same lag after its
    // capture: exactly on the simulated clock. In real time the least lag
    // stays put, and a single packet is as late as the machine woke.
    let (drift, latest) = if exact {
        (Duration::ZERO, Duration::ZERO)
    } else {
        (Duration::from_millis(100), Duration::from_secs(2))
    };
    assert!(report.drift <= drift, "drift {:?}", report.drift);
    assert!(report.latest <= latest, "{:?} late", report.latest);
    // No growth after the first hour: what varies is a few buffers'
    // capacity, never per packet or per hour.
    let growth = report.memory_max - report.memory_first;
    assert!(growth <= 64 * 1024, "memory grew by {growth} bytes");
}

#[test]
fn a_late_packet_is_no_drift_and_a_slow_slide_is() {
    let minute_of = |lag: &dyn Fn(i64) -> i64| {
        let mut probe = Probe::default();
        probe.splice(Segment::Delayed);
        for tick in 0..3_600 {
            let capture = tick * SECOND / 60;
            probe.follow(capture, lag(tick));
        }
        probe.drift
    };
    // One packet in fifty leaves 600 ms late.
    let jitter = |tick: i64| 90 * SECOND + if tick % 50 == 0 { SECOND * 3 / 5 } else { 0 };
    assert_eq!(minute_of(&jitter), 0);
    // The lag slides by 1 ms a second: 40 ms from the first window to the
    // last whole one.
    let slide = |tick: i64| 90 * SECOND + tick * SECOND / 60_000;
    assert_eq!(minute_of(&slide) / (SECOND / 1_000), 40);
}

#[test]
fn two_hours_at_twenty_minutes_on_a_simulated_clock() {
    let report = session(&mut Simulated(START), 2, "2h");
    check(&report, true);
    assert!(
        report.wraps >= 5,
        "{} wraps of {} blocks",
        report.wraps,
        report.ring_blocks
    );
}

#[test]
fn eight_hours_at_twenty_minutes_on_a_simulated_clock() {
    let report = session(&mut Simulated(START), 8, "8h");
    check(&report, true);
    assert!(
        report.wraps >= 20,
        "{} wraps of {} blocks",
        report.wraps,
        report.ring_blocks
    );
}

#[test]
fn a_day_at_twenty_minutes_on_a_simulated_clock() {
    let report = session(&mut Simulated(START), 24, "24h");
    check(&report, true);
    assert!(
        report.wraps >= 60,
        "{} wraps of {} blocks",
        report.wraps,
        report.ring_blocks
    );
    // The effective delay in the last hour is what it was in the first.
    assert!(report.over_last.1 <= GOP_TIME);
}

#[test]
fn two_hours_on_a_machine_that_wakes_late_lose_nothing_of_the_stream() {
    let mut clock = Late {
        now: START,
        generator: Rng(0x1a7e),
    };
    let report = session(&mut clock, 2, "late");
    check(&report, false);
    // The case this clock is for: a replay whose moments were let go of
    // costs the delayed stream nothing, as just checked.
    assert!(report.replay_overruns > 0, "no replay was overrun");
}

/// The session in real time; see the module documentation for its
/// command.
#[test]
#[ignore = "runs for hours of real time; see the module documentation"]
fn wall_clock_session() {
    let hours = std::env::var("OPENRECORD_DELAY_SOAK_HOURS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(2);
    let report = session(&mut Wall(Instant::now()), hours, "wall");
    check(&report, false);
}
