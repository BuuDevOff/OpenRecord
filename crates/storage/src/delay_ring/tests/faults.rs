//! Faults injected along the whole delay path (`TASK.md` 17.6d): a ring
//! file over a disk that fails on demand, the packet store fed through
//! its real hand-off, the delay controller behind the leak guard, and a
//! second destination fed by a cursor. Each case proves the fail-closed
//! order of 17.6b, and that nothing leaks:
//!
//! 1. the delayed data plays while it is valid: what was stored before
//!    the fault still goes out, at its delay;
//! 2. then a flashback (a Replay Loop of content already broadcast) when
//!    the settings allow one and the store can give one;
//! 3. else the emergency slate when it is ready;
//! 4. else the destination is suspended and the output fails.
//!
//! Never a return to live: no output change to live, no packet before
//! its capture time plus the delay (the leak guard refuses none, and both
//! lanes check again on their own), no damaged payload.
//!
//! Faults: a full hand-off, a full disk, a removed disk, slow reads,
//! reads slower than the stream, a corrupt block, a store writer that
//! stops or crashes, a memory cap the delay does not fit, a profile
//! change and a reconnect with no stored keyframe. The clock is
//! simulated; the store's writer runs on the test's thread, except in
//! the crash case, where the packet store hook's own writer thread dies.

use std::cell::RefCell;
use std::fs::{File, OpenOptions};
use std::io;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use openrecord_application::ports::encoding::{
    AudioCodec, EncodedPacket, PacketFraming, VideoCodec,
};
use openrecord_application::ports::muxing::{AudioTrackConfig, TrackConfig, VideoTrackConfig};
use openrecord_application::ports::packet_store::{MediumError, PacketMedium, PacketMediumSource};
use openrecord_application::ports::streaming::StreamPacket;
use openrecord_application::services::delay_controller::guarded::GuardedLane;
use openrecord_application::services::delay_controller::store_source::{StorePacket, StoreSource};
use openrecord_application::services::delay_controller::{
    Content, ControllerSettings, DelayController, DelayEvent, DelayLane, DelayMailbox, Filler,
    LaneRefusal, ProtectionChange, Segment, SourceFault, TargetCommand,
};
use openrecord_application::services::delay_timeline::feed::{CursorFeed, FedLane, FeedState};
use openrecord_application::services::delay_timeline::{TimelineLayout, TrackTiming};
use openrecord_application::services::packet_store::hand_off::{
    hand_off, HandOffSettings, StoreFeed, StoreIntake,
};
use openrecord_application::services::packet_store::hook::{
    Holder, HookSettings, StoreHook, StoreTap,
};
use openrecord_application::services::packet_store::{
    Epoch, MemoryMedium, PacketStore, StoreSettings, StoreWriter,
};
use openrecord_domain::stream::delay::state::{OutputState, ProtectionState, StorageHealth};
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::{ColorSpace, FrameRate, MediaClock, Timestamp};

use super::super::io::BlockIo;
use super::super::{RingFile, RingHealth, RingLayout, BLOCK_HEADER};
use super::{damage, Faults, TestDisk};
use crate::test_support::TempDir;

const MS: i64 = 1_000_000;
const S: i64 = 1_000 * MS;
/// The media clock when the stream goes live.
const START: i64 = 5 * S;
/// One video frame at 30 fps, rounded down.
const FRAME: i64 = 33_333_333;
/// Frames per keyframe: one a second.
const GOP: i64 = 30;
/// The delay of every destination.
const DELAY: u32 = 10;
const DELAY_NS: i64 = DELAY as i64 * S;
/// How far the clock moves between two calls.
const STEP: i64 = 10 * MS;
/// Blocks of the ring: 8 KiB, about half a second of this stream each.
const BLOCK: u32 = 8192;
const BLOCKS: u32 = 64;

fn video_at(index: i64) -> i64 {
    START + index * FRAME
}

fn audio_at(index: i64) -> i64 {
    START + i64::try_from(i128::from(index) * 1_024 * 1_000_000_000 / 48_000).unwrap()
}

fn video_size(index: i64) -> usize {
    if index % GOP == 0 {
        1_200
    } else {
        300
    }
}

const AUDIO_SIZE: usize = 40;

fn byte(index: i64, video: bool, at: usize) -> u8 {
    index.to_le_bytes()[at % 8]
        ^ u8::from(video).wrapping_mul(0x5a)
        ^ u8::try_from(at % 251).unwrap()
}

/// The payload of packet `index` of a track: its bytes name both.
fn payload(index: i64, video: bool) -> Vec<u8> {
    let size = if video { video_size(index) } else { AUDIO_SIZE };
    (0..size).map(|at| byte(index, video, at)).collect()
}

