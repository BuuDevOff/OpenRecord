//! Replay and Screenshot in a headless window (ADR-0040): disabled with
//! their reason without a service, and with one, a press from the mouse
//! or the keyboard saves once, the status line says the file's name and
//! offers "Show in folder".

use std::sync::atomic::Ordering;
use std::sync::Arc;

use gpui::{Modifiers, VisualTestContext};
use openrecord_application::ports::clips::{ClipState, ClipStatus};
use openrecord_application::ports::recorder::Recorder;
use openrecord_application::services::screenshot::ScreenshotError;

use super::capture::NOTE_FOR;
use super::controls::{
    OutputControls, IDLE_OUTPUTS, IDLE_STATUS, REPLAY_UNWIRED, SAVED_MISSING, SCREENSHOT_UNWIRED,
};
use super::media_fakes::{
    file, frames, open, press, FakeOpener, FakeRecorder, FakeReplay, FakeScreenshot, Opened,
};
use super::ProductionView;
use crate::locale::say;
use crate::media::MediaServices;

/// The controls as the view shows them now.
fn controls(
    view: &gpui::Entity<ProductionView>,
    cx: &mut VisualTestContext,
) -> OutputControls<'static> {
    view.read_with(cx, |view, cx| {
        let shown = view
            .capture
            .controls(super::capture::wired(cx.try_global()));
        OutputControls {
            replay: shown.replay,
            screenshot: shown.screenshot,
            note: shown.note,
            follow_up: None,
            idle: shown.idle,
            saving: shown.saving,
            clips: shown.clips,
        }
    })
}

/// Move the focus to Replay, as the keyboard does.
fn focus_replay(view: &gpui::Entity<ProductionView>, cx: &mut VisualTestContext) {
    press(cx, "tab");
    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.transport.replay.focus(window, cx));
    });
    frames(cx, 1);
}

/// Click the element drawn with `selector`.
fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    frames(cx, 2);
}

#[test]
fn without_their_services_replay_and_screenshot_keep_their_reasons() {
    let Opened { mut cx, view } = open(MediaServices::none(), None);
    let shown = controls(&view, &mut cx);
    assert_eq!(shown.replay.reason.as_deref(), Some(say(REPLAY_UNWIRED)));
    assert_eq!(
        shown.screenshot.reason.as_deref(),
        Some(say(SCREENSHOT_UNWIRED))
    );
    assert_eq!(shown.idle, IDLE_STATUS);
    // A press from the keyboard or the mouse does nothing.
    focus_replay(&view, &mut cx);
    press(&mut cx, "enter");
    click(&mut cx, "screenshot");
    assert_eq!(controls(&view, &mut cx).note, None);
}

#[test]
fn enter_on_replay_saves_once_and_says_where_it_went() {
    let saved = file("Replay 2026-12-22 14-03-05.mkv");
    let replay = FakeReplay::answering(Ok(saved.clone()));
    let opener = Arc::new(FakeOpener::default());
    let media = MediaServices {
        replay: Some(Arc::clone(&replay) as _),
        opener: Arc::clone(&opener) as _,
        ..MediaServices::none()
    };
    let Opened { mut cx, view } = open(media, None);
    let shown = controls(&view, &mut cx);
    assert_eq!(shown.replay.reason, None, "Replay can be pressed");
    assert_eq!(
        shown.screenshot.reason.as_deref(),
        Some(say(SCREENSHOT_UNWIRED)),
        "Screenshot keeps its reason"
    );

    focus_replay(&view, &mut cx);
    press(&mut cx, "enter");
    assert_eq!(replay.saves(), 1);
    let shown = controls(&view, &mut cx);
    assert_eq!(
        shown.note.as_deref(),
        Some("Replay saved as Replay 2026-12-22 14-03-05.mkv.")
    );
    // The focus stays on Replay; the follow-up is the next Tab stop.
    assert!(cx.update(|window, cx| {
        view.read_with(cx, |view, _| view.transport.replay.is_focused(window))
    }));
    assert!(cx.debug_bounds("show-saved").is_some(), "Show in folder");

    // The fake's file is not on disk: the line says it was moved.
    click(&mut cx, "show-saved");
    assert_eq!(opener.files(), Vec::<std::path::PathBuf>::new());
    assert_eq!(
        controls(&view, &mut cx).note.as_deref(),
        Some(say(SAVED_MISSING))
    );
}

