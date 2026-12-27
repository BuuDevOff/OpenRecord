//! What a recording gets of the packets the fan-out receives, packet by
//! packet.

use std::sync::{Mutex, OnceLock, PoisonError};

use bytes::Bytes;
use crossbeam_channel::{bounded, Receiver};

use super::*;
use crate::ports::encoding::{PacketFraming, VideoCodec};
use crate::services::program_output::{
    fan_audio, fan_video, lock, AudioRoutes, Branches, FanOutReport,
};

fn video(ticks: i64, is_keyframe: bool) -> EncodedPacket {
    EncodedPacket {
        video_codec: Some(VideoCodec::H264),
        framing: PacketFraming::LengthPrefixed4,
        data: Bytes::from_static(b"x"),
        pts: Timestamp::new(ticks, 30),
        dts: Timestamp::new(ticks, 30),
        is_keyframe,
    }
}

/// Ten milliseconds of sound from sample `ticks` on.
fn audio(ticks: i64) -> EncodedPacket {
    EncodedPacket {
        video_codec: None,
        framing: PacketFraming::Raw,
        data: Bytes::from_static(b"y"),
        pts: Timestamp::new(ticks, 48_000),
        dts: Timestamp::new(ticks, 48_000),
        is_keyframe: true,
    }
}

/// The fan-out's branches, two audio tracks recorded.
struct FanOut(Mutex<Branches>);

impl FanOut {
    fn new() -> Self {
        Self(Mutex::default())
    }

    /// Attach a recording of the first track alone; its counters and its
    /// queues, which nothing is sent to here.
    fn record(&self) -> (Arc<BranchCounters>, [Receiver<EncodedPacket>; 2]) {
        self.record_after(0)
    }

    /// [`Self::record`], the track's encoder with a delay of `priming`
    /// samples.
    fn record_after(&self, priming: u32) -> (Arc<BranchCounters>, [Receiver<EncodedPacket>; 2]) {
        let (sender, packets) = bounded(1);
        let (sound, heard) = bounded(1);
        let counters = Arc::<BranchCounters>::default();
        let branch = RecordBranch::new(
            sender,
            vec![
                Some(TrackQueue {
                    sender: sound,
                    priming,
                }),
                None,
            ],
            FrameRate::FPS_30,
            Arc::clone(&counters),
            Duration::from_secs(3),
        );
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .recording = Some(branch);
        (counters, [packets, heard])
    }

    fn video(&self, packet: &EncodedPacket) -> Vec<(bool, i64)> {
        let mut deliveries = Vec::new();
        let mut report = FanOutReport::default();
        let keyframe = AtomicBool::new(false);
        let game = OnceLock::new();
        fan_video(
            packet,
            &self.0,
            &keyframe,
            &game,
            &mut report,
            &mut deliveries,
        );
        given(&deliveries)
    }

    fn audio(&self, track: usize, packet: &EncodedPacket) -> Vec<(bool, i64)> {
        let mut deliveries = Vec::new();
        let mut report = FanOutReport::default();
        let routes = AudioRoutes::new(2, 2, &[]);
        fan_audio(
            track,
            packet,
            &routes,
            &self.0,
            &mut report,
            &mut deliveries,
        );
        given(&deliveries)
    }
}

/// Whether each delivery is audio, and its time.
fn given(deliveries: &[Delivery]) -> Vec<(bool, i64)> {
    deliveries
        .iter()
        .map(|delivery| (delivery.is_audio, delivery.packet.dts.ticks))
        .collect()
}

fn load(counter: &AtomicU64) -> u64 {
    counter.load(Ordering::Relaxed)
}

#[test]
fn packets_are_rebased_in_their_own_time_base() {
    let packet = EncodedPacket {
        pts: Timestamp::new(302, 30),
        ..video(301, false)
    };
    let moved = rebased(&packet, Timestamp::new(300, 30));
    assert_eq!(moved.pts, Timestamp::new(2, 30));
    assert_eq!(moved.dts, Timestamp::new(1, 30));
    // Another time base: the origin is rescaled to the packet's.
    let moved = rebased(&packet, Timestamp::new(10_000_000_000, 1_000_000_000));
    assert_eq!(moved.dts, Timestamp::new(1, 30));
}

