//! Clips on the program pipeline (ADR-0364): it runs for the replay buffer
//! with no recording and no stream, is joined by them as they start when
//! nothing changed, and goes on after them.

use std::sync::Arc;
use std::time::Duration;

use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::recording::RecordingState;
use openrecord_domain::stream::Protocol;

use super::fakes::{streaming, wait_until, FakeLauncher, KeepingMuxing, LaneTransport, GOP};
use super::*;
use crate::ports::destinations::Secret;
use crate::ports::encoding::VideoCodec;
use crate::ports::muxing::MuxSummary;
use crate::services::destinations::{PublishTarget, ResolvedTarget};
use crate::services::recording::RecordingOutput;
use crate::services::replay_buffer::{ReplayBuffer, ReplaySettings};

struct Rig {
    launcher: Arc<FakeLauncher>,
    muxing: Arc<KeepingMuxing>,
    outputs: ProgramOutputs,
    replay: Arc<ReplayBuffer>,
}

impl Rig {
    fn over(launcher: FakeLauncher) -> Self {
        let launcher = Arc::new(launcher);
        let muxing = Arc::new(KeepingMuxing::default());
        let outputs = ProgramOutputs::new(
            Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
            Arc::clone(&muxing) as Arc<dyn MuxingPort>,
        );
        let replay = Arc::new(ReplayBuffer::new(
            ReplaySettings::new(1, ReplaySettings::DEFAULT_MAX_BYTES).expect("settings"),
        ));
        outputs.set_replay(Some(Arc::clone(&replay)));
        Self {
            launcher,
            muxing,
            outputs,
            replay,
        }
    }

    fn new() -> Self {
        Self::over(FakeLauncher::new(VideoCodec::H264))
    }

    fn record(&self) -> RecordingClock {
        self.outputs
            .start_recording(RecordingTarget {
                container: Container::FMp4,
                sync_policy: SyncPolicy::Never,
                output: RecordingOutput {
                    sink: Box::new(Vec::<u8>::new()),
                    journal: None,
                },
            })
            .expect("the recording starts")
    }

    fn launches(&self) -> usize {
        self.launcher.launches().len()
    }

    /// Feed `frames` and wait for the replay to hold some.
    fn fills(&self, frames: i64) {
        assert_eq!(self.launcher.capture.feed(frames), frames);
        wait_until("the replay to fill", || self.replay.status().packets > 0);
    }

    fn save(&self) -> MuxSummary {
        self.outputs
            .save_replay(Container::FMp4, Box::new(Vec::<u8>::new()))
            .expect("the save starts")
            .join()
            .expect("no panic")
            .expect("saved")
    }
}

