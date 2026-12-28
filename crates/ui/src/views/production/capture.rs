//! Replay and Screenshot in the view (`TASK.md` 8.7): a press saves the
//! replay buffer (ADR-0121) or the program's latest frame (ADR-0122) on
//! the background executor, and the status line then says the file's
//! name with "Show in folder", or why nothing was saved.
//!
//! Each control works only when its service is in
//! [`crate::media::MediaServices`]; without one it stays disabled and
//! says why, as before. One save of each kind runs at a time; the control
//! is disabled meanwhile. What a save said stays on the status line for
//! [`NOTE_FOR`], or until the next save, Record or Go Live, so that the
//! recorder's and the stream's own sentences (a low disk, a stop on its
//! own) come back. Nothing here logs a path.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{App, Context};
use openrecord_application::ports::clip_notice::ClipNews;
use openrecord_application::ports::clips::ClipState;
use openrecord_application::ports::preferences::ClipLength;

use super::controls::{Capture, OutputControls, RecordFollowUp, SAVED_MISSING};
use super::hotkeys::BackgroundShortcuts;
use super::ProductionView;
use crate::locale::{say, service_words, Key, Sentence};
use crate::native::notifications::{self, Notification, NotificationTone};
use crate::native::BackgroundEvent;
use crate::services::UiServices;
use crate::views::settings::telemetry_consent::access_closed;

/// How long the status line keeps what a save said.
pub(super) const NOTE_FOR: Duration = Duration::from_secs(10);

/// How long the keeper may take to follow the switch of the clips.
const SWITCH_SETTLES: Duration = Duration::from_secs(3);

/// Replay and Screenshot as the view knows them.
#[derive(Debug, Default)]
pub(super) struct CaptureState {
    /// A replay save runs.
    replay_pending: bool,
    /// A screenshot save runs.
    screenshot_pending: bool,
    /// What the last save said.
    note: Option<Sentence>,
    /// "Show in folder" for the file the last save wrote.
    follow_up: Option<RecordFollowUp>,
    /// Counts the notes, so that an expiry meant for an older one leaves
    /// a newer one alone.
    notes: u64,
    /// Where the clips kept without a recording stand (ADR-0364).
    clips: ClipState,
    /// The switch of the clips was just turned to this: what the keeper
    /// said before it read the choice is not shown.
    switched: Option<(bool, Instant)>,
}

impl CaptureState {
    fn pending_mut(&mut self, capture: Capture) -> &mut bool {
        match capture {
            Capture::Replay => &mut self.replay_pending,
            Capture::Screenshot => &mut self.screenshot_pending,
        }
    }

    /// Begin a save of `capture`. Returns `false` when one already runs.
    pub(super) fn begin(&mut self, capture: Capture) -> bool {
        let pending = self.pending_mut(capture);
        if *pending {
            return false;
        }
        *pending = true;
        true
    }

    /// The save of `capture` wrote `result`'s file, or failed for its
    /// reason. Returns the note's number, for [`Self::expire`].
    pub(super) fn finish(&mut self, capture: Capture, result: Result<PathBuf, String>) -> u64 {
        *self.pending_mut(capture) = false;
        self.notes += 1;
        match result {
            Ok(path) => {
                self.note = Some(capture.saved(&path));
                self.follow_up = Some(RecordFollowUp::ShowSaved(path));
            }
            Err(reason) => {
                self.note = Some(capture.failed(&reason));
                self.follow_up = None;
            }
        }
        self.notes
    }

    /// Drop the note numbered `note` if it is still the one shown.
    /// Returns whether something was dropped.
    pub(super) fn expire(&mut self, note: u64) -> bool {
        note == self.notes && self.clear()
    }

    /// "Show in folder" did not find `path`. Returns the new note's
    /// number, or `None` when what is shown did not change.
    pub(super) fn missing(&mut self, path: &Path) -> Option<u64> {
        if !matches!(&self.follow_up, Some(RecordFollowUp::ShowSaved(saved)) if saved == path) {
            return None;
        }
        self.follow_up = None;
        self.note = Some(SAVED_MISSING.into());
        self.notes += 1;
        Some(self.notes)
    }

    /// Say `said`. Returns the note's number, for [`Self::expire`].
    fn tell(&mut self, said: Sentence) -> u64 {
        self.follow_up = None;
        self.note = Some(said);
        self.notes += 1;
        self.notes
    }

    /// Drop what the last save said: a Record or Go Live press takes the
    /// line back. Returns whether something was shown.
    pub(super) fn clear(&mut self) -> bool {
        self.follow_up = None;
        self.note.take().is_some()
    }

