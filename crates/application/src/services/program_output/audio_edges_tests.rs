//! Where the sound of a recording on the program pipeline starts, next to
//! its picture (ADR-0340), when the video encoder holds frames whose sound
//! is encoded already.

use std::sync::Arc;

use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Protocol;

use super::fakes::{
    streaming, wait_until, AudioSeen, FakeAudio, FakeEngine, FakeLauncher, KeepingMuxing,
    LaneTransport, AUDIO_BLOCK, GOP,
};
use super::*;
use crate::ports::destinations::Secret;
use crate::ports::streaming::{LinkStatus, StreamStatusPort};
use crate::services::replay_buffer::ReplaySettings;
use crate::services::streaming::StreamingService;

const DESTINATION: u64 = 1;

/// Engine samples in one frame at 30 fps.
const SAMPLES_PER_FRAME: i64 = 1_600;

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
        );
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
            if self.prompt {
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
