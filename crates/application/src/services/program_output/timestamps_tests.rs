//! The timestamp guard of a recording on the program pipeline (ADR-0100,
//! TASK.md 7.6): a packet that repeats the previous one's time is left
//! out with the pictures up to the next keyframe, the recording reads the
//! count while it runs and its report keeps it, and the recording still
//! stops healthy.

use std::sync::Arc;

use openrecord_domain::recording::RecordingState;

use super::fakes::{wait_until, FakeLauncher, KeepingMuxing, GOP};
use super::*;
use crate::ports::encoding::VideoCodec;

fn outputs(launcher: &Arc<FakeLauncher>, muxing: &Arc<KeepingMuxing>) -> ProgramOutputs {
    ProgramOutputs::new(
        Arc::clone(launcher) as Arc<dyn ProgramLauncher>,
        Arc::clone(muxing) as Arc<dyn MuxingPort>,
    )
}

fn record(outputs: &ProgramOutputs) -> RecordingClock {
    outputs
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

#[test]
fn a_repeated_time_is_left_out_and_counted_without_failing_the_recording() {
    let launcher = Arc::new(FakeLauncher::new(VideoCodec::H264));
    // Frame 5 repeats frame 4's time, as a broken encoder or rebase does.
    *launcher.encoding.repeat_time_at.lock().unwrap() = Some(5);
    let muxing = Arc::new(KeepingMuxing::default());
    let outputs = outputs(&launcher, &muxing);
    let clock = record(&outputs);
    assert!(clock.timestamps().clean());

    let frames = GOP * 2;
    assert_eq!(launcher.capture.feed(frames), frames);
    // Frame 5, then 6 to 14 (they may reference it) until the keyframe at
    // 15: ten packets out of the file.
    wait_until("the packets after the keyframe", || muxing.len(0) == 20);
    let live = clock.timestamps();
    assert_eq!(live.decode_not_increasing, 1);
    assert_eq!(live.awaiting_keyframe, 9);
    assert_eq!(live.rejected(), 10);

    let report = outputs.stop_recording().expect("the recording stops");
    assert_eq!(report.state, RecordingState::Stopped);
    assert!(matches!(report.mux.exit, MuxLoopExit::Finished(_)));
    assert_eq!(report.sent, 30);
    assert_eq!(report.mux.packets_written, 20);
    // The live read is brought up to date at each anomaly, the report
    // once more when the muxer finishes: the counts are the same.
    assert_eq!(report.timestamps.decode_not_increasing, 1);
    assert_eq!(report.timestamps.awaiting_keyframe, 9);
    assert_eq!(report.timestamps.rejected(), live.rejected());
    assert_eq!(report.timestamps.gaps, 0);
    let file = muxing.file(0);
    let times: Vec<i64> = file.iter().map(|&(time, _)| time).collect();
    let expected: Vec<i64> = (0..5).chain(15..30).collect();
    assert_eq!(times, expected);
    assert!(file[5].1, "the video resumes at a keyframe");
}

#[test]
fn a_recording_in_order_reports_clean_timestamps() {
    let launcher = Arc::new(FakeLauncher::new(VideoCodec::H264));
    let muxing = Arc::new(KeepingMuxing::default());
    let outputs = outputs(&launcher, &muxing);
    let clock = record(&outputs);
    assert_eq!(launcher.capture.feed(GOP), GOP);
    wait_until("every packet", || muxing.len(0) == 15);
    let report = outputs.stop_recording().expect("the recording stops");
    assert_eq!(report.state, RecordingState::Stopped);
    assert!(report.timestamps.clean());
    assert_eq!(report.timestamps.rejected(), 0);
    assert_eq!(report.timestamps.gaps + report.timestamps.drift_episodes, 0);
    assert!(clock.timestamps().clean());
}