    /// Take where the clips stand. Returns whether it changed.
    pub(super) fn apply_clips(&mut self, clips: ClipState) -> bool {
        if let Some((on, at)) = self.switched {
            if (clips != ClipState::Off) != on && at.elapsed() < SWITCH_SETTLES {
                return false;
            }
            self.switched = None;
        }
        let changed = self.clips != clips;
        self.clips = clips;
        changed
    }

    /// The switch was turned `on` or off: shown at once.
    fn clips_switched(&mut self, on: bool) {
        self.clips = if on { ClipState::On } else { ClipState::Off };
        self.switched = Some((on, Instant::now()));
    }

    /// The controls for `wired` (whether a service stands behind Replay,
    /// then Screenshot). Cheap: the texts are static or kept.
    pub(super) fn controls(&self, wired: [bool; 2]) -> OutputControls<'_> {
        OutputControls::new(
            wired,
            [self.replay_pending, self.screenshot_pending],
            self.note.as_ref().map(|note| note.said().into()),
            self.follow_up.as_ref(),
        )
        .with_clips(self.clips.clone())
    }

    /// "Show in folder" for the last save, while its note is shown.
    pub(super) fn follow_up(&self) -> Option<&RecordFollowUp> {
        self.note.as_ref().and(self.follow_up.as_ref())
    }
}

/// What the notification centre keeps of a save (ADR-0206), also told
/// outside the window unless a notice over the game was `shown`: a replay
/// saved, by its file's name, or why it was not, with the reason to copy.
/// A screenshot says it on the status line only: it is taken while the
/// user looks.
pub(super) fn notification_of(
    capture: Capture,
    result: &Result<PathBuf, String>,
    shown: bool,
) -> Option<Notification> {
    if capture != Capture::Replay {
        return None;
    }
    let (notification, event) = match result {
        Ok(path) => (
            Notification::new(NotificationTone::Done, capture.saved(path).said())
                .with_body(say(Key::PanelReplayBody)),
            BackgroundEvent::ReplaySaved,
        ),
        Err(reason) => (
            Notification::new(NotificationTone::Failure, capture.failed(reason).said())
                .with_details(reason.clone()),
            BackgroundEvent::ReplayFailed,
        ),
    };
    Some(if shown {
        notification
    } else {
        notification.told_outside(event)
    })
}

/// What the notice over the game says of a save: never the file's name.
fn news_of(result: &Result<PathBuf, String>) -> ClipNews {
    match result {
        Ok(_) => ClipNews {
            saved: true,
            title: say(Key::PanelClipSaved).to_owned(),
            detail: String::new(),
        },
        Err(reason) => ClipNews {
            saved: false,
            title: say(Key::PanelClipNotSaved).to_owned(),
            detail: service_words(reason),
        },
    }
}

/// Whether Replay, then Screenshot, has a service behind it.
pub(super) fn wired(services: Option<&UiServices>) -> [bool; 2] {
    services.map_or([false, false], |services| {
        [
            services.media.replay.is_some(),
            services.media.screenshot.is_some(),
        ]
    })
}

impl ProductionView {
    /// Save a replay or a screenshot on the background executor. Does
    /// nothing without its service or while its last save runs.
    pub(super) fn run_capture(&mut self, capture: Capture, cx: &mut Context<'_, Self>) {
        self.save_capture(capture, ClipLength::Whole, cx);
    }

    /// [`Self::run_capture`] for a clip of `length`.
    pub(super) fn run_clip(&mut self, length: ClipLength, cx: &mut Context<'_, Self>) {
        self.save_capture(Capture::Replay, length, cx);
    }