#[test]
fn a_recording_joining_late_starts_at_a_keyframe_with_the_sound_ahead_of_it() {
    let fanout = FanOut::new();
    // The sound of frames 300 to 303, while the encoder holds them; the
    // recording joins half way.
    for at in (480_000..483_360).step_by(480) {
        assert_eq!(fanout.audio(0, &audio(at)), []);
    }
    let (counters, _queues) = fanout.record();
    for at in (483_360..486_720).step_by(480) {
        assert_eq!(fanout.audio(0, &audio(at)), []);
        assert_eq!(fanout.audio(1, &audio(at)), [], "a track left out");
    }
    // Not a keyframe: the first keyframe comes after it, and so does the
    // sound of the recording.
    assert_eq!(fanout.video(&video(301, false)), []);
    assert_eq!(load(&counters.skipped), 1);
    assert_eq!(load(&counters.audio_before_start), 4);
    // The keyframe, then what plays from it on: 483,200 is frame 302.
    let first = fanout.video(&video(302, true));
    assert_eq!(first[0], (false, 0));
    let sound: Vec<i64> = first[1..].iter().map(|&(_, at)| at).collect();
    assert_eq!(sound, [160, 640, 1_120, 1_600, 2_080, 2_560, 3_040]);
    assert_eq!(load(&counters.audio_before_start), 7);
    // Then every packet at once.
    assert_eq!(fanout.video(&video(303, false)), [(false, 1)]);
    assert_eq!(fanout.audio(0, &audio(486_720)), [(true, 3_520)]);
    assert_eq!(fanout.audio(1, &audio(486_720)), []);
    assert_eq!(load(&counters.audio_lost_at_start), 0);
}

/// Opus stamps its first packet 312 samples before its first sample
/// (ADR-0310): the file needs it to start with its picture.
#[test]
fn the_packet_that_holds_the_encoder_delay_is_recorded() {
    // The keyframe first, then the sound, or the sound first.
    for sound_first in [false, true] {
        let fanout = FanOut::new();
        let (counters, _queues) = fanout.record_after(312);
        let sound = || -> Vec<(bool, i64)> {
            [160_000 - 312 - 960, 160_000 - 312, 160_000 + 648]
                .into_iter()
                .flat_map(|at| fanout.audio(0, &audio(at)))
                .collect()
        };
        let mut given = if sound_first { sound() } else { Vec::new() };
        given.extend(fanout.video(&video(100, true)));
        if !sound_first {
            given.extend(sound());
        }
        assert_eq!(given, [(false, 0), (true, -312), (true, 648)]);
        assert_eq!(load(&counters.audio_before_start), 1);
    }
}

#[test]
fn a_keyframe_later_than_the_bound_costs_the_oldest_sound_and_says_so() {
    let fanout = FanOut::new();
    let (counters, _queues) = fanout.record();
    // Three seconds of sound before the keyframe of its first sample.
    for at in (0..144_000).step_by(480) {
        fanout.audio(0, &audio(at));
        fanout.audio(1, &audio(at));
    }
    let first = fanout.video(&video(0, true));
    // Two seconds of it are kept.
    assert_eq!(first[1], (true, 47_520));
    assert_eq!(first.last(), Some(&(true, 143_520)));
    assert_eq!(load(&counters.audio_lost_at_start), 99);
}

#[test]
fn a_recording_that_ends_gets_the_packet_its_sound_ends_in() {
    let fanout = FanOut::new();
    let (_counters, _queues) = fanout.record();
    fanout.video(&video(0, true));
    fanout.video(&video(1, false));
    fanout.audio(0, &audio(2_420));
    let ended = lock(&fanout.0)
        .recording
        .as_mut()
        .and_then(RecordBranch::end);
    assert!(ended.is_some(), "the sound has not come to 3,200");
    // The pipeline ends too: the encoder says where the sound does, at
    // the last picture's end, before the packet that holds it (ADR-0310).
    let at = |ticks| Timestamp::new(ticks, 48_000);
    let mark = EncodedPacket::audio_end(at(2_900), at(3_200));
    assert_eq!(fanout.audio(0, &mark), [(true, 2_899)]);
    assert_eq!(fanout.audio(0, &audio(2_900)), [(true, 2_900)]);
    assert_eq!(fanout.audio(0, &audio(3_380)), []);
    assert!(lock(&fanout.0).recording.is_none(), "the branch went");
}
