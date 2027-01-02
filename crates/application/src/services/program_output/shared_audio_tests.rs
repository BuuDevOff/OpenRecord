//! Encoded audio shared between compatible outputs (TASK.md 6.1m): a
//! recording and a stream that carry the same track of the program
//! pipeline read one encoder's packets, the file's a part of the
//! stream's, not a second encode of the same sound.

use std::sync::Arc;

use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::recording::RecordingState;
use openrecord_domain::stream::Protocol;

use super::fakes::{
    streaming, wait_until, AudioSeen, FakeAudio, FakeEngine, FakeLauncher, KeepingMuxing,
    LaneTransport, AUDIO_BLOCK,
};
use super::*;
use crate::ports::destinations::Secret;
use crate::ports::streaming::{LinkStatus, StreamStatusPort};
use crate::services::destinations::{PublishTarget, ResolvedTarget};

const DESTINATION: u64 = 1;

/// Engine samples in one frame at 30 fps.
const SAMPLES_PER_FRAME: i64 = 1_600;

fn target(destination: u64) -> ResolvedTarget {
    let id = DestinationId::from_raw(destination);
    (
        id,
        Ok(PublishTarget {
            destination: id,
            platform: PlatformId::custom(),
            protocol: Protocol::Rtmp,
            server_url: "rtmp://127.0.0.1/live".into(),
            stream_key: Some(Secret::new("test-key")),
            srt_passphrase: None,
        }),
    )
}

#[test]
fn a_recording_and_a_stream_of_the_same_track_share_one_audio_encode() {
    let engine = Arc::new(FakeEngine::default());
    // One track, recorded and streamed.
    let launcher = Arc::new(FakeLauncher::with_audio(FakeAudio {
        engine: Arc::clone(&engine),
        tracks: 1,
        recorded: 1,
        streamed: Some(0),
        routed: None,
        plan: None,
    }));
    let muxing = Arc::new(KeepingMuxing::default());
    let outputs = ProgramOutputs::new(
        Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
        Arc::clone(&muxing) as Arc<dyn MuxingPort>,
    );
    let transport = Arc::new(LaneTransport::default());
    let service = streaming(Arc::clone(&transport));
    outputs
        .start_stream(None, |layout| {
            service.start(vec![target(DESTINATION)], layout)
        })
        .expect("the stream starts");
    wait_until("the destination to go live", || {
        service
            .statuses()
            .iter()
            .any(|status| matches!(status.status, LinkStatus::Live { .. }))
    });
    let feed = |frames: i64| {
        let start = launcher.capture.next_index();
        let video = transport.received(DESTINATION).len();
        let mut fed = 0;
        while fed < frames {
            let step = (frames - fed).min(10);
            engine.feed_until((start + fed + step) * SAMPLES_PER_FRAME);
            assert_eq!(launcher.capture.feed(step), step);
            fed += step;
            let want = video + usize::try_from(fed).unwrap();
            wait_until("the destination to keep up", || {
                transport.received(DESTINATION).len() >= want
            });
        }
    };
    feed(20);
    outputs
        .start_recording(RecordingTarget {
            container: Container::FMp4,
            sync_policy: SyncPolicy::Never,
            output: RecordingOutput {
                sink: Box::new(Vec::<u8>::new()),
                journal: None,
            },
        })
        .expect("the recording starts");
    feed(40);
    // The recording starts at its own keyframe, which the stream got too.
    let streamed_video = transport.received(DESTINATION);
    let keyframe = streamed_video
        .iter()
        .position(|&(dts, key)| key && dts >= 20)
        .map(|at| streamed_video[at].0)
        .expect("the recording's keyframe reached the stream");
    let shift = keyframe * SAMPLES_PER_FRAME;
    // The sound goes through threads of its own, behind the video on a
    // busy machine, and the recording is cut off where it is when it
    // stops: wait until its file holds the sound of every frame fed.
    let end = launcher.capture.next_index() * SAMPLES_PER_FRAME;
    wait_until("the recording's audio up to the last frame", || {
        muxing
            .audio(0)
            .last()
            .is_some_and(|seen| seen.pts + seen.samples + shift == end)
    });
    let report = outputs.stop_recording().expect("the recording stops");
    assert_eq!(report.state, RecordingState::Stopped);
    outputs.stop_stream().expect("the stream stops");

    // One encoder for the track, for both outputs.
    assert_eq!(
        launcher.encoding.audio_opens.load(Ordering::SeqCst),
        1,
        "the track is encoded once"
    );
    // The recording starts from zero: shifted back to the pipeline's
    // time, every packet of its file is one the stream received, block
    // for block.
    let origin = muxing.file(0).first().map(|&(dts, _)| dts);
    assert_eq!(origin, Some(0), "the file is rebased to its keyframe");
    let streamed: Vec<(i64, i64)> = transport
        .received_audio(DESTINATION)
        .iter()
        .map(|seen: &AudioSeen| (seen.pts, seen.samples))
        .collect();
    let recorded = muxing.audio(0);
    assert!(recorded.len() > 10, "{recorded:?}");
    for seen in &recorded {
        assert!(
            streamed.contains(&(seen.pts + shift, seen.samples)),
            "{seen:?} shifted by {shift} is not in the stream"
        );
    }
}

