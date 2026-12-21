//! The program pipeline's pacing counters while it runs (ADR-0132).

use super::fakes::{wait_until, FakeLauncher};
use super::{ProgramLauncher, ProgramRate};
use crate::ports::encoding::VideoCodec;

#[test]
fn a_running_pipeline_shows_its_pacing_counters_and_lost_frames() {
    let launcher = FakeLauncher::new(VideoCodec::H264);
    let pipeline = launcher.launch(ProgramRate::Recording).unwrap();
    assert_eq!(pipeline.pacing_metrics().frames_in, 0);

    assert_eq!(launcher.capture.feed(12), 12);
    // The fake encoder is low latency: each frame is presented on arrival.
    wait_until("twelve frames presented", || {
        pipeline.pacing_metrics().frames_presented == 12
    });
    let live = pipeline.pacing_metrics();
    assert_eq!(live.frames_in, 12);
    assert_eq!(live.frames_lost(), 0);
    assert_eq!(pipeline.frames_lost_so_far(), 0);

    let report = pipeline.stop();
    assert_eq!(report.canvas.pacing, live);
}
