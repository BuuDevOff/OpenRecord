//! A feed over a real packet store and a fake lane: it starts at a stored
//! keyframe, seeks again when the lane asks instead of asking the
//! encoder, keeps each track's DTS strictly increasing across splices,
//! releases at wall pace, sends the audio frame covering a splice, and
//! holds at a new epoch.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use openrecord_media_core::{ColorSpace, FrameRate};

use super::*;
use crate::ports::encoding::{AudioCodec, PacketFraming, VideoCodec};
use crate::ports::muxing::{AudioTrackConfig, VideoTrackConfig};
use crate::ports::streaming::Track as StreamTrack;
use crate::services::delay_timeline::TrackTiming;
use crate::services::packet_store::{MemoryMedium, StoreSettings, StoreWriter};

/// Frames per GOP: one second at 30 fps.
const GOP: i64 = 30;
/// Video ticks per frame at 30 fps in 90 kHz.
const FRAME_TICKS: i64 = 3_000;
/// AAC samples per frame.
const AAC: i64 = 1_024;
/// The media clock when the stream began.
const ORIGIN_NS: i64 = 2_000_000_000;
/// How far audio is stored ahead of the video it plays with.
const AUDIO_LEAD_NS: i64 = 30_000_000;

fn video_time_ns(frame: i64) -> i64 {
    frame * 1_000_000_000 / 30
}

fn audio_time_ns(frame: i64) -> i64 {
    frame * AAC * 1_000_000_000 / 48_000
}