#[test]
fn two_canvases_never_share_an_audio_encode() {
    let engine = Arc::new(FakeEngine::default());
    let launcher = FakeLauncher::with_audio(FakeAudio {
        engine: Arc::clone(&engine),
        tracks: 1,
        recorded: 1,
        streamed: Some(0),
        routed: None,
        plan: None,
    });
    // The pipelines of two canvases run at once through one hub. Each
    // cuts the sound to its own picture, so each encodes it: on a shared
    // encoder the second would carry the first's cut, and fall silent
    // when the first stops.
    let first = launcher.launch(ProgramRate::Recording).unwrap();
    let second = launcher.launch(ProgramRate::Recording).unwrap();
    assert_eq!(launcher.encoding.audio_opens.load(Ordering::SeqCst), 2);
    drop((first, second));
}

#[test]
#[allow(clippy::too_many_lines)] // one recording, two streams
fn a_stream_that_starts_during_a_recording_has_its_own_mix_from_then_on() {
    let engine = Arc::new(FakeEngine::default());
    // The first track is recorded, the second only streamed: it is opened
    // when the stream starts (ADR-0485).
    let launcher = Arc::new(FakeLauncher::with_audio(FakeAudio {
        engine: Arc::clone(&engine),
        tracks: 2,
        recorded: 1,
        streamed: Some(1),
        routed: None,
        plan: None,
    }));
    let encoders = || launcher.encoding.audio_opens.load(Ordering::SeqCst);
    let muxing = Arc::new(KeepingMuxing::default());
    let outputs = ProgramOutputs::new(
        Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
        Arc::clone(&muxing) as Arc<dyn MuxingPort>,
    );
    let feed = |frames: i64| {
        for _ in 0..frames {
            let next = launcher.capture.next_index() + 1;
            engine.feed_until(next * SAMPLES_PER_FRAME);
            assert_eq!(launcher.capture.feed(1), 1);
            // The gate deals with each picture's sound before the next.
            wait_until("the recording's sound to follow", || {
                muxing
                    .audio(0)
                    .last()
                    .is_some_and(|seen| seen.pts + seen.samples >= (next - 3) * SAMPLES_PER_FRAME)
            });
        }
    };
    let sound_open = || {
        let outputs = lock(&outputs.outputs);
        outputs
            .pipeline
            .as_ref()
            .is_some_and(ProgramPipeline::stream_sound_is_open)
    };
    outputs
        .start_recording(RecordingTarget {
            container: Container::FMp4,
            sync_policy: SyncPolicy::Never,
            output: RecordingOutput {
                sink: Box::new(Vec::<u8>::new()),
                journal: None,
            },
        })
        .expect("the recording starts");
    feed(40);
    assert_eq!((engine.taps(), encoders()), (1, 1), "the recorded track's");
    // The second one finds its mix closed again, and opens it again.
    for stream in 1..=2 {
        let before = launcher.capture.next_index();
        let transport = Arc::new(LaneTransport::default());
        let service = streaming(Arc::clone(&transport));
        // Pictures go on while it starts: the encoder takes the stream's
        // rate with its next one.
        let started = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !started.load(Ordering::SeqCst) {
                    feed(1);
                }
            });
            let stream = outputs.start_stream(None, |layout| {
                let config = &layout.audio[0].decoder_config;
                assert_eq!(config[..], [0x11, 0x90], "announced before it runs");
                service.start(vec![target(DESTINATION)], layout)
            });
            started.store(true, Ordering::SeqCst);
            stream.expect("the stream starts");
        });
        assert_eq!((engine.taps(), encoders()), (1 + stream, 1 + stream));
        wait_until("the destination to go live", || {
            feed(1);
            service
                .statuses()
                .iter()
                .any(|status| matches!(status.status, LinkStatus::Live { .. }))
        });
        feed(40);
        let end = launcher.capture.next_index() * SAMPLES_PER_FRAME;
        wait_until("the stream's sound", || {
            transport
                .received_audio(DESTINATION)
                .last()
                .is_some_and(|seen| seen.pts + seen.samples >= end - 2 * SAMPLES_PER_FRAME)
        });
        let sound = transport.received_audio(DESTINATION);
        // Without a hole from its first packet on, none of what played
        // before the stream, and there with the first picture.
        assert!(
            sound
                .windows(2)
                .all(|pair| pair[0].pts + pair[0].samples == pair[1].pts),
            "{sound:?}"
        );
        assert!(
            sound[0].pts >= (before - 2) * SAMPLES_PER_FRAME,
            "{sound:?}"
        );
        let (picture, keyframe) = transport.received(DESTINATION)[0];
        assert!(keyframe);
        assert!(
            sound[0].pts < picture * SAMPLES_PER_FRAME + AUDIO_BLOCK,
            "the picture at {} has no sound: {sound:?}",
            picture * SAMPLES_PER_FRAME
        );
        outputs.stop_stream().expect("the stream stops");
        wait_until("the stream's sound to close", || {
            feed(1);
            !sound_open()
        });
        feed(5);
    }
    let report = outputs.stop_recording().expect("the recording stops");
    assert_eq!(report.state, RecordingState::Stopped);
    assert!(report.pipeline.is_some_and(|pipeline| pipeline.healthy()));
}

#[test]
fn a_refused_stream_leaves_a_recording_without_its_mix() {
    let engine = Arc::new(FakeEngine::default());
    let launcher = FakeLauncher::with_audio(FakeAudio {
        engine: Arc::clone(&engine),
        tracks: 2,
        recorded: 1,
        streamed: Some(1),
        routed: None,
        plan: None,
    });
    let pipeline = launcher.launch(ProgramRate::Recording).unwrap();
    let joining = pipeline.prepare_stream_sound().unwrap();
    assert!(pipeline.stream_sound_is_open());
    for frame in 1..=3 {
        engine.feed_until(frame * SAMPLES_PER_FRAME);
        assert_eq!(launcher.capture.feed(1), 1);
    }
    assert!(pipeline.stream_sound_is_open(), "the stream is on its way");
    // It never came.
    drop(joining);
    wait_until("the stream's sound to close", || {
        let next = launcher.capture.next_index() + 1;
        engine.feed_until(next * SAMPLES_PER_FRAME);
        assert_eq!(launcher.capture.feed(1), 1);
        !pipeline.stream_sound_is_open()
    });
    let _ = pipeline.stop();
}