/// The packet a payload names, if it is whole.
fn named(data: &[u8], video: bool) -> Option<i64> {
    let mut seed = [0_u8; 8];
    for (at, slot) in seed.iter_mut().enumerate() {
        *slot = data.get(at)? ^ byte(0, video, at);
    }
    let index = i64::from_le_bytes(seed);
    (data == payload(index, video)).then_some(index)
}

fn tracks(width: u32) -> Vec<TrackConfig> {
    vec![
        TrackConfig::Video(VideoTrackConfig {
            codec: VideoCodec::H264,
            width,
            height: 16,
            frame_rate: FrameRate::FPS_30,
            timescale: 90_000,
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

fn video_packet(index: i64) -> EncodedPacket {
    let at = Timestamp::new(index * 3_000, 90_000);
    EncodedPacket {
        video_codec: Some(VideoCodec::H264),
        framing: PacketFraming::LengthPrefixed4,
        data: payload(index, true).into(),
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
        data: payload(index, false).into(),
        pts: at,
        dts: at,
        is_keyframe: false,
    }
}

/// Whether a packet captured at `capture` may leave at `at` under the
/// protection `(boundary, delay)`.
fn allowed(protection: Option<(i64, i64)>, capture: i64, at: i64) -> bool {
    protection.is_none_or(|(boundary, delay)| capture < boundary || capture + delay <= at)
}

// ---------------------------------------------------------------------
// The two destinations.

/// One packet a destination got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Sent {
    /// When it left: the clock, which a slow read may have moved past
    /// the controller's `now`.
    at: i64,
    content: Content,
    capture: i64,
}

/// The controller's destination, behind the leak guard: it keeps what it
/// got and checks it on its own.
#[derive(Debug)]
struct Lane {
    clock: Arc<AtomicI64>,
    slate_ready: bool,
    protection: Option<(i64, i64)>,
    sent: Vec<Sent>,
    splices: Vec<(i64, Segment)>,
    slate_steps: u64,
    suspends: u64,
    early: u64,
    damaged: u64,
}

impl Lane {
    fn new(clock: Arc<AtomicI64>, slate_ready: bool) -> Self {
        Self {
            clock,
            slate_ready,
            protection: None,
            sent: Vec::new(),
            splices: Vec::new(),
            slate_steps: 0,
            suspends: 0,
            early: 0,
            damaged: 0,
        }
    }

    fn time(&self, now_ns: i64) -> i64 {
        self.clock.load(Ordering::SeqCst).max(now_ns)
    }
}

impl DelayLane<StorePacket> for Lane {
    fn protect(&mut self, change: ProtectionChange) {
        let ns = |delay: StreamDelay| i64::from(delay.seconds()) * S;
        self.protection = match change {
            ProtectionChange::Activate { boundary_ns, delay } => Some((boundary_ns, ns(delay))),
            ProtectionChange::Raise(delay) | ProtectionChange::Lower(delay) => {
                (!delay.is_off()).then(|| (self.protection.map_or(0, |(b, _)| b), ns(delay)))
            }
        };
    }

    fn splice(&mut self, segment: Segment) {
        let at = self.time(0);
        self.splices.push((at, segment));
    }

    fn send(
        &mut self,
        packet: StorePacket,
        content: Content,
        capture_ns: i64,
        now_ns: i64,
    ) -> Result<(), (StorePacket, LaneRefusal)> {
        let at = self.time(now_ns);
        if !allowed(self.protection, capture_ns, at) {
            self.early += 1;
        }
        let video = packet.packet.video_codec.is_some();
        if named(&packet.packet.data, video).is_none() {
            self.damaged += 1;
        }
        self.sent.push(Sent {
            at,
            content,
            capture: capture_ns,
        });
        Ok(())
    }

    fn slate_ready(&self) -> bool {
        self.slate_ready
    }

    fn slate(&mut self, _until_ns: i64) {
        self.slate_steps += 1;
    }

    fn suspend(&mut self) {
        self.suspends += 1;
    }

    fn end(&mut self) {}
}

/// The second destination, fed by a cursor at the same delay.
#[derive(Debug)]
struct FeedLane {
    clock: Arc<AtomicI64>,
    /// When each packet left and the capture time its payload names.
    pushed: RefCell<Vec<(i64, i64)>>,
    damaged: RefCell<u64>,
}

impl FedLane for FeedLane {
    fn push(&self, packet: StreamPacket) {
        let video = packet.packet.video_codec.is_some();
        let at = self.clock.load(Ordering::SeqCst);
        match named(&packet.packet.data, video) {
            Some(index) => {
                let capture = if video {
                    video_at(index)
                } else {
                    audio_at(index)
                };
                self.pushed.borrow_mut().push((at, capture));
            }
            None => *self.damaged.borrow_mut() += 1,
        }
    }

    fn wants_seek(&self) -> bool {
        false
    }
}

// ---------------------------------------------------------------------
// The disk.

/// A [`TestDisk`] whose block reads take `read_ns` of the simulated
/// clock each: a slow disk.
struct SlowDisk {
    disk: TestDisk,
    clock: Arc<AtomicI64>,
    read_ns: Arc<AtomicI64>,
}

impl BlockIo for SlowDisk {
    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.clock
            .fetch_add(self.read_ns.load(Ordering::SeqCst), Ordering::SeqCst);
        self.disk.read_exact_at(offset, buf)
    }

    fn write_all_at(&self, offset: u64, buf: &[u8]) -> io::Result<()> {
        self.disk.write_all_at(offset, buf)
    }
}

/// A ring of [`BLOCKS`] blocks of [`BLOCK`] bytes in `dir`, over a disk
/// that fails as its faults say and reads as slowly as `read_ns` says.
fn ring(
    dir: &TempDir,
    read_blocks: usize,
    clock: &Arc<AtomicI64>,
    read_ns: &Arc<AtomicI64>,
) -> (RingFile, Arc<File>, Arc<Faults>) {
    let layout = RingLayout::new(BLOCK, BLOCKS).unwrap();
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(dir.path().join("ring.bin"))
        .unwrap();
    file.set_len(layout.file_bytes()).unwrap();
    let file = Arc::new(file);
    let faults = Arc::new(Faults::default());
    let disk = SlowDisk {
        disk: TestDisk {
            file: Arc::clone(&file),
            faults: Arc::clone(&faults),
        },
        clock: Arc::clone(clock),
        read_ns: Arc::clone(read_ns),
    };
    let ring = RingFile::with_io(Box::new(disk), layout, read_blocks, 7, None);
    (ring, file, faults)
}

// ---------------------------------------------------------------------
// The rig.

/// What a rig stores in.
#[derive(Debug, Clone, Copy)]
enum Medium {
    /// The ring file, with this many blocks of read cache.
    Ring(usize),
    /// Memory of this many bytes: the RAM-only mode, whose medium is its
    /// memory cap.
    Memory(u64),
}

/// How the destination may fall back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Allowed {
    /// A Replay Loop, then the slate.
    Flashback,
    /// No flashback; the slate is ready.
    Slate,
    /// Neither: the destination is suspended.
    Nothing,
}

impl Allowed {
    const ALL: [Self; 3] = [Self::Flashback, Self::Slate, Self::Nothing];

    fn settings(self) -> ControllerSettings {
        match self {
            Self::Flashback => ControllerSettings::default(),
            // A Replay Loop must be an hour long: none qualifies.
            Self::Slate | Self::Nothing => ControllerSettings {
                min_replay: Duration::from_secs(3_600),
                ..ControllerSettings::default()
            },
        }
    }
}

/// A store over a faulty disk, its writer behind the real hand-off, the
/// controller of one destination and a second destination fed by a
/// cursor, on a simulated clock.
struct Rig {
    _dir: TempDir,
    clock: Arc<AtomicI64>,
    read_ns: Arc<AtomicI64>,
    disk: Option<(Arc<File>, Arc<Faults>, RingHealth)>,
    store: PacketStore,
    input: StoreFeed,
    intake: StoreIntake,
    writer: StoreWriter,
    /// The fan-out offers packets.
    encoding: bool,
    /// The writer takes them.
    pumping: bool,
    video: i64,
    audio: i64,
    ctl: DelayController<StoreSource, GuardedLane<Lane>>,
    mailbox: DelayMailbox,
    feed: CursorFeed<FeedLane>,
    feed_errors: u64,
    events: Vec<DelayEvent>,
}

impl Rig {
    fn new(medium: Medium, allowed: Allowed, hand_off_settings: HandOffSettings) -> Self {
        let dir = TempDir::new("delay-faults");
        let clock = Arc::new(AtomicI64::new(START));
        let read_ns = Arc::new(AtomicI64::new(0));
        let (medium, disk): (Box<dyn PacketMedium>, _) = match medium {
            Medium::Ring(read_blocks) => {
                let (ring, file, faults) = ring(&dir, read_blocks, &clock, &read_ns);
                let health = ring.health();
                (Box::new(ring), Some((file, faults, health)))
            }
            Medium::Memory(capacity) => (Box::new(MemoryMedium::new(capacity)), None),
        };
        let (store, mut writer) = PacketStore::new(medium, StoreSettings::default());
        let epoch = writer.begin_epoch(tracks(16)).unwrap();
        let (input, intake) = hand_off(hand_off_settings);
        let mailbox = DelayMailbox::new(false);
        let mut ctl = DelayController::new(
            StoreSource::new(store.clone()),
            GuardedLane::new(Lane::new(Arc::clone(&clock), allowed != Allowed::Nothing)),
            mailbox.clone(),
            allowed.settings(),
        )
        .unwrap();
        let delay = StreamDelay::from_seconds(DELAY).unwrap();
        mailbox.post_target(TargetCommand::to(delay)).unwrap();
        ctl.tick(START);
        ctl.went_live(START);
        let feed = CursorFeed::new(
            &store,
            epoch,
            layout(epoch),
            delay,
            FeedLane {
                clock: Arc::clone(&clock),
                pushed: RefCell::new(Vec::new()),
                damaged: RefCell::new(0),
            },
        )
        .unwrap();
        Self {
            _dir: dir,
            clock,
            read_ns,
            disk,
            store,
            input,
            intake,
            writer,
            encoding: true,
            pumping: true,
            video: 0,
            audio: 0,
            ctl,
            mailbox,
            feed,
            feed_errors: 0,
            events: Vec::new(),
        }
    }

    /// A ring rig with `read_blocks` blocks of read cache and the
    /// default hand-off, delayed for 30 s.
    fn delayed_with(allowed: Allowed, read_blocks: usize) -> Self {
        let mut rig = Self::new(
            Medium::Ring(read_blocks),
            allowed,
            HandOffSettings::default(),
        );
        rig.run(30 * S);
        assert_eq!(rig.output(), OutputState::Delayed);
        assert_eq!(rig.feed.state(), FeedState::Feeding);
        rig
    }

    /// [`Self::delayed_with`] one block of read cache, so blocks are read
    /// from the disk.
    fn delayed(allowed: Allowed) -> Self {
        Self::delayed_with(allowed, 1)
    }

    fn now(&self) -> i64 {
        self.clock.load(Ordering::SeqCst)
    }

    fn faults(&self) -> &Faults {
        &self.disk.as_ref().expect("a ring rig").1
    }

    fn file(&self) -> &File {
        &self.disk.as_ref().expect("a ring rig").0
    }

    fn health(&self) -> &RingHealth {
        &self.disk.as_ref().expect("a ring rig").2
    }

    /// Offer what the encoders made by `now` to the hand-off; a writer
    /// that is pumping takes each packet at once, as the store's writer
    /// thread keeps up with the stream while the destinations read.
    fn encode(&mut self, now: i64) {
        loop {
            let (video, audio) = (video_at(self.video), audio_at(self.audio));
            if video.min(audio) > now {
                return;
            }
            if self.encoding {
                if video <= audio {
                    self.input
                        .offer(0, &video_packet(self.video), Timestamp::from_nanos(video));
                } else {
                    self.input
                        .offer(1, &audio_packet(self.audio), Timestamp::from_nanos(audio));
                }
            }
            if video <= audio {
                self.video += 1;
            } else {
                self.audio += 1;
            }
            self.pump();
        }
    }

    fn pump(&mut self) {
        while self.pumping
            && self
                .intake
                .pump(&mut self.writer, Duration::ZERO)
                .is_ok_and(|pumped| pumped.items > 0)
        {}
    }

    /// One step of the clock: encode, store, play both destinations.
    fn step(&mut self) {
        let now = self.now() + STEP;
        self.clock.store(now, Ordering::SeqCst);
        self.encode(now);
        self.pump();
        self.ctl.tick(now);
        self.events.extend(self.ctl.events());
        if self.feed.pump(Timestamp::from_nanos(self.now())).is_err() {
            self.feed_errors += 1;
        }
    }

    fn run(&mut self, ns: i64) {
        let end = self.now() + ns;
        while self.now() < end {
            self.step();
        }
    }

    fn post(&self, command: TargetCommand) {
        self.mailbox.post_target(command).unwrap();
    }

    fn output(&self) -> OutputState {
        self.ctl.state().output
    }

    fn lane(&self) -> &Lane {
        self.ctl.lane().inner()
    }

    fn source_faults(&self) -> Vec<SourceFault> {
        self.events
            .iter()
            .filter_map(|event| match event {
                DelayEvent::Fault(fault) => Some(*fault),
                _ => None,
            })
            .collect()
    }

    /// What the destination played in place of the delayed content from
    /// `since` on: the first segment that is not delayed content, or
    /// `None` when it was suspended.
    fn fallback_since(&self, since: i64) -> Option<Segment> {
        self.lane()
            .splices
            .iter()
            .find(|(at, segment)| *at >= since && *segment != Segment::Delayed)
            .map(|(_, segment)| *segment)
    }

    /// Delayed packets played from `since` on.
    fn delayed_since(&self, since: i64) -> usize {
        self.lane()
            .sent
            .iter()
            .filter(|sent| sent.at >= since && sent.content == Content::Delayed)
            .count()
    }

    /// Nothing left early, nothing damaged, never live: the checks every
    /// case ends with.
    fn check_closed(&self) {
        let lane = self.lane();
        assert_eq!(lane.early, 0, "a packet left before its delay");
        assert_eq!(lane.damaged, 0, "a damaged payload was played");
        assert!(
            !self
                .events
                .iter()
                .any(|event| matches!(event, DelayEvent::Violation { .. })),
            "the leak guard refused a packet"
        );
        assert_ne!(self.ctl.state().protection, ProtectionState::Violated);
        for event in &self.events {
            if let DelayEvent::Output { to, .. } = event {
                assert!(
                    !matches!(to, OutputState::ReturningToLive | OutputState::Disabled),
                    "the output went to {to:?}"
                );
            }
        }
        let pushed = self.feed.lane().pushed.borrow();
        assert!(
            pushed.iter().all(|(at, capture)| capture + DELAY_NS <= *at),
            "the cursor's lane got a packet before its delay"
        );
        assert_eq!(*self.feed.lane().damaged.borrow(), 0);
    }
}

fn layout(epoch: Epoch) -> TimelineLayout {
    TimelineLayout {
        epoch: epoch.get(),
        video: TrackTiming::video(90_000, FrameRate::FPS_30).unwrap(),
        audio: vec![TrackTiming::aac(48_000, 48_000).unwrap()],
    }
}

/// A fault case: inject the fault into a rig that has been delayed for
/// a while and run on, and say which source fault the controller must
/// meet and whether the output may come back to the delayed content.
struct Case {
    name: &'static str,
    inject: fn(&mut Rig),
    met: fn(&SourceFault) -> bool,
    /// The fault passes: the delayed content resumes at the delay kept.
    passes: bool,
    /// The store can give a Replay Loop after this fault.
    replay: bool,
}

/// Run `case` with each fallback the destination allows and check the
/// order: the delayed data first, then a flashback when allowed and
/// possible, else the slate, else the destination suspended.
fn fail_closed(case: &Case) {
    for allowed in Allowed::ALL {
        let mut rig = Rig::delayed(allowed);
        let before = rig.lane().sent.len();
        let at = rig.now();
        (case.inject)(&mut rig);
        rig.run(20 * S);
        let name = case.name;
        assert!(
            rig.source_faults().iter().any(case.met),
            "{name} ({allowed:?}): {:?}",
            rig.source_faults()
        );
        // The delayed data was played while it was valid.
        assert!(
            rig.lane().sent.len() > before,
            "{name} ({allowed:?}): nothing played after the fault"
        );
        assert!(
            rig.events.iter().any(|event| matches!(
                event,
                DelayEvent::Output {
                    to: OutputState::ProtectedFallback,
                    ..
                }
            )),
            "{name} ({allowed:?}): no fallback"
        );
        let fallback = rig.fallback_since(at);
        match allowed {
            Allowed::Flashback if case.replay => {
                assert_eq!(fallback, Some(Segment::Replay), "{name}");
            }
            Allowed::Flashback => {
                assert!(
                    matches!(fallback, Some(Segment::Replay | Segment::Slate)),
                    "{name}: {fallback:?}"
                );
            }
            Allowed::Slate => assert_eq!(fallback, Some(Segment::Slate), "{name}"),
            Allowed::Nothing => {
                assert_eq!(fallback, None, "{name}");
                assert!(rig.lane().suspends > 0, "{name}");
                assert_eq!(rig.output(), OutputState::Failed, "{name}");
                assert_eq!(rig.lane().slate_steps, 0, "{name}");
            }
        }
        if allowed != Allowed::Nothing {
            // The fallback goes on, or the delayed content came back.
            let filler = rig.ctl.status(rig.now()).filler;
            if case.passes {
                assert_eq!(rig.output(), OutputState::Delayed, "{name} ({allowed:?})");
                assert_eq!(filler, Filler::None, "{name}");
                let effective = rig.ctl.status(rig.now()).effective.unwrap();
                assert!(effective >= Duration::from_secs(u64::from(DELAY)), "{name}");
            } else {
                assert_eq!(rig.output(), OutputState::ProtectedFallback, "{name}");
                assert!(
                    matches!(filler, Filler::Replay | Filler::Slate),
                    "{name}: {filler:?}"
                );
            }
        }
        rig.check_closed();
    }
}

// ---------------------------------------------------------------------
// The cases.

#[test]
fn a_full_hand_off_leaves_a_gap_and_the_output_falls_back_then_resumes() {
    // The writer stops taking packets for a second: an 8-slot hand-off
    // drops the rest, and the next packet through carries the gap.
    let inject = |rig: &mut Rig| {
        rig.pumping = false;
        rig.run(S);
        rig.pumping = true;
    };
    for allowed in Allowed::ALL {
        let mut rig = Rig::new(
            Medium::Ring(1),
            allowed,
            HandOffSettings::new(8, 64 * 1024, 4 * 1024).unwrap(),
        );
        rig.run(30 * S);
        let at = rig.now();
        inject(&mut rig);
        rig.run(20 * S);
        assert!(
            matches!(rig.source_faults()[..], [SourceFault::Gap(_)]),
            "{:?}",
            rig.source_faults()
        );
        assert!(rig.intake.dropped() > 0);
        assert!(rig.feed.stats().gaps >= 1);
        let fallback = rig.fallback_since(at);
        match allowed {
            Allowed::Flashback => assert_eq!(fallback, Some(Segment::Replay)),
            Allowed::Slate => assert_eq!(fallback, Some(Segment::Slate)),
            Allowed::Nothing => {
                assert_eq!(fallback, None);
                assert_eq!(rig.output(), OutputState::Failed);
            }
        }
        if allowed != Allowed::Nothing {
            assert_eq!(rig.output(), OutputState::Delayed);
            assert!(rig.delayed_since(at + 15 * S) > 0);
        }
        rig.check_closed();
    }
}

#[test]
fn a_full_disk_marks_what_it_lost_and_the_output_falls_back_then_resumes() {
    fail_closed(&Case {
        name: "full disk",
        // The next six block writes fail with "no space left": the
        // packets refused meanwhile are lost, and a gap says so.
        inject: |rig| {
            rig.faults().fail_writes(0, 6);
            rig.run(5 * S);
            assert_eq!(rig.health().report().write_failures, 6);
        },
        met: |fault| matches!(fault, SourceFault::Gap(_)),
        passes: true,
        replay: true,
    });
}

#[test]
fn a_removed_disk_falls_back_for_good() {
    fail_closed(&Case {
        name: "removed disk",
        inject: |rig| {
            rig.faults().fail_reads(u32::MAX);
            rig.faults().fail_writes(0, u32::MAX);
            rig.run(15 * S);
            // The disk comes back: the store's failure stands until the
            // user stops, nothing resumes on its own.
            rig.faults().fail_reads(0);
            rig.faults().fail_writes(0, 0);
        },
        met: |fault| matches!(fault, SourceFault::Failed),
        passes: false,
        replay: false,
    });
}

#[test]
fn a_corrupt_block_is_never_played_and_the_output_falls_back() {
    fail_closed(&Case {
        name: "corrupt block",
        // Damage the block holding what the destination plays in 5 s.
        inject: |rig| {
            let at = Timestamp::from_nanos(rig.now() - DELAY_NS + 5 * S);
            let key = rig.store.keyframe_at_or_before(at, None).unwrap();
            let layout = RingLayout::new(BLOCK, BLOCKS).unwrap();
            let block = key.position / layout.payload();
            let slot = usize::try_from(block % u64::from(BLOCKS)).unwrap();
            damage(rig.file(), layout.offset(slot) + BLOCK_HEADER as u64 + 100);
            rig.run(10 * S);
            assert!(rig.health().report().corrupt_blocks >= 1);
        },
        // The medium port has one failure: a damaged block reads as a
        // failed medium, which never resumes on its own.
        met: |fault| matches!(fault, SourceFault::Failed),
        passes: false,
        replay: true,
    });
}

#[test]
fn a_profile_change_behind_the_cursor_is_never_played_on_the_connection() {
    fail_closed(&Case {
        name: "profile change",
        inject: |rig| {
            rig.input.begin_epoch(tracks(32));
        },
        met: |fault| matches!(fault, SourceFault::Epoch(_)),
        passes: false,
        replay: true,
    });
    // Nothing of the new encoder session reached either destination.
    let mut rig = Rig::delayed(Allowed::Slate);
    let change = rig.now();
    rig.input.begin_epoch(tracks(32));
    rig.run(30 * S);
    assert!(rig.lane().sent.iter().all(|sent| sent.capture <= change));
    assert!(matches!(rig.feed.state(), FeedState::EpochEnded { .. }));
    assert!(rig
        .feed
        .lane()
        .pushed
        .borrow()
        .iter()
        .all(|(_, capture)| *capture <= change));
    rig.check_closed();
}

#[test]
fn a_writer_that_stops_falls_back_once_what_it_stored_is_played() {
    fail_closed(&Case {
        name: "writer stopped",
        inject: |rig| {
            rig.encoding = false;
            rig.pumping = false;
        },
        met: |fault| matches!(fault, SourceFault::Stalled(_)),
        passes: false,
        replay: true,
    });
    // Everything stored before the writer stopped was played first.
    let mut rig = Rig::delayed(Allowed::Slate);
    rig.pumping = false;
    rig.encoding = false;
    let newest = video_at(rig.video - 1).max(audio_at(rig.audio - 1));
    rig.run(DELAY_NS + 5 * S);
    let played = rig
        .lane()
        .sent
        .iter()
        .filter(|sent| sent.content == Content::Delayed)
        .map(|sent| sent.capture)
        .max();
    assert_eq!(played, Some(newest));
    assert_eq!(rig.output(), OutputState::ProtectedFallback);
    rig.check_closed();
}

#[test]
fn slow_reads_delay_the_output_further_and_never_shorten_the_delay() {
    // Each block read takes 200 ms of the clock: the destination plays
    // late, never early, and the delayed data stays valid. The read cache
    // has its default four blocks, so the two destinations share reads.
    let mut rig = Rig::delayed_with(Allowed::Slate, 4);
    let at = rig.now();
    rig.read_ns.store(200 * MS, Ordering::SeqCst);
    rig.run(30 * S);
    assert!(rig.health().report().blocks_read > 10);
    assert_eq!(rig.source_faults(), []);
    assert_eq!(rig.output(), OutputState::Delayed);
    let late = rig
        .lane()
        .sent
        .iter()
        .filter(|sent| sent.at >= at)
        .map(|sent| sent.at - sent.capture - DELAY_NS)
        .max()
        .unwrap();
    assert!((0..=2 * S).contains(&late), "{late}");
    rig.check_closed();
}

#[test]
fn reads_slower_than_the_stream_fall_back_and_never_shorten_the_delay() {
    // Each block read takes 2 s of the clock while a block holds about
    // half a second: the cursor falls behind until the store lets go of
    // its content, and the output falls back.
    let mut rig = Rig::delayed_with(Allowed::Slate, 4);
    rig.read_ns.store(2 * S, Ordering::SeqCst);
    rig.run(60 * S);
    assert!(
        rig.source_faults()
            .iter()
            .any(|fault| matches!(fault, SourceFault::Overrun(_))),
        "{:?}",
        rig.source_faults()
    );
    let effective = rig.ctl.status(rig.now()).built;
    assert!(effective >= Duration::from_secs(u64::from(DELAY)));
    rig.check_closed();
}

#[test]
fn a_delay_the_memory_cap_cannot_hold_falls_back_and_memory_stays_capped() {
    // 256 KiB of memory hold about 15 s of this stream: the 10 s delay
    // fits, 20 s do not.
    let cap = 256 * 1024;
    let mut rig = Rig::new(
        Medium::Memory(cap),
        Allowed::Slate,
        HandOffSettings::default(),
    );
    rig.run(30 * S);
    assert_eq!(rig.output(), OutputState::Delayed);
    let at = rig.now();
    rig.post(TargetCommand::to(StreamDelay::from_seconds(20).unwrap()));
    rig.run(60 * S);
    let stats = rig.store.stats();
    assert!(stats.allocated <= cap && stats.capacity == cap, "{stats:?}");
    assert!(stats.short_bytes > 0, "{stats:?}");
    // The keyframe the raise held at was pushed out by the cap: the
    // cursor was overrun, the delay is never built, the slate plays,
    // nothing newer than 20 s leaves, and the 10 s delay is not fallen
    // back to.
    assert!(
        rig.source_faults()
            .iter()
            .any(|fault| matches!(fault, SourceFault::Overrun(_))),
        "{:?}",
        rig.source_faults()
    );
    assert_eq!(rig.output(), OutputState::ProtectedFallback);
    assert!(rig
        .lane()
        .sent
        .iter()
        .filter(|sent| sent.at > at + S)
        .all(|sent| sent.capture + 20 * S <= sent.at || sent.capture < at));
    assert_eq!(rig.fallback_since(at), Some(Segment::Slate));
    rig.check_closed();
}

#[test]
fn a_reconnect_with_no_stored_keyframe_of_the_connection_falls_back() {
    for allowed in [Allowed::Slate, Allowed::Nothing] {
        let mut rig = Rig::delayed(allowed);
        let lost = rig.now();
        rig.ctl.connection_lost(lost);
        // A new encoder session while the connection is down, which
        // lasts until the store let go of the old session's content:
        // no keyframe of the connection's epoch is held any more.
        rig.input.begin_epoch(tracks(32));
        rig.run(30 * S);
        let at = rig.now();
        rig.ctl.reconnected(at);
        rig.run(20 * S);
        if allowed == Allowed::Nothing {
            assert_eq!(rig.output(), OutputState::Failed);
        } else {
            assert_eq!(rig.output(), OutputState::ProtectedFallback);
            assert_eq!(rig.fallback_since(at), Some(Segment::Slate));
        }
        assert_eq!(rig.delayed_since(lost + 1), 0);
        rig.check_closed();
    }
}

// ---------------------------------------------------------------------
// The store's writer thread crashes.

/// The media clock of the crash case, moved by the test.
#[derive(Debug)]
struct TestClock(AtomicI64);

impl MediaClock for TestClock {
    fn now(&self) -> Timestamp {
        Timestamp::from_nanos(self.0.load(Ordering::SeqCst))
    }
}

/// A medium whose writes panic once `crash` is set: the store's writer
/// thread dies in the middle of an append.
#[derive(Debug)]
struct Crashing {
    inner: Box<dyn PacketMedium>,
    crash: Arc<AtomicBool>,
}

impl PacketMedium for Crashing {
    fn capacity(&self) -> u64 {
        self.inner.capacity()
    }

    fn allocated(&self) -> u64 {
        self.inner.allocated()
    }

    fn write_at(&self, position: u64, bytes: &[u8]) -> Result<(), MediumError> {
        assert!(
            !self.crash.load(Ordering::SeqCst),
            "injected: the packet store's writer crashed"
        );
        self.inner.write_at(position, bytes)
    }

    fn read_at(&self, position: u64, out: &mut [u8]) -> Result<(), MediumError> {
        self.inner.read_at(position, out)
    }
}

/// Gives the hook its one medium.
#[derive(Debug)]
struct OneMedium(Mutex<Option<Box<dyn PacketMedium>>>);

impl PacketMediumSource for OneMedium {
    fn open(&self) -> Result<Box<dyn PacketMedium>, MediumError> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .ok_or_else(|| MediumError::Failed("opened twice".into()))
    }
}