#[test]
fn show_in_folder_opens_the_saved_file_when_it_is_there() {
    let dir = std::env::temp_dir().join(format!("openrecord-ui-capture-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a temporary folder");
    let saved = dir.join("Screenshot 2026-12-22 14-03-05.png");
    std::fs::write(&saved, b"png").expect("a temporary file");
    let shot = FakeScreenshot::saving(saved.clone());
    let opener = Arc::new(FakeOpener::default());
    let media = MediaServices {
        screenshot: Some(Arc::clone(&shot) as _),
        opener: Arc::clone(&opener) as _,
        ..MediaServices::none()
    };
    let Opened { mut cx, view } = open(media, None);
    click(&mut cx, "screenshot");
    assert_eq!(shot.takes(), 1);
    assert_eq!(
        controls(&view, &mut cx).note.as_deref(),
        Some("Screenshot saved as Screenshot 2026-12-22 14-03-05.png.")
    );
    // The pointer still rests on Screenshot: the line keeps the save and
    // offers its folder.
    click(&mut cx, "show-saved");
    assert_eq!(opener.files(), vec![saved]);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_failed_screenshot_says_why_and_offers_nothing() {
    let shot = FakeScreenshot::failing(ScreenshotError::NoFrame);
    let media = MediaServices {
        screenshot: Some(Arc::clone(&shot) as _),
        ..MediaServices::none()
    };
    let Opened { mut cx, view } = open(media, None);
    click(&mut cx, "screenshot");
    assert_eq!(
        controls(&view, &mut cx).note.as_deref(),
        Some(
            "Could not save the screenshot: There is no program picture to save yet: it is \
             taken from the preview of the PC canvas, so turn that on and keep it in view."
        )
    );
    assert!(cx.debug_bounds("show-saved").is_none());
    // A second press tries again.
    click(&mut cx, "screenshot");
    assert_eq!(shot.takes(), 2);
}

#[test]
fn a_failed_replay_says_why() {
    let replay = FakeReplay::answering(Err(
        "The replay buffer holds nothing to save yet.".to_owned()
    ));
    let media = MediaServices {
        replay: Some(Arc::clone(&replay) as _),
        ..MediaServices::none()
    };
    let Opened { mut cx, view } = open(media, None);
    click(&mut cx, "replay");
    assert_eq!(replay.saves(), 1);
    assert_eq!(
        controls(&view, &mut cx).note.as_deref(),
        Some("Could not save the replay: The replay buffer holds nothing to save yet.")
    );
}

#[test]
fn record_takes_the_status_line_back_from_a_save() {
    let recorder = FakeRecorder::ready();
    let replay = FakeReplay::answering(Ok(file("Replay.mkv")));
    let shot = FakeScreenshot::saving(file("Shot.png"));
    let media = MediaServices {
        replay: Some(Arc::clone(&replay) as _),
        screenshot: Some(Arc::clone(&shot) as _),
        ..MediaServices::none()
    };
    let Opened { mut cx, view } = open(media, Some(Arc::clone(&recorder) as Arc<dyn Recorder>));
    assert_eq!(controls(&view, &mut cx).idle, IDLE_OUTPUTS);
    click(&mut cx, "replay");
    assert!(controls(&view, &mut cx).note.is_some());
    click(&mut cx, "record");
    assert_eq!(recorder.starts.load(Ordering::SeqCst), 1);
    assert_eq!(controls(&view, &mut cx).note, None);
}

#[test]
fn a_saves_note_gives_the_line_back_after_a_while() {
    let replay = FakeReplay::answering(Ok(file("Replay.mkv")));
    let media = MediaServices {
        replay: Some(Arc::clone(&replay) as _),
        ..MediaServices::none()
    };
    let Opened { mut cx, view } = open(media, None);
    click(&mut cx, "replay");
    assert!(controls(&view, &mut cx).note.is_some());
    assert!(cx.debug_bounds("show-saved").is_some());
    // Just before the note's time is up it is still there.
    cx.executor()
        .advance_clock(NOTE_FOR.saturating_sub(std::time::Duration::from_millis(100)));
    frames(&mut cx, 1);
    assert!(controls(&view, &mut cx).note.is_some());
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(200));
    frames(&mut cx, 2);
    assert_eq!(controls(&view, &mut cx).note, None);
    assert!(cx.debug_bounds("show-saved").is_none());
}

/// Clips that stand where the test says.
struct FakeClips(std::sync::Mutex<ClipState>);

impl ClipStatus for FakeClips {
    fn state(&self) -> ClipState {
        self.0.lock().unwrap().clone()
    }
}

/// Let the view's next sample run and draw.
fn sampled(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(super::SAMPLE_PERIOD * 2);
    frames(cx, 2);
}

#[test]
fn replay_carries_a_sign_while_clips_are_kept_without_a_recording() {
    let clips = Arc::new(FakeClips(std::sync::Mutex::new(ClipState::Off)));
    let media = MediaServices {
        replay: Some(FakeReplay::answering(Ok(file("Replay.mp4"))) as _),
        clips: Some(Arc::clone(&clips) as _),
        ..MediaServices::none()
    };
    let Opened { mut cx, view } = open(media, None);
    sampled(&mut cx);
    assert!(cx.debug_bounds("clips-sign").is_none(), "nothing while off");

    *clips.0.lock().unwrap() = ClipState::On;
    sampled(&mut cx);
    assert_eq!(controls(&view, &mut cx).clips, ClipState::On);
    let sign = cx.debug_bounds("clips-sign").expect("a sign while on");
    let button = cx.debug_bounds("replay").expect("Replay is drawn");
    assert!(button.contains(&sign.center()), "it sits on Replay");

    // It says why when nothing is kept, and Replay can still be pressed.
    let why = ClipState::Waiting("Clips could not start.".to_owned());
    *clips.0.lock().unwrap() = why.clone();
    sampled(&mut cx);
    assert!(cx.debug_bounds("clips-sign").is_some());
    let shown = controls(&view, &mut cx);
    assert_eq!((shown.clips, shown.replay.reason), (why, None));
}
