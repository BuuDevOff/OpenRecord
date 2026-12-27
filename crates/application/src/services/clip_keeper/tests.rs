//! The keeper follows the switch, the settings and the pipeline.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::in_memory::InMemoryPreferencesStore;
use crate::ports::encoding::{QualityPreset, RateControlModeKind, VideoCodec};
use crate::ports::muxing::MuxingPort;
use crate::services::program_output::fakes::{wait_until, FakeLauncher, KeepingMuxing};
use crate::services::program_output::{ProgramLauncher, CLIPS_NEED_H264};

const EVERY: Duration = Duration::from_millis(5);

fn keeping(
    launcher: FakeLauncher,
) -> (Arc<FakeLauncher>, Arc<InMemoryPreferencesStore>, ClipKeeper) {
    keeping_while(launcher, || true)
}

fn keeping_while(
    launcher: FakeLauncher,
    open: impl Fn() -> bool + Send + 'static,
) -> (Arc<FakeLauncher>, Arc<InMemoryPreferencesStore>, ClipKeeper) {
    let launcher = Arc::new(launcher);
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
        Arc::new(KeepingMuxing::default()) as Arc<dyn MuxingPort>,
    ));
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let keeper = ClipKeeper::retrying(outputs, Arc::clone(&preferences) as _, open, EVERY, EVERY);
    (launcher, preferences, keeper)
}

#[test]
fn the_switch_turns_the_clips_on_and_off_and_nothing_runs_before_it() {
    let (launcher, preferences, keeper) = keeping(FakeLauncher::new(VideoCodec::H264));
    let status = keeper.status();
    std::thread::sleep(EVERY * 6);
    assert_eq!(status.state(), ClipState::Off);
    assert_eq!(launcher.launches().len(), 0, "nothing is captured unasked");

    preferences.save_clipping(true).unwrap();
    wait_until("the clips to run", || status.state() == ClipState::On);
    assert_eq!(launcher.launches().len(), 1);
    preferences.save_clipping(false).unwrap();
    wait_until("the clips to stop", || status.state() == ClipState::Off);
    assert_eq!(launcher.capture.feed(1), 0, "the capture stopped");
}

#[test]
fn no_clip_is_kept_while_the_app_stays_closed() {
    let open = Arc::new(AtomicBool::new(false));
    let reads = Arc::clone(&open);
    let (launcher, preferences, keeper) =
        keeping_while(FakeLauncher::new(VideoCodec::H264), move || {
            reads.load(Ordering::SeqCst)
        });
    let status = keeper.status();
    preferences.save_clipping(true).unwrap();
    std::thread::sleep(EVERY * 6);
    assert_eq!(status.state(), ClipState::Off);
    assert_eq!(launcher.launches().len(), 0);

    open.store(true, Ordering::SeqCst);
    wait_until("the clips to run", || status.state() == ClipState::On);
    open.store(false, Ordering::SeqCst);
    wait_until("the clips to stop", || status.state() == ClipState::Off);
}

#[test]
fn changed_encoder_settings_open_the_pipeline_again_once() {
    let (launcher, preferences, keeper) = keeping(FakeLauncher::new(VideoCodec::H264));
    let status = keeper.status();
    preferences.save_clipping(true).unwrap();
    wait_until("the clips to run", || status.state() == ClipState::On);
    preferences
        .save_output_video(OutputVideoSettings {
            rate_control: RateControlModeKind::Cbr,
            bitrate_kbps: 9_000,
            peak_kbps: 9_000,
            quality: 23,
            keyframe_seconds: 2,
            b_frames: 0,
            low_latency: true,
            preset: QualityPreset::Balanced,
        })
        .unwrap();
    wait_until("a new pipeline", || launcher.launches().len() == 2);
    std::thread::sleep(EVERY * 6);
    assert_eq!(launcher.launches().len(), 2, "once per change");
}

#[test]
fn what_stops_the_clips_is_said_and_they_are_tried_again() {
    let (_launcher, preferences, keeper) = keeping(FakeLauncher::that_never_switches(None));
    let status = keeper.status();
    preferences.save_clipping(true).unwrap();
    wait_until("the reason", || {
        status.state() == ClipState::Waiting(CLIPS_NEED_H264.to_owned())
    });
    preferences.save_clipping(false).unwrap();
    wait_until("off", || status.state() == ClipState::Off);
}

#[test]
fn dropping_the_keeper_stops_the_capture() {
    let (launcher, preferences, keeper) = keeping(FakeLauncher::new(VideoCodec::H264));
    let status = keeper.status();
    preferences.save_clipping(true).unwrap();
    wait_until("the clips to run", || status.state() == ClipState::On);
    drop(keeper);
    assert_eq!(launcher.capture.feed(1), 0);
}
