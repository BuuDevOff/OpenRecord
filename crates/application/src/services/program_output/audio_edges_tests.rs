//! Where the sound of a recording on the program pipeline starts and
//! ends, next to its picture (ADR-0340): when the video encoder holds
//! frames whose sound is encoded already, and when a recording stops,
//! while a stream goes on, with its last sound still being encoded.

use std::sync::Arc;

use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Protocol;

use super::fakes::{
    streaming, wait_until, AudioSeen, FakeAudio, FakeEngine, FakeLauncher, KeepingMuxing,
    LaneTransport, AUDIO_BLOCK, GOP, WAIT,
};
use super::*;
use crate::ports::destinations::Secret;
use crate::ports::streaming::{LinkStatus, StreamStatusPort};
use crate::services::replay_buffer::ReplaySettings;
use crate::services::streaming::StreamingService;

const DESTINATION: u64 = 1;

/// Engine samples in one frame at 30 fps.
const SAMPLES_PER_FRAME: i64 = 1_600;

/// Blocks the audio encoders hold in the tests of a stop: 100 ms, three
/// frames of sound behind the picture.
const HELD_BLOCKS: usize = 10;

/// Frames a video encoder holds: none, one in flight, a lookahead.
const HELD_FRAMES: [usize; 3] = [0, 1, 5];

struct Rig {
    /// Frames the video encoder holds.
    held_frames: i64,
    /// Whether the audio encoders hold no block.
    prompt: bool,
    launcher: Arc<FakeLauncher>,
    engine: Arc<FakeEngine>,
    muxing: Arc<KeepingMuxing>,
    outputs: ProgramOutputs,
    transport: Arc<LaneTransport>,
    service: StreamingService,
}

impl Rig {
    /// Outputs over an encoder that holds `held_frames`, with two
    /// recorded tracks, the first one streamed.
    fn new(held_frames: usize) -> Self {
        Self::over(&Arc::default(), held_frames, 0)
    }

    /// [`Self::new`] on `engine`, with audio encoders that hold
    /// `held_blocks`.
    fn over(engine: &Arc<FakeEngine>, held_frames: usize, held_blocks: usize) -> Self {
        let engine = Arc::clone(engine);
        let launcher = Arc::new(FakeLauncher::with_audio(FakeAudio {
            engine: Arc::clone(&engine),
            tracks: 2,
            recorded: 2,
            streamed: Some(0),
            routed: None,
            plan: None,
        }));
        launcher
            .encoding
            .held_frames
            .store(held_frames, Ordering::SeqCst);
        launcher
            .encoding
            .held_blocks
            .store(held_blocks, Ordering::SeqCst);
        let muxing = Arc::new(KeepingMuxing::default());
        let outputs = ProgramOutputs::new(
            Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
            Arc::clone(&muxing) as Arc<dyn MuxingPort>,
        )
        // How long the sound takes on a busy machine is not tested.
        .with_recording_sound(WAIT);
        let transport = Arc::new(LaneTransport::default());
        let service = streaming(Arc::clone(&transport));
        Self {
            held_frames: i64::try_from(held_frames).unwrap(),
            prompt: held_blocks == 0,
            launcher,
            engine,
            muxing,
            outputs,
            transport,
            service,
        }
    }

    fn go_live(&self) {
        let id = DestinationId::from_raw(DESTINATION);
        let target = PublishTarget {
            destination: id,
            platform: PlatformId::custom(),
            protocol: Protocol::Rtmp,
            server_url: "rtmp://127.0.0.1/live".into(),
            stream_key: Some(Secret::new("test-key")),
            srt_passphrase: None,
        };
        self.outputs
            .start_stream(None, |layout| {
                self.service.start(vec![(id, Ok(target))], layout)
            })
            .expect("the stream starts");
        wait_until("the destination to go live", || {
            self.service
                .statuses()
                .iter()
                .any(|status| matches!(status.status, LinkStatus::Live { .. }))
        });
    }

    fn target() -> RecordingTarget {
        RecordingTarget {
            container: Container::FMp4,
            sync_policy: SyncPolicy::Never,
            output: RecordingOutput {
                sink: Box::new(Vec::<u8>::new()),
                journal: None,
            },
        }
    }

    /// Feed `frames` one at a time with their sound. While live, each
    /// waits until what came out of the encoders went through the
    /// fan-out: the sound is then ahead of the pictures held, and the
    /// destination never congested.
    fn feed(&self, frames: i64) {
        for _ in 0..frames {
            let index = self.launcher.capture.next_index();
            let end = (index + 1) * SAMPLES_PER_FRAME;
            self.engine.feed_until(end);
            assert_eq!(self.launcher.capture.feed(1), 1);
            if !self.outputs.attached_now().is_none_or(|now| now.streaming)
                || index < self.held_frames
            {
                continue;
            }
            wait_until("the pictures streamed", || {
                self.transport
                    .received(DESTINATION)
                    .last()
                    .is_some_and(|&(at, _)| at >= index - self.held_frames)
            });
            // A destination takes nothing before its first keyframe, so the
            // sound encoded before that one came out never reaches it.
            if self.prompt && index > self.held_frames {
                wait_until("the sound of the frame", || {
                    self.transport
                        .received_audio(DESTINATION)
                        .last()
                        .is_some_and(|seen| seen.pts + seen.samples >= end)
                });
            }
        }
    }