    fn save_capture(&mut self, capture: Capture, length: ClipLength, cx: &mut Context<'_, Self>) {
        let media = &cx.global::<UiServices>().media;
        let save: Box<dyn FnOnce() -> Result<PathBuf, String> + Send> = match capture {
            Capture::Replay => {
                let Some(saver) = media.replay.clone() else {
                    return;
                };
                Box::new(move || saver.save(length))
            }
            Capture::Screenshot => {
                let Some(taker) = media.screenshot.clone() else {
                    return;
                };
                Box::new(move || {
                    taker
                        .take()
                        .map(|shot| shot.path)
                        .map_err(|error| error.to_string())
                })
            }
        };
        let feedback = (capture == Capture::Replay)
            .then(|| media.feedback.clone())
            .flatten();
        if !self.capture.begin(capture) {
            return;
        }
        self.request_redraw(cx);
        cx.spawn(async move |this, cx| {
            let (result, shown) = cx
                .background_executor()
                .spawn(async move {
                    let result = save();
                    let shown = feedback.is_some_and(|feedback| feedback.tell(&news_of(&result)));
                    (result, shown)
                })
                .await;
            this.update(cx, |view, cx| {
                if let Some(notification) = notification_of(capture, &result, shown) {
                    notifications::post(notification, cx);
                }
                let note = view.capture.finish(capture, result);
                view.request_redraw(cx);
                Self::expire_note(note, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Whether clips are kept ready without a recording, `None` where this
    /// build keeps none.
    pub(crate) fn clips_kept(&self, cx: &App) -> Option<bool> {
        cx.try_global::<UiServices>()?.media.clips.as_ref()?;
        Some(self.capture.clips != ClipState::Off)
    }

    #[allow(clippy::unused_self)] // A listener of the view, as its other switches.
    /// Turn the clips on or off as Settings > Recording does. Their state
    /// follows once the keeper read the choice.
    pub(super) fn switch_clips(&mut self, on: bool, cx: &mut Context<'_, Self>) {
        let services = cx.global::<UiServices>();
        let preferences = Arc::clone(&services.preferences);
        let clips = services.media.clips.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    // Those a game started stop too.
                    if let Some(clips) = clips.filter(|_| !on) {
                        clips.skip_game();
                    }
                    preferences.save_clipping(on)
                })
                .await;
            this.update(cx, |view, cx| match result {
                Ok(()) => {
                    if on {
                        BackgroundShortcuts::get(cx).update(cx, BackgroundShortcuts::set_clips);
                    }
                    view.capture.clips_switched(on);
                    view.request_redraw(cx);
                }
                Err(error) => notifications::post(
                    Notification::new(NotificationTone::Failure, say(Key::PanelClipsNotSaved))
                        .with_details(error.to_string()),
                    cx,
                ),
            })
            .ok();
        })
        .detach();
    }

    /// Save a clip, as the menu of the notification area asks.
    pub(crate) fn save_clip_from_area(&mut self, cx: &mut Context<'_, Self>) {
        if !access_closed(cx) {
            self.run_clip(ClipLength::Whole, cx);
        }
    }

    /// Turn the clips on or off, as the menu of the notification area asks.
    pub(crate) fn keep_clips_from_area(&mut self, on: bool, cx: &mut Context<'_, Self>) {
        if !access_closed(cx) {
            self.switch_clips(on, cx);
        }
    }

    /// Say `said` on the status line, for as long as what a save said.
    pub(super) fn tell_on_status_line(&mut self, said: Sentence, cx: &mut Context<'_, Self>) {
        let note = self.capture.tell(said);
        self.request_redraw(cx);
        Self::expire_note(note, cx);
    }

    /// Drop the note numbered `note` after [`NOTE_FOR`], unless a newer
    /// one replaced it meanwhile.
    fn expire_note(note: u64, cx: &mut Context<'_, Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NOTE_FOR).await;
            this.update(cx, |view, cx| {
                if view.capture.expire(note) {
                    view.request_redraw(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Show the saved file in its folder, once the background executor has
    /// found it there; a file gone is said on the status line.
    pub(super) fn show_saved(path: PathBuf, cx: &mut Context<'_, Self>) {
        cx.spawn(async move |this, cx| {
            let looked_up = path.clone();
            let exists = cx
                .background_executor()
                .spawn(async move { looked_up.is_file() })
                .await;
            this.update(cx, |view, cx| {
                if exists {
                    let opener = cx.global::<UiServices>().media.opener.clone();
                    opener.show_file(&path, cx);
                } else if let Some(note) = view.capture.missing(&path) {
                    view.request_redraw(cx);
                    Self::expire_note(note, cx);
                }
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::production::controls::{
        IDLE_OUTPUTS, IDLE_STATUS, REPLAY_READY, REPLAY_SAVING, REPLAY_UNWIRED, SCREENSHOT_READY,
        SCREENSHOT_UNWIRED,
    };

    fn clip(name: &str) -> PathBuf {
        Path::new("Videos").join("Open Record").join(name)
    }

    #[test]
    fn a_control_without_a_service_keeps_its_reason() {
        let state = CaptureState::default();
        let controls = state.controls([false, false]);
        assert_eq!(controls.replay.reason.as_deref(), Some(say(REPLAY_UNWIRED)));
        assert_eq!(
            controls.screenshot.reason.as_deref(),
            Some(say(SCREENSHOT_UNWIRED))
        );
        assert_eq!(controls.idle, IDLE_STATUS);
        let controls = state.controls([true, true]);
        assert_eq!(controls.replay.reason, None);
        assert_eq!(controls.hint(Capture::Replay), say(REPLAY_READY));
        assert_eq!(controls.hint(Capture::Screenshot), say(SCREENSHOT_READY));
        assert_eq!(controls.idle, IDLE_OUTPUTS);
    }

    #[test]
    fn one_save_of_each_kind_at_a_time() {
        let mut state = CaptureState::default();
        assert!(state.begin(Capture::Replay));
        assert!(!state.begin(Capture::Replay));
        assert!(state.begin(Capture::Screenshot));
        let controls = state.controls([true, true]);
        assert_eq!(controls.replay.reason.as_deref(), Some(say(REPLAY_SAVING)));
        state.finish(Capture::Replay, Ok(clip("Replay 1.mkv")));
        assert!(state.begin(Capture::Replay));
    }

    #[test]
    fn a_save_says_the_file_name_and_offers_its_folder() {
        let mut state = CaptureState::default();
        state.begin(Capture::Screenshot);
        let path = clip("Screenshot 2026-12-22 14-03-05.png");
        state.finish(Capture::Screenshot, Ok(path.clone()));
        let controls = state.controls([false, true]);
        let note = controls.note.expect("a note");
        assert_eq!(
            note.as_ref(),
            "Screenshot saved as Screenshot 2026-12-22 14-03-05.png."
        );
        assert!(!note.contains("Videos"), "{note}");
        assert_eq!(controls.follow_up, Some(&RecordFollowUp::ShowSaved(path)));
    }

    #[test]
    fn an_expiry_drops_only_the_note_it_was_meant_for() {
        let mut state = CaptureState::default();
        state.begin(Capture::Replay);
        let first = state.finish(Capture::Replay, Ok(clip("One.mkv")));
        state.begin(Capture::Replay);
        let second = state.finish(Capture::Replay, Ok(clip("Two.mkv")));
        assert!(!state.expire(first), "a newer note stays");
        assert!(state.follow_up().is_some());
        assert!(state.expire(second));
        assert_eq!(state.follow_up(), None);
        assert_eq!(state.controls([true, false]).note, None);
    }

    #[test]
    fn a_failed_save_says_why_without_a_follow_up() {
        let mut state = CaptureState::default();
        state.begin(Capture::Replay);
        state.finish(
            Capture::Replay,
            Err("The replay buffer holds nothing to save yet.".to_owned()),
        );
        let controls = state.controls([true, false]);
        assert_eq!(
            controls.note.as_deref(),
            Some("Could not save the replay: The replay buffer holds nothing to save yet.")
        );
        assert_eq!(controls.follow_up, None);
    }

    #[test]
    fn a_file_gone_is_said_and_clear_gives_the_line_back() {
        let mut state = CaptureState::default();
        let path = clip("Replay.mkv");
        state.begin(Capture::Replay);
        state.finish(Capture::Replay, Ok(path.clone()));
        assert_eq!(state.missing(&clip("Other.mkv")), None);
        assert!(state.missing(&path).is_some());
        let controls = state.controls([true, false]);
        assert_eq!(controls.note.as_deref(), Some(say(SAVED_MISSING)));
        assert_eq!(controls.follow_up, None);
        assert!(state.clear());
        assert!(!state.clear());
        assert_eq!(state.controls([true, false]).note, None);
    }

    #[test]
    fn a_replay_save_is_kept_in_the_notification_centre_and_a_screenshot_is_not() {
        let saved = notification_of(Capture::Replay, &Ok(clip("Replay 1.mkv")), false).unwrap();
        assert_eq!(saved.tone, NotificationTone::Done);
        assert_eq!(saved.title.as_ref(), "Replay saved as Replay 1.mkv.");
        assert!(
            !saved.body.as_deref().unwrap_or_default().contains("Videos"),
            "no folder path"
        );
        assert_eq!(saved.details, None);
        // Told outside the window in the event's own words, which name no
        // file (ADR-0247).
        assert_eq!(saved.outside, Some(BackgroundEvent::ReplaySaved));

        let reason = "The replay buffer holds nothing to save yet.".to_owned();
        let failed = notification_of(Capture::Replay, &Err(reason.clone()), false).unwrap();
        assert_eq!(failed.tone, NotificationTone::Failure);
        assert_eq!(
            failed.title.as_ref(),
            "Could not save the replay: The replay buffer holds nothing to save yet."
        );
        assert_eq!(failed.details, Some(reason));
        assert_eq!(failed.outside, Some(BackgroundEvent::ReplayFailed));

        assert_eq!(
            notification_of(Capture::Screenshot, &Ok(clip("Shot.png")), false),
            None
        );
    }
}
