//! The keeper follows the switch, the settings and the pipeline.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use super::*;
use openrecord_domain::canvas::{CanvasSetup, ConfiguredCanvas};
use openrecord_domain::ids::CanvasId;

use crate::in_memory::InMemoryPreferencesStore;
use crate::ports::clip_book::ClipBook;
use crate::ports::encoding::{QualityPreset, RateControlModeKind, VideoCodec};
use crate::ports::muxing::MuxingPort;
use crate::ports::preferences::{ClipCanvases, ClipPreferences};
use crate::services::multi_canvas::CanvasRefusal;
use crate::services::program_output::fakes::{wait_until, FakeLauncher, KeepingMuxing};
use crate::services::program_output::{ProgramLauncher, CLIPS_NEED_H264};
use crate::stand_ins::{InMemoryClipBook, InMemoryFrontPrograms};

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
    keeping_with(launcher, None, open)
}

fn keeping_with(
    launcher: FakeLauncher,
    games: Option<Arc<GameWatch>>,
    open: impl Fn() -> bool + Send + 'static,
) -> (Arc<FakeLauncher>, Arc<InMemoryPreferencesStore>, ClipKeeper) {
    let launcher = Arc::new(launcher);
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
        Arc::new(KeepingMuxing::default()) as Arc<dyn MuxingPort>,
    ));
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let keeper = ClipKeeper::retrying(
        outputs,
        None,
        Arc::clone(&preferences) as _,
        games,
        open,
        EVERY,
        EVERY,
    );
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
fn a_game_starts_the_clips_and_closing_it_stops_them_when_asked() {
    let front = Arc::new(InMemoryFrontPrograms::default());
    let book = Arc::new(InMemoryClipBook::default());
    let games = GameWatch::new(Arc::clone(&front) as _, Arc::clone(&book) as _);
    let (launcher, preferences, keeper) = keeping_with(
        FakeLauncher::new(VideoCodec::H264),
        Some(Arc::new(games)),
        || true,
    );
    let status = keeper.status();
    front.show("hades2.exe");
    std::thread::sleep(EVERY * 6);
    assert_eq!(status.state(), ClipState::Off, "off by default");
    assert_eq!(book.programs().len(), 0, "nobody asked to look");

    let with_games = |on| {
        preferences
            .save_clip_preferences(&ClipPreferences {
                with_games: on,
                ..ClipPreferences::default()
            })
            .unwrap();
    };
    with_games(true);
    wait_until("the clips to run", || status.state() == ClipState::On);
    front.leave();
    std::thread::sleep(EVERY * 6);
    assert_eq!(status.state(), ClipState::On, "the game is still open");
    front.close();
    wait_until("the clips to stop", || status.state() == ClipState::Off);
    front.show("vlc.exe");
    std::thread::sleep(EVERY * 6);
    assert_eq!(status.state(), ClipState::Off, "no game");
    assert_eq!(launcher.launches().len(), 1);

    // The user turns the clips of this game off.
    front.show("hades2.exe");
    wait_until("the clips to run", || status.state() == ClipState::On);
    status.skip_game();
    wait_until("the clips to stop", || status.state() == ClipState::Off);
    std::thread::sleep(EVERY * 6);
    assert_eq!(status.state(), ClipState::Off, "until it closes");

    // The switch keeps them whatever is open.
    preferences.save_clipping(true).unwrap();
    wait_until("the clips to run", || status.state() == ClipState::On);
    with_games(false);
    std::thread::sleep(EVERY * 6);
    assert_eq!(status.state(), ClipState::On);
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

/// The standard set, its Mobile canvas on outputs of its own.
struct Beside {
    set: std::sync::Mutex<CanvasSet>,
    mobile: Arc<ProgramOutputs>,
}

impl crate::services::multi_canvas::CanvasOutputs for Beside {
    fn canvas_set(&self) -> Option<CanvasSet> {
        Some(self.set.lock().unwrap().clone())
    }

    fn primary(&self) -> Option<CanvasId> {
        let set = self.set.lock().unwrap();
        let first = set.enabled().next().map(ConfiguredCanvas::id);
        first
    }

    fn outputs(&self, _canvas: CanvasId) -> Result<Arc<ProgramOutputs>, CanvasRefusal> {
        Ok(Arc::clone(&self.mobile))
    }
}

fn outputs_of(launcher: &Arc<FakeLauncher>) -> Arc<ProgramOutputs> {
    Arc::new(ProgramOutputs::new(
        Arc::clone(launcher) as Arc<dyn ProgramLauncher>,
        Arc::new(KeepingMuxing::default()) as Arc<dyn MuxingPort>,
    ))
}

#[test]
fn the_canvases_chosen_are_kept_each_on_its_own_pipeline() {
    let launchers = [(), ()].map(|()| Arc::new(FakeLauncher::new(VideoCodec::H264)));
    let [program, mobile] = &launchers;
    let beside = Arc::new(Beside {
        set: std::sync::Mutex::new(CanvasSet::standard()),
        mobile: outputs_of(mobile),
    });
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let choose = |canvases| {
        preferences
            .save_clip_preferences(&ClipPreferences {
                canvases,
                ..ClipPreferences::default()
            })
            .unwrap();
    };
    let keeper = ClipKeeper::retrying(
        outputs_of(program),
        Some(ClipsBeside {
            canvases: Arc::clone(&beside) as _,
            hook: None,
        }),
        Arc::clone(&preferences) as _,
        None,
        || true,
        EVERY,
        EVERY,
    );
    let status = keeper.status();
    let launched = || {
        launchers
            .each_ref()
            .map(|launcher| launcher.launches().len())
    };

    preferences.save_clipping(true).unwrap();
    wait_until("the clips to run", || status.state() == ClipState::On);
    std::thread::sleep(EVERY * 6);
    assert_eq!(launched(), [1, 0], "one encoder unless asked for two");
    assert!(beside.mobile.replay().is_none());

    choose(ClipCanvases::Both);
    wait_until("both", || launched() == [1, 1]);
    assert!(beside.mobile.replay().is_some());
    choose(ClipCanvases::Mobile);
    wait_until("the program to stop", || program.capture.feed(1) == 0);
    assert_eq!(launched(), [1, 1], "the Mobile clips went on");
    assert_eq!(status.state(), ClipState::On);

    // Without its canvas there is nothing to clip, and the reason is told.
    let mut pc_only = CanvasSet::standard();
    pc_only.apply_setup(CanvasSetup::PcOnly).unwrap();
    *beside.set.lock().unwrap() = pc_only;
    wait_until("the reason", || {
        status.state() == ClipState::Waiting(NO_MOBILE_CANVAS.to_owned())
    });
    assert_eq!(mobile.capture.feed(1), 0, "its capture stopped");
    assert!(beside.mobile.replay().is_none(), "its memory is given back");
}