    /// Stop the recording while the program goes on, frame by frame.
    fn stop_while_live(&self) -> ProgramRecordingReport {
        let stopped = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !stopped.load(Ordering::SeqCst) {
                    self.feed(1);
                    std::thread::sleep(Duration::from_millis(2));
                }
            });
            let report = self.outputs.stop_recording();
            stopped.store(true, Ordering::SeqCst);
            report.expect("the recording stops")
        })
    }

    /// The packets of audio `track` in the first `files` files.
    fn sound(&self, files: usize, track: usize) -> Vec<AudioSeen> {
        (0..files)
            .flat_map(|file| self.muxing.audio(file))
            .filter(|packet| packet.track == track)
            .collect()
    }
}

/// Where `packets` end: they follow each other without a gap from the
/// first block that plays with the first picture.
fn end_from_zero(packets: &[AudioSeen]) -> i64 {
    let first = packets.first().expect("sound").pts;
    assert!((0..AUDIO_BLOCK).contains(&first), "{packets:?}");
    packets.iter().fold(first, |at, packet| {
        assert_eq!(packet.pts, at, "{packets:?}");
        at + packet.samples
    })
}

/// Whether `replay` holds sound of both recorded tracks.
fn holds_sound(replay: &ReplayBuffer) -> bool {
    replay.snapshot().is_ok_and(|clip| {
        [1, 2]
            .iter()
            .all(|track| clip.packets().iter().any(|(at, _)| at == track))
    })
}

#[test]
fn a_recording_starts_with_its_sound_however_many_frames_its_encoder_holds() {
    for held in HELD_FRAMES {
        let rig = Rig::new(held);
        rig.outputs
            .start_recording(Rig::target())
            .expect("the recording starts");
        rig.feed(30);
        let report = rig.outputs.stop_recording().expect("the recording stops");
        assert_eq!(report.audio_lost_at_start, 0);
        assert_eq!(report.sent, 30);
        for track in [1, 2] {
            let end = end_from_zero(&rig.sound(1, track));
            assert_eq!(end, 30 * SAMPLES_PER_FRAME, "{held} held, track {track}");
        }
    }
}

#[test]
fn a_recording_joining_a_stream_starts_with_its_sound() {
    for held in HELD_FRAMES {
        let rig = Rig::new(held);
        rig.go_live();
        // Frame 30 is a keyframe of the encoder's own: holding five, it
        // has it already when the recording joins, and its sound is out.
        rig.feed(2 * GOP + 2);
        let replay = Arc::new(ReplayBuffer::new(ReplaySettings::default()));
        rig.outputs.set_replay(Some(Arc::clone(&replay)));
        rig.outputs
            .start_recording(Rig::target())
            .expect("the recording starts");
        rig.feed(20);
        wait_until("sound in the replay", || holds_sound(&replay));
        let clip = replay.snapshot().expect("a replay");
        let report = rig.stop_while_live();
        assert_eq!(report.audio_lost_at_start, 0);
        for track in [1, 2] {
            let end = end_from_zero(&rig.sound(1, track));
            assert!(end > 10 * SAMPLES_PER_FRAME, "{held} held: {end}");
            // A replay fed from the same moment starts the same way.
            let first = clip.packets().iter().find(|(at, _)| *at == track);
            let first = first.map(|(_, packet)| packet.pts.ticks);
            let first = first.expect("sound in the replay");
            assert!((0..AUDIO_BLOCK).contains(&first), "{held} held: {first}");
        }
        rig.outputs.stop_stream().expect("the stream stops");
    }
}

#[test]
fn every_file_of_a_split_recording_has_the_sound_of_its_picture() {
    for held in HELD_FRAMES {
        let rig = Rig::new(held);
        let split = RecordingSplit {
            limits: SplitLimits {
                max_bytes: None,
                max_duration: Some(Duration::from_millis(500)),
            },
            next: Box::new(|_: u32| {
                Ok(RecordingOutput {
                    sink: Box::new(Vec::<u8>::new()),
                    journal: None,
                })
            }),
        };
        rig.outputs
            .start_split_recording(Rig::target(), split)
            .expect("the recording starts");
        rig.feed(60);
        let report = rig.outputs.stop_recording().expect("the recording stops");
        let files = report.split.expect("listed").files.len();
        assert!(files >= 3, "{files}");
        for track in [1, 2] {
            // The files' sound, one after the other, has no gap.
            let end = end_from_zero(&rig.sound(files, track));
            assert_eq!(end, 60 * SAMPLES_PER_FRAME, "{held} held, track {track}");
            for file in 1..files {
                let start = rig.muxing.file(file)[0].0 * SAMPLES_PER_FRAME;
                let sound = rig.muxing.audio(file);
                let first = sound.iter().find(|packet| packet.track == track);
                let first = first.expect("sound in every file").pts;
                let block = start..start + AUDIO_BLOCK;
                assert!(block.contains(&first), "{first} {start}");
            }
        }
    }
}