fn target() -> ResolvedTarget {
    let id = DestinationId::from_raw(1);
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
fn clips_fill_the_replay_with_no_recording_and_no_stream() {
    let rig = Rig::new();
    rig.outputs.start_clipping().expect("clips start");
    assert_eq!(rig.launcher.launches(), vec![ProgramRate::Recording]);
    assert!(!rig.outputs.is_recording() && !rig.outputs.is_streaming());
    rig.fills(60);
    assert!(rig.save().samples > 0);
    // Turned on twice, it is on once.
    rig.outputs.start_clipping().expect("already on");
    assert_eq!(rig.launches(), 1);

    rig.outputs.stop_clipping();
    assert_eq!(rig.launcher.capture.feed(1), 0, "the capture stopped");
    // What was held can still be saved.
    assert!(rig.save().samples > 0);
}

#[test]
fn a_recording_takes_a_pipeline_of_its_own_moment_and_clips_go_on_after_it() {
    let rig = Rig::new();
    rig.outputs.start_clipping().expect("clips start");
    rig.fills(10);
    rig.record();
    assert_eq!(rig.launches(), 2, "opened again with the settings of now");
    assert_eq!(rig.launcher.capture.feed(30), 30);
    wait_until("30 recorded packets", || rig.muxing.len(0) == 30);
    let report = rig.outputs.stop_recording().expect("the recording stops");
    assert_eq!(report.state, RecordingState::Stopped, "{report:?}");
    assert!(report.pipeline.is_none(), "the pipeline goes on for clips");

    let held = rig.replay.status().packets;
    assert!(held > 0, "the end of the recording can still be clipped");
    assert_eq!(rig.launcher.capture.feed(30), 30);
    assert_eq!(rig.launches(), 2);
    rig.outputs.stop_clipping();
    assert_eq!(rig.launcher.capture.feed(1), 0);
}

#[test]
fn a_stream_starts_at_its_own_rate_and_clips_go_on_after_it() {
    let rig = Rig::new();
    let service = streaming(Arc::new(LaneTransport::default()));
    rig.outputs.start_clipping().expect("clips start");
    rig.outputs
        .start_stream(Some(4_500), |layout| service.start(vec![target()], layout))
        .expect("the stream starts");
    assert_eq!(
        rig.launcher.launches(),
        vec![
            ProgramRate::Recording,
            ProgramRate::Stream {
                max_kbps: Some(4_500)
            }
        ]
    );
    rig.outputs.stop_stream().expect("the stream stops");
    assert!(!rig.outputs.is_streaming());
    rig.fills(30);
    assert_eq!(rig.launches(), 2);
}

#[test]
fn a_recording_stopped_while_paused_lets_the_clips_go_on() {
    let rig = Rig::new();
    rig.outputs.start_clipping().expect("clips start");
    rig.record();
    assert_eq!(rig.launcher.capture.feed(30), 30);
    wait_until("30 recorded packets", || rig.muxing.len(0) == 30);
    rig.outputs.pause_recording().expect("paused");
    rig.outputs.stop_recording().expect("the recording stops");
    let pipeline = lock(&rig.outputs.outputs);
    let pause = &pipeline.pipeline.as_ref().expect("still runs").pause;
    assert!(
        pause.spans().iter().all(|span| span.end.is_some()),
        "no pause is left open: {:?}",
        pause.spans()
    );
}

#[test]
fn a_pipeline_that_ended_or_whose_settings_changed_is_opened_again() {
    let rig = Rig::new();
    *rig.launcher.encoding.fail_after.lock().unwrap() = Some(GOP);
    rig.outputs.start_clipping().expect("clips start");
    assert!(matches!(rig.outputs.keep_clipping(false), Ok(true)));
    assert_eq!(rig.launches(), 1, "a running pipeline is left alone");
    rig.launcher.capture.feed(GOP + 8);
    wait_until("the pipeline to end", || {
        lock(&rig.outputs.outputs)
            .pipeline
            .as_ref()
            .is_some_and(|pipeline| !pipeline.is_running())
    });
    *rig.launcher.encoding.fail_after.lock().unwrap() = None;
    assert!(matches!(rig.outputs.keep_clipping(false), Ok(true)));
    assert_eq!(rig.launches(), 2);
    assert!(matches!(rig.outputs.keep_clipping(true), Ok(true)));
    assert_eq!(rig.launches(), 3);

    // A recording keeps the pipeline it started with.
    rig.record();
    assert!(matches!(rig.outputs.keep_clipping(true), Ok(false)));
    assert_eq!(rig.launches(), 4);
}

#[test]
fn clips_are_refused_without_an_encoder_that_switches_its_rate() {
    let rig = Rig::over(FakeLauncher::that_never_switches(None));
    let refused = rig.outputs.start_clipping();
    assert!(
        matches!(&refused, Err(OutputError::Unavailable(reason)) if reason == CLIPS_NEED_H264),
        "{refused:?}"
    );
    assert_eq!(rig.launches(), 0);
    // It is off: a recording that stops takes its pipeline with it.
    assert!(!lock(&rig.outputs.outputs).clipping);
}

#[test]
fn a_refused_start_leaves_the_clips_on() {
    let rig = Rig::new();
    rig.outputs.start_clipping().expect("clips start");
    let refused = rig
        .outputs
        .start_stream(None, |_| Err(StreamingError::AlreadyStreaming));
    assert!(refused.is_err());
    rig.fills(30);
    assert!(rig.replay.status().span > Duration::ZERO);
}

/// Clips over a launcher that says when its settings changed, one second
/// of them held.
fn holding() -> (Rig, usize) {
    let launcher = FakeLauncher::new(VideoCodec::H264);
    *launcher.changed.lock().unwrap() = Some((false, false));
    let rig = Rig::over(launcher);
    rig.outputs.start_clipping().expect("clips start");
    assert_eq!(rig.launcher.capture.feed(25), 25);
    wait_until("25 packets held", || rig.replay.status().packets == 25);
    (rig, 25)
}

#[test]
fn a_recording_joins_the_clips_and_the_seconds_held_stay() {
    let (rig, held) = holding();
    rig.record();
    assert_eq!(rig.launches(), 1, "the same pipeline goes on");
    assert_eq!(rig.replay.status().packets, held, "nothing was let go");
    assert_eq!(rig.launcher.capture.feed(3), 3);
    wait_until("the next frames held", || {
        rig.replay.status().packets == held + 3
    });
    assert_eq!(rig.save().samples, 28, "from before the start to now");
    let report = rig.outputs.stop_recording().expect("the recording stops");
    assert_eq!(report.state, RecordingState::Stopped, "{report:?}");
    assert!(
        rig.muxing.len(0) <= 3,
        "the file holds nothing from before its start"
    );
    assert_eq!(rig.launches(), 1);
}

#[test]
fn a_stream_joins_the_clips_and_a_refused_one_gives_the_encoder_back() {
    let (rig, held) = holding();
    let live = ProgramRate::Stream { max_kbps: None };
    // The encoder answers a switch as it takes a frame.
    let feeding = |rig: &Rig, start: &mut dyn FnMut()| {
        let done = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|scope| {
            let (done, capture) = (&done, &rig.launcher.capture);
            scope.spawn(move || {
                while !done.load(std::sync::atomic::Ordering::Acquire) {
                    capture.feed(1);
                    std::thread::sleep(Duration::from_millis(5));
                }
            });
            start();
            done.store(true, std::sync::atomic::Ordering::Release);
        });
    };
    let rate = || lock(&rig.outputs.outputs).rate.map(|(rate, _)| rate);
    feeding(&rig, &mut || {
        let refused = rig
            .outputs
            .start_stream(None, |_| Err(StreamingError::AlreadyStreaming));
        assert!(refused.is_err());
        assert_eq!(rate(), Some(ProgramRate::Recording), "switched back");
    });
    assert!(rig.replay.status().packets >= held);

    let service = streaming(Arc::new(LaneTransport::default()));
    feeding(&rig, &mut || {
        rig.outputs
            .start_stream(None, |layout| service.start(vec![target()], layout))
            .expect("the stream starts");
        assert_eq!(rate(), Some(live));
    });
    assert_eq!(rig.launches(), 1, "the same pipeline goes on");
    assert!(rig.replay.status().packets >= held, "nothing was let go");
    rig.outputs.stop_stream().expect("the stream stops");
    assert_eq!(rate(), Some(ProgramRate::Recording));
    assert_eq!(rig.launches(), 1);
}

#[test]
fn a_start_after_a_changed_setting_opens_a_pipeline_of_its_own() {
    for changed in [(true, false), (false, true)] {
        let (rig, _) = holding();
        *rig.launcher.changed.lock().unwrap() = Some(changed);
        rig.record();
        assert_eq!(rig.launches(), 2, "{changed:?}");
    }
}

#[test]
fn the_clips_follow_changed_tracks_and_ignore_settings_that_change_nothing() {
    let (rig, held) = holding();
    assert!(matches!(rig.outputs.keep_clipping(true), Ok(true)));
    assert_eq!(rig.launches(), 1, "the same picture");
    assert_eq!(rig.replay.status().packets, held);
    *rig.launcher.changed.lock().unwrap() = Some((false, true));
    assert!(matches!(rig.outputs.keep_clipping(false), Ok(true)));
    assert_eq!(rig.launches(), 2, "other tracks");
    *rig.launcher.changed.lock().unwrap() = Some((true, false));
    assert!(matches!(rig.outputs.keep_clipping(false), Ok(true)));
    assert_eq!(rig.launches(), 2, "the picture waits for its settings");
    assert!(matches!(rig.outputs.keep_clipping(true), Ok(true)));
    assert_eq!(rig.launches(), 3);
}