fn tracks() -> Vec<TrackConfig> {
    vec![
        TrackConfig::Video(VideoTrackConfig {
            codec: VideoCodec::H264,
            width: 16,
            height: 16,
            frame_rate: FrameRate::FPS_30,
            timescale: 90_000,
            codec_config: None,
            color_space: ColorSpace::BT709_SDR,
        }),
        TrackConfig::Audio(AudioTrackConfig {
            codec: AudioCodec::Aac,
            sample_rate: 48_000,
            channels: 2,
            timescale: 48_000,
            codec_config: None,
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

fn layout(epoch: Epoch) -> TimelineLayout {
    TimelineLayout {
        epoch: epoch.get(),
        video: TrackTiming::video(90_000, FrameRate::FPS_30).expect("video timing"),
        audio: vec![TrackTiming::aac(48_000, 48_000).expect("audio timing")],
    }
}

/// A payload naming its track and frame, so content can be told apart
/// whatever timestamps it leaves with.
fn payload(track: u8, frame: i64) -> Bytes {
    let mut bytes = vec![track];
    bytes.extend_from_slice(&frame.to_le_bytes());
    bytes.resize(64, 0);
    Bytes::from(bytes)
}

fn content(packet: &EncodedPacket) -> (u8, i64) {
    let mut frame = [0_u8; 8];
    frame.copy_from_slice(&packet.data[1..9]);
    (packet.data[0], i64::from_le_bytes(frame))
}

/// What the fake lane received.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Received {
    track: StreamTrack,
    keyframe: bool,
    pts: Timestamp,
    dts: Timestamp,
    /// The stored frame it carries: (0 video or 1 audio, index).
    content: (u8, i64),
    /// The media clock of the pump that pushed it.
    at_ns: i64,
}

/// A lane that keeps what it gets and checks each track's DTS strictly
/// increases, as a stricter version of the queue's check.
#[derive(Debug, Default)]
struct FakeLane {
    received: Mutex<Vec<Received>>,
    rejected: Mutex<u64>,
    seek: AtomicBool,
    now_ns: Mutex<i64>,
}

impl FakeLane {
    fn ask_seek(&self) {
        self.seek.store(true, Ordering::SeqCst);
    }

    fn received(&self) -> Vec<Received> {
        self.received.lock().unwrap().clone()
    }

    fn rejected(&self) -> u64 {
        *self.rejected.lock().unwrap()
    }
}

impl FedLane for FakeLane {
    fn push(&self, packet: StreamPacket) {
        let mut received = self.received.lock().unwrap();
        let dts = packet.packet.dts.as_nanos().unwrap();
        let last = received
            .iter()
            .rev()
            .find(|seen| seen.track == packet.track)
            .map(|seen| seen.dts.as_nanos().unwrap());
        if last.is_some_and(|last| dts <= last) {
            *self.rejected.lock().unwrap() += 1;
            return;
        }
        received.push(Received {
            track: packet.track,
            keyframe: packet.packet.is_keyframe,
            pts: packet.packet.pts,
            dts: packet.packet.dts,
            content: content(&packet.packet),
            at_ns: *self.now_ns.lock().unwrap(),
        });
    }

    fn wants_seek(&self) -> bool {
        self.seek.swap(false, Ordering::SeqCst)
    }
}

impl FedLane for &FakeLane {
    fn push(&self, packet: StreamPacket) {
        (**self).push(packet);
    }

    fn wants_seek(&self) -> bool {
        (**self).wants_seek()
    }
}

/// A store being written at 30 fps with 48 kHz audio stored a little
/// ahead of its video, and the media clock.
struct Source {
    store: PacketStore,
    writer: StoreWriter,
    epoch: Epoch,
    /// The next video frame and audio frame.
    video: i64,
    audio: i64,
    /// Every video frame's capture time, by index.
    captures: Vec<i64>,
}

impl Source {
    fn new(capacity: u64) -> Self {
        let (store, mut writer) = PacketStore::new(
            Box::new(MemoryMedium::new(capacity)),
            StoreSettings::default(),
        );
        let epoch = writer.begin_epoch(tracks()).expect("epoch");
        Self {
            store,
            writer,
            epoch,
            video: 0,
            audio: 0,
            captures: Vec::new(),
        }
    }

    /// The media clock once frame `frame` is written.
    fn now(frame: i64) -> i64 {
        ORIGIN_NS + video_time_ns(frame)
    }

    /// Write the next video frame, after the audio up to a little past
    /// it; returns the media clock then.
    fn step(&mut self) -> i64 {
        let frame = self.video;
        let at = video_time_ns(frame);
        while audio_time_ns(self.audio) <= at + AUDIO_LEAD_NS {
            let ticks = self.audio * AAC;
            let packet = EncodedPacket {
                video_codec: None,
                framing: PacketFraming::Raw,
                data: payload(1, self.audio),
                pts: Timestamp::new(ticks, 48_000),
                dts: Timestamp::new(ticks, 48_000),
                is_keyframe: true,
            };
            let capture = ORIGIN_NS + audio_time_ns(self.audio);
            self.writer
                .append(1, &packet, Timestamp::from_nanos(capture))
                .expect("audio");
            self.audio += 1;
        }
        let ticks = frame * FRAME_TICKS;
        let packet = EncodedPacket {
            video_codec: Some(VideoCodec::H264),
            framing: PacketFraming::AnnexB,
            data: payload(0, frame),
            pts: Timestamp::new(ticks, 90_000),
            dts: Timestamp::new(ticks, 90_000),
            is_keyframe: frame % GOP == 0,
        };
        let capture = ORIGIN_NS + at;
        self.writer
            .append(0, &packet, Timestamp::from_nanos(capture))
            .expect("video");
        self.captures.push(capture);
        self.video += 1;
        Self::now(frame)
    }
}

fn delay(seconds: u32) -> StreamDelay {
    StreamDelay::from_seconds(seconds).expect("delay")
}

/// Write one frame and pump the feed at the clock then.
fn tick<L: FedLane>(source: &mut Source, feed: &mut CursorFeed<L>, lane: &FakeLane) -> Pumped {
    let now = source.step();
    *lane.now_ns.lock().unwrap() = now;
    feed.pump(Timestamp::from_nanos(now)).expect("pump")
}

fn video(received: &[Received]) -> Vec<Received> {
    received
        .iter()
        .filter(|seen| seen.track == StreamTrack::Video)
        .copied()
        .collect()
}

fn audio(received: &[Received]) -> Vec<Received> {
    received
        .iter()
        .filter(|seen| seen.track == StreamTrack::Audio(0))
        .copied()
        .collect()
}

#[test]
fn the_lane_starts_at_the_latest_keyframe_old_enough_and_keeps_the_delay() {
    let mut source = Source::new(8 * 1024 * 1024);
    let lane = FakeLane::default();
    let target = delay(3);
    let mut feed = CursorFeed::new(
        &source.store,
        source.epoch,
        layout(source.epoch),
        target,
        &lane,
    )
    .expect("feed");
    let mut first = None;
    for _ in 0..(10 * GOP) {
        let pumped = tick(&mut source, &mut feed, &lane);
        if pumped.seek.is_some() && first.is_none() {
            first = pumped.seek;
        }
        if first.is_none() {
            assert_eq!(pumped.state, FeedState::NoKeyframe, "nothing old enough");
            assert_eq!(pumped.sent, 0);
        }
    }
    let seek = first.expect("a seek once 3 s were stored");
    assert!(!seek.asked, "the first seek is the feed's own");
    // The first keyframe old enough: frame 0, once 3 s were written.
    assert_eq!(seek.keyframe.capture.ticks, source.captures[0]);
    let received = lane.received();
    assert_eq!(lane.rejected(), 0);
    let frames = video(&received);
    assert!(frames[0].keyframe, "the lane starts at a keyframe");
    assert_eq!(frames[0].content, (0, 0));
    // Every frame once, in order, at least the delay and less than the
    // delay plus a GOP after it was captured.
    let gop = Duration::from_secs(1);
    for (index, seen) in frames.iter().enumerate() {
        let index = i64::try_from(index).unwrap();
        assert_eq!(seen.content, (0, index));
        let captured = source.captures[usize::try_from(seen.content.1).unwrap()];
        let age = Duration::from_nanos(u64::try_from(seen.at_ns - captured).unwrap());
        assert!(age >= Duration::from_secs(3) && age < Duration::from_secs(3) + gop);
    }
    // The audio too, including the frames stored ahead of the keyframe
    // and captured after it: none leaves before it is the delay old.
    let sounds = audio(&received);
    assert!(sounds.iter().any(|seen| seen.content.1 > 0));
    for (index, seen) in sounds.iter().enumerate() {
        assert_eq!(seen.content, (1, i64::try_from(index).unwrap()));
        let captured = ORIGIN_NS + audio_time_ns(seen.content.1);
        let age = Duration::from_nanos(u64::try_from(seen.at_ns - captured).unwrap());
        assert!(age >= Duration::from_secs(3), "audio {index}: {age:?}");
    }
    // The first segment keeps the encoder's timestamps.
    assert_eq!(frames[5].dts, Timestamp::new(5 * FRAME_TICKS, 90_000));
    let effective = feed.effective_delay().expect("spliced");
    assert!(effective >= Duration::from_secs(3) && effective < Duration::from_secs(4));
    assert_eq!(feed.stats().seeks, 1);
}

#[test]
fn a_reconnect_seeks_a_stored_keyframe_and_the_dts_goes_on() {
    let mut source = Source::new(8 * 1024 * 1024);
    let lane = FakeLane::default();
    let mut feed = CursorFeed::new(
        &source.store,
        source.epoch,
        layout(source.epoch),
        delay(2),
        &lane,
    )
    .expect("feed");
    for _ in 0..(5 * GOP + 12) {
        tick(&mut source, &mut feed, &lane);
    }
    let before = lane.received().len();
    let last_video = video(&lane.received()).last().copied().expect("sent");
    let last_audio = audio(&lane.received()).last().copied().expect("sent");
    // The lane reconnects: it asks the feed, not the encoder.
    lane.ask_seek();
    let pumped = tick(&mut source, &mut feed, &lane);
    let seek = pumped.seek.expect("the lane's seek");
    assert!(seek.asked);
    assert!(seek.keyframe.capture.ticks <= Source::now(source.video - 1) - 2_000_000_000);
    assert!(Duration::from_secs(2) <= seek.effective && seek.effective < Duration::from_secs(3));
    for _ in 0..(3 * GOP) {
        tick(&mut source, &mut feed, &lane);
    }
    assert_eq!(lane.rejected(), 0, "the DTS check holds across the splice");
    let after = &lane.received()[before..];
    let frames = video(after);
    assert!(frames[0].keyframe);
    assert_eq!(frames[0].content.1 % GOP, 0, "a stored keyframe");
    // One frame after the last one sent, in whole frames.
    assert_eq!(
        frames[0].dts.ticks,
        last_video.dts.ticks + FRAME_TICKS,
        "continuous"
    );
    for pair in frames.windows(2) {
        assert_eq!(pair[1].content.1, pair[0].content.1 + 1);
        assert_eq!(pair[1].dts.ticks, pair[0].dts.ticks + FRAME_TICKS);
    }
    // The audio goes on after the old segment's, then follows the new
    // segment within two frames of its keyframe.
    let sounds = audio(after);
    assert!(sounds[0].dts.ticks > last_audio.dts.ticks);
    let key_pts_ns = frames[0].pts.as_nanos().unwrap();
    let first_ns = sounds[0].pts.as_nanos().unwrap();
    assert!(
        first_ns < key_pts_ns + 2 * audio_time_ns(1),
        "{first_ns} after {key_pts_ns}"
    );
    for pair in sounds.windows(2) {
        assert_eq!(pair[1].content.1, pair[0].content.1 + 1);
    }
    assert_eq!(feed.stats().lane_seeks, 1);
    assert_eq!(feed.stats().seeks, 2);
}

#[test]
fn the_audio_covering_the_splice_is_sent_right_after_the_keyframe() {
    let mut source = Source::new(8 * 1024 * 1024);
    let lane = FakeLane::default();
    let mut feed = CursorFeed::new(
        &source.store,
        source.epoch,
        layout(source.epoch),
        delay(1),
        &lane,
    )
    .expect("feed");
    // Start once the store holds a GOP before the one to splice at.
    for _ in 0..(2 * GOP + 15) {
        source.step();
    }
    let now = Source::now(source.video - 1);
    *lane.now_ns.lock().unwrap() = now;
    let pumped = feed.pump(Timestamp::from_nanos(now)).expect("pump");
    let seek = pumped.seek.expect("a seek");
    assert_eq!(
        seek.keyframe.capture.ticks,
        source.captures[usize::try_from(GOP).unwrap()]
    );
    let received = lane.received();
    assert_eq!(received[0].track, StreamTrack::Video, "the keyframe first");
    assert_eq!(received[0].content, (0, GOP));
    // The audio frame covering the keyframe was stored before it.
    let key_ns = video_time_ns(GOP);
    let covering = (0..GOP * 2)
        .find(|&j| audio_time_ns(j + 1) > key_ns)
        .expect("a covering frame");
    assert_eq!(received[1].track, StreamTrack::Audio(0));
    assert_eq!(received[1].content, (1, covering));
    assert!(audio_time_ns(covering) <= key_ns);
    // Nothing older than the covering frame, nothing twice.
    let sounds = audio(&received);
    for pair in sounds.windows(2) {
        assert_eq!(pair[1].content.1, pair[0].content.1 + 1);
    }
    // Released at wall pace: the keyframe and the audio stored before it,
    // not the second of content after it.
    assert!(pumped.sent <= 4, "{pumped:?}");
}

#[test]
fn a_splice_back_releases_at_wall_pace_not_in_a_burst() {
    let mut source = Source::new(8 * 1024 * 1024);
    let lane = FakeLane::default();
    let mut feed = CursorFeed::new(
        &source.store,
        source.epoch,
        layout(source.epoch),
        delay(2),
        &lane,
    )
    .expect("feed");
    for _ in 0..(4 * GOP + 25) {
        tick(&mut source, &mut feed, &lane);
    }
    // 25 frames into a GOP, a splice goes back to its keyframe.
    lane.ask_seek();
    let mut most = 0;
    for _ in 0..(2 * GOP) {
        let pumped = tick(&mut source, &mut feed, &lane);
        most = most.max(pumped.sent);
    }
    // One frame per pump, with the audio around it.
    assert!(most <= 5, "{most} packets in one pump");
    assert_eq!(lane.rejected(), 0);
}

#[test]
fn without_a_keyframe_old_enough_of_its_epoch_the_feed_sends_nothing() {
    let mut source = Source::new(8 * 1024 * 1024);
    for _ in 0..(3 * GOP) {
        source.step();
    }
    // A new encoder session two seconds ago: only the old epoch's
    // keyframes are old enough for a 3 s delay.
    let first = source.epoch;
    source.epoch = source.writer.begin_epoch(tracks()).expect("epoch");
    for _ in 0..(2 * GOP) {
        source.step();
    }
    let lane = FakeLane::default();
    let mut feed = CursorFeed::new(
        &source.store,
        source.epoch,
        layout(source.epoch),
        StreamDelay::from_seconds(3).unwrap(),
        &lane,
    )
    .expect("feed");
    let now = Timestamp::from_nanos(Source::now(source.video - 1));
    let pumped = feed.pump(now).expect("pump");
    assert_eq!(pumped.state, FeedState::OtherEpochOnly);
    assert_eq!(pumped.sent, 0);
    assert_eq!(lane.received().len(), 0);

    // Before anything was stored at all, nothing qualifies.
    let empty = Source::new(1024 * 1024);
    let lane = FakeLane::default();
    let mut feed = CursorFeed::new(
        &empty.store,
        empty.epoch,
        layout(empty.epoch),
        delay(1),
        &lane,
    )
    .expect("feed");
    let pumped = feed.pump(Timestamp::from_nanos(ORIGIN_NS)).expect("pump");
    assert_eq!(pumped.state, FeedState::NoKeyframe);
    assert_eq!(lane.received().len(), 0);

    // A layout of another epoch is refused.
    assert!(matches!(
        CursorFeed::new(&source.store, first, layout(source.epoch), delay(1), &lane),
        Err(FeedError::Epoch { .. })
    ));
}

#[test]
fn a_new_epoch_behind_the_delay_holds_the_feed() {
    let mut source = Source::new(8 * 1024 * 1024);
    let lane = FakeLane::default();
    let first = source.epoch;
    let mut feed =
        CursorFeed::new(&source.store, first, layout(first), delay(1), &lane).expect("feed");
    for _ in 0..(3 * GOP) {
        tick(&mut source, &mut feed, &lane);
    }
    let next = source.writer.begin_epoch(tracks()).expect("epoch");
    let mut ended = None;
    for _ in 0..(3 * GOP) {
        let pumped = tick(&mut source, &mut feed, &lane);
        if let FeedState::EpochEnded { next } = pumped.state {
            ended.get_or_insert(next);
        }
    }
    assert_eq!(ended, Some(next));
    let sent = lane.received().len();
    // Held: nothing of the new session, even when the lane asks.
    lane.ask_seek();
    for _ in 0..GOP {
        tick(&mut source, &mut feed, &lane);
    }
    assert_eq!(lane.received().len(), sent);
    assert!(video(&lane.received())
        .iter()
        .all(|seen| seen.content.1 < 3 * GOP));
}

#[test]
fn at_an_epoch_first_keyframe_the_audio_stored_before_it_is_sent() {
    let mut source = Source::new(8 * 1024 * 1024);
    for _ in 0..(3 * GOP - 10) {
        source.step();
    }
    // A new encoder session from frame 80; its first keyframe is frame
    // 90, at 3 s, with its audio stored a little ahead of it. The
    // keyframe before is frame 60, of the old session.
    let next = source.writer.begin_epoch(tracks()).expect("epoch");
    let lane = FakeLane::default();
    let mut feed =
        CursorFeed::new(&source.store, next, layout(next), delay(1), &lane).expect("feed");
    let mut seek = None;
    for _ in 0..(3 * GOP) {
        let pumped = tick(&mut source, &mut feed, &lane);
        seek = seek.or(pumped.seek);
    }
    let seek = seek.expect("a seek");
    assert_eq!(seek.keyframe.epoch, next);
    assert_eq!(seek.keyframe.capture.ticks, source.captures[90]);
    let received = lane.received();
    assert_eq!(lane.rejected(), 0);
    let frames = video(&received);
    assert_eq!(frames[0].content, (0, 90));
    assert!(frames.iter().all(|seen| seen.content.1 >= 90));
    // The frame covering 3 s (frame 140 starts at 2.987 s) was stored
    // before the keyframe and is the first audio sent, right after it.
    let sounds = audio(&received);
    assert_eq!(sounds[0].content, (1, 140));
    assert_eq!(received[1], sounds[0]);
    for (seen, index) in sounds.iter().zip(140..) {
        assert_eq!(seen.content, (1, index));
        let captured = ORIGIN_NS + audio_time_ns(index);
        assert!(seen.at_ns - captured >= 1_000_000_000);
    }
}

#[test]
fn a_gap_skips_video_until_the_next_keyframe() {
    let mut source = Source::new(8 * 1024 * 1024);
    let lane = FakeLane::default();
    let mut feed = CursorFeed::new(
        &source.store,
        source.epoch,
        layout(source.epoch),
        delay(1),
        &lane,
    )
    .expect("feed");
    for _ in 0..(GOP + 10) {
        source.step();
    }
    // The hand-off dropped frames 40 to 44.
    source
        .writer
        .append_gap(5, Timestamp::from_nanos(Source::now(40)))
        .expect("gap");
    source.video += 5;
    for _ in 0..(3 * GOP) {
        tick(&mut source, &mut feed, &lane);
    }
    assert_eq!(lane.rejected(), 0);
    let frames: Vec<i64> = video(&lane.received())
        .iter()
        .map(|seen| seen.content.1)
        .collect();
    // Up to frame 39, then nothing until the keyframe at 60.
    let at = frames.iter().position(|&frame| frame == 39).expect("39");
    assert_eq!(frames[at + 1], 2 * GOP);
    let stats = feed.stats();
    assert_eq!(stats.gaps, 1);
    assert_eq!(stats.after_gap, u64::try_from(2 * GOP - 45).unwrap());
}

#[test]
fn a_stalled_feed_overrun_by_the_writer_seeks_again() {
    // A small store: 3 s of this stream at most.
    let mut source = Source::new(48 * 1024);
    let lane = FakeLane::default();
    let mut feed = CursorFeed::new(
        &source.store,
        source.epoch,
        layout(source.epoch),
        delay(1),
        &lane,
    )
    .expect("feed");
    for _ in 0..(2 * GOP) {
        tick(&mut source, &mut feed, &lane);
    }
    let before = lane.received().len();
    // The feed stalls for 10 s while the writer goes on.
    for _ in 0..(10 * GOP) {
        source.step();
    }
    for _ in 0..GOP {
        tick(&mut source, &mut feed, &lane);
    }
    assert!(feed.stats().overruns >= 1, "{:?}", feed.stats());
    assert_eq!(lane.rejected(), 0);
    let after = video(&lane.received()[before..]);
    assert!(after[0].keyframe, "it goes on at a stored keyframe");
    assert!(after[0].content.1 >= 11 * GOP, "{:?}", after[0]);
}