#[test]
fn a_recording_stopped_while_live_has_the_sound_of_its_last_picture() {
    for held in HELD_FRAMES {
        let rig = Rig::over(&Arc::default(), held, HELD_BLOCKS);
        rig.go_live();
        rig.feed(2 * GOP);
        rig.outputs
            .start_recording(Rig::target())
            .expect("the recording starts");
        rig.feed(20);
        wait_until("the recording's pictures", || rig.muxing.len(0) > 10);
        let report = rig.stop_while_live();
        assert_eq!(report.state, RecordingState::Stopped);
        assert_eq!(report.audio_cut_short, 0, "{held} held");
        let pictures = i64::try_from(rig.muxing.len(0)).unwrap() * SAMPLES_PER_FRAME;
        for track in [1, 2] {
            let end = end_from_zero(&rig.sound(1, track));
            assert!(
                end >= pictures,
                "{held} held, track {track}: {end} of {pictures}"
            );
        }

        // The stream went on: no picture and no sound is missing.
        rig.feed(5);
        rig.outputs.stop_stream().expect("the stream stops");
        let video = rig.transport.received(DESTINATION);
        assert!(video.windows(2).all(|pair| pair[1].0 == pair[0].0 + 1));
        let sound = rig.transport.received_audio(DESTINATION);
        for pair in sound.windows(2) {
            assert_eq!(pair[1].pts, pair[0].pts + pair[0].samples, "{pair:?}");
        }
    }
}

#[test]
fn a_stop_gives_up_on_sound_that_does_not_come_and_says_so() {
    let mut rig = Rig::over(&Arc::default(), 0, HELD_BLOCKS);
    rig.outputs = rig.outputs.with_recording_sound(Duration::from_millis(20));
    rig.go_live();
    rig.feed(2 * GOP);
    rig.outputs
        .start_recording(Rig::target())
        .expect("the recording starts");
    rig.feed(20);
    wait_until("the recording's pictures", || rig.muxing.len(0) == 20);
    wait_until("some of its sound", || {
        [1, 2].iter().all(|&track| !rig.sound(1, track).is_empty())
    });
    // Nothing is fed any more: the encoders keep their last blocks.
    let report = rig.outputs.stop_recording().expect("the recording stops");
    assert_eq!(report.audio_cut_short, 2);
    assert_eq!(report.state, RecordingState::Stopped);
    for track in [1, 2] {
        let end = end_from_zero(&rig.sound(1, track));
        assert!(end < 20 * SAMPLES_PER_FRAME, "{end}");
    }
    // The stream goes on, and another recording can start.
    let received = rig.transport.received(DESTINATION).len();
    rig.outputs
        .start_recording(Rig::target())
        .expect("another recording starts");
    rig.feed(5);
    wait_until("the stream's pictures", || {
        rig.transport.received(DESTINATION).len() == received + 5
    });
    rig.outputs.stop_recording().expect("the recording stops");
    rig.outputs.stop_stream().expect("the stream stops");
}

#[test]
fn a_canvas_stopped_among_others_leaves_their_recordings_whole() {
    // Two canvases, each with its pipeline, over one audio engine: one is
    // live and records, the other records.
    let engine = Arc::new(FakeEngine::default());
    let live = Rig::over(&engine, 1, HELD_BLOCKS);
    let other = Rig::over(&engine, 1, HELD_BLOCKS);
    live.go_live();
    live.outputs
        .start_recording(Rig::target())
        .expect("a recording starts");
    other
        .outputs
        .start_recording(Rig::target())
        .expect("the other starts");
    let feed = |frames: i64| {
        for _ in 0..frames {
            live.feed(1);
            assert_eq!(other.launcher.capture.feed(1), 1);
        }
    };
    feed(30);
    wait_until("the recording's pictures", || live.muxing.len(0) > 10);
    let stopped = AtomicBool::new(false);
    let report = std::thread::scope(|scope| {
        scope.spawn(|| {
            while !stopped.load(Ordering::SeqCst) {
                feed(1);
                std::thread::sleep(Duration::from_millis(2));
            }
        });
        let report = live.outputs.stop_recording();
        stopped.store(true, Ordering::SeqCst);
        report.expect("the recording stops")
    });
    assert_eq!(report.audio_cut_short, 0);
    assert!(other.outputs.is_recording(), "the other goes on");
    feed(10);
    let last = other.launcher.capture.next_index();
    let whole = other.outputs.stop_recording().expect("the other stops");
    assert_eq!(whole.state, RecordingState::Stopped);
    assert_eq!(whole.sent, u64::try_from(last).unwrap());
    let pictures = i64::try_from(live.muxing.len(0)).unwrap();
    for track in [1, 2] {
        let end = end_from_zero(&live.sound(1, track));
        assert!(end >= pictures * SAMPLES_PER_FRAME, "track {track}: {end}");
        let end = end_from_zero(&other.sound(1, track));
        assert_eq!(end, last * SAMPLES_PER_FRAME, "the other, track {track}");
    }
    live.outputs.stop_stream().expect("the stream stops");
}