/// Wait, without a deadline that a loaded machine could miss, until
/// `done`; a minute is a hang.
fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "waited for {what}"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_crashed_writer_thread_falls_back_and_the_hook_lets_go() {
    let dir = TempDir::new("delay-faults-crash");
    let ring_clock = Arc::new(AtomicI64::new(START));
    let (ring, _, _) = ring(&dir, 1, &ring_clock, &Arc::new(AtomicI64::new(0)));
    let crash = Arc::new(AtomicBool::new(false));
    let medium = Crashing {
        inner: Box::new(ring),
        crash: Arc::clone(&crash),
    };
    let hook = Arc::new(StoreHook::new(
        Arc::new(OneMedium(Mutex::new(Some(Box::new(medium))))),
        HookSettings::default(),
    ));
    let hold = hook.hold(Holder::Delay).unwrap();
    let store = hook.store().unwrap();
    let clock = Arc::new(TestClock(AtomicI64::new(START)));
    let mut tap = StoreTap::new(Arc::clone(&hook), tracks(16), Arc::clone(&clock) as _);
    let lane_clock = Arc::new(AtomicI64::new(START));
    let mailbox = DelayMailbox::new(false);
    let mut ctl = DelayController::new(
        StoreSource::new(store.clone()),
        GuardedLane::new(Lane::new(Arc::clone(&lane_clock), true)),
        mailbox.clone(),
        ControllerSettings::default(),
    )
    .unwrap();
    mailbox
        .post_target(TargetCommand::to(StreamDelay::from_seconds(DELAY).unwrap()))
        .unwrap();
    ctl.tick(START);
    ctl.went_live(START);
    let mut events = Vec::new();
    let (mut video, mut audio, mut offered) = (0, 0, 0_u64);
    let mut now = START;
    let mut crashed_at = None;
    while now < START + 60 * S {
        now += STEP;
        clock.0.store(now, Ordering::SeqCst);
        lane_clock.store(now, Ordering::SeqCst);
        if crashed_at.is_none() && now >= START + 30 * S {
            crash.store(true, Ordering::SeqCst);
            crashed_at = Some(now);
        }
        while video_at(video).min(audio_at(audio)) <= now {
            if video_at(video) <= audio_at(audio) {
                tap.offer_video(&video_packet(video));
                video += 1;
            } else {
                tap.offer_audio(0, &audio_packet(audio));
                audio += 1;
            }
            offered += 1;
        }
        if crashed_at.is_none() {
            // The writer thread stores everything offered before the
            // controller reads.
            wait_for("the writer", || store.stats().packets == offered);
        }
        ctl.tick(now);
        events.extend(ctl.events());
    }
    // The thread died: the fan-out's offers were dropped, never waited.
    assert!(hook.status().dropped > 0, "{:?}", hook.status());
    let crashed_at = crashed_at.unwrap();
    let lane = ctl.lane().inner();
    // What was stored before the crash was played, at its delay.
    assert!(lane
        .sent
        .iter()
        .any(|sent| sent.content == Content::Delayed && sent.capture >= crashed_at - 2 * S));
    assert!(events
        .iter()
        .any(|event| matches!(event, DelayEvent::Fault(SourceFault::Stalled(_)))));
    assert_eq!(ctl.state().output, OutputState::ProtectedFallback);
    assert_eq!(ctl.state().storage, StorageHealth::Degraded);
    assert_eq!(lane.early, 0);
    assert!(!events
        .iter()
        .any(|event| matches!(event, DelayEvent::Violation { .. })));
    // The hook joins the dead thread and lets go of the store.
    drop(ctl);
    drop(store);
    drop(hold);
    assert!(!hook.status().active);
    assert!(!tap.offer_video(&video_packet(video)));
}
