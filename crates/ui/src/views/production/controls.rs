//! What each transport control can do right now, and why not.
//!
//! A control without a pipeline behind it stays disabled and names what is
//! missing; the status line shows that reason when the pointer is over the
//! control. Everything here is pure so each case is unit-tested.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::SharedString;
use openrecord_application::ports::clips::ClipState;
use openrecord_application::ports::live::LiveStatus;
use openrecord_application::ports::recorder::{RecordedFile, RecorderStatus};
use openrecord_application::ports::virtual_camera::VirtualCameraStatus;

use crate::components::ButtonKind;
use crate::locale::{fill, say, say_with, service_words, text, Key, Language, Reason, Sentence};

/// What the status line shows when nothing is hovered and the recorder
/// has nothing to say, while neither Replay nor Screenshot can be used.
pub const IDLE_STATUS: Key = Key::PanelIdleNone;
/// The same, when both can be used.
pub const IDLE_OUTPUTS: Key = Key::PanelIdleBoth;
/// The same, when only Replay can be used.
const IDLE_REPLAY: Key = Key::PanelIdleReplay;
/// The same, when only Screenshot can be used.
const IDLE_SCREENSHOT: Key = Key::PanelIdleScreenshot;

/// The keys the hints name: the shortcuts as the user bound them on the
/// Hotkeys page (ADR-0160), as the user reads them, such as
/// `"Ctrl+Shift+R"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HintKeys {
    /// Start or stop recording.
    pub record: SharedString,
    /// Open or close the performance panel.
    pub performance: SharedString,
    /// Open or close the chat.
    pub chat: SharedString,
    /// Open or close the recordings library.
    pub library: SharedString,
    /// Save a clip.
    pub clip: SharedString,
}

#[cfg(test)]
impl HintKeys {
    /// The default keys of this build.
    pub fn defaults() -> Self {
        use super::actions::{CHAT, LIBRARY, PERFORMANCE, RECORD, SAVE_CLIP};
        Self {
            record: RECORD.label.into(),
            performance: PERFORMANCE.label.into(),
            chat: CHAT.label.into(),
            library: LIBRARY.label.into(),
            clip: SAVE_CLIP.label.into(),
        }
    }
}

/// What the readout says under the pointer, with the panel's `shortcut`.
fn readout_hint(shortcut: &str) -> SharedString {
    say_with(Key::PanelReadoutHint, &[("shortcut", shortcut)]).into()
}

/// What the chat button says under the pointer, with its `shortcut`.
fn chat_hint(shortcut: &str) -> SharedString {
    say_with(Key::PanelChatHint, &[("shortcut", shortcut)]).into()
}

/// What the library button says under the pointer, with its `shortcut`.
fn library_hint(shortcut: &str) -> SharedString {
    say_with(Key::PanelLibraryHint, &[("shortcut", shortcut)]).into()
}
/// What Replay says under the pointer: what a press does with its
/// `shortcut`, or why it cannot be pressed.
fn clip_hint(outputs: &OutputControls<'_>, shortcut: &str) -> SharedString {
    if let Some(blocked) = &outputs.replay.reason {
        return blocked.clone();
    }
    match &outputs.clips {
        ClipState::Off => say_with(Key::PanelReplayHint, &[("shortcut", shortcut)]),
        ClipState::On => say_with(Key::PanelClipsOnHint, &[("shortcut", shortcut)]),
        ClipState::Waiting(reason) => say_with(
            Key::PanelClipsWaiting,
            &[("reason", &service_words(reason))],
        ),
    }
    .into()
}

/// What the switch of the clips says under the pointer.
fn clips_switch_hint(clips: &ClipState) -> SharedString {
    match clips {
        ClipState::Off => say(Key::PanelClipsTurnOn).into(),
        ClipState::On => say(Key::PanelClipsTurnOff).into(),
        ClipState::Waiting(reason) => say_with(
            Key::PanelClipsWaiting,
            &[("reason", &service_words(reason))],
        )
        .into(),
    }
}

/// Why Replay is unavailable: the replay buffer it saves from is not
/// built (TASK.md section 8).
pub const REPLAY_UNWIRED: Key = Key::PanelReplayUnwired;
/// Why Screenshot is unavailable: nothing saves a frame of the program
/// yet (TASK.md section 8).
pub const SCREENSHOT_UNWIRED: Key = Key::PanelScreenshotUnwired;
/// What Replay does when pressed (ADR-0121).
pub const REPLAY_READY: Key = Key::PanelReplayReady;
/// What Screenshot does when pressed (ADR-0122).
pub const SCREENSHOT_READY: Key = Key::PanelScreenshotReady;
/// While the replay is written.
pub const REPLAY_SAVING: Key = Key::PanelReplaySaving;
/// While the screenshot is written.
pub const SCREENSHOT_SAVING: Key = Key::PanelScreenshotSaving;
/// What starting the virtual camera does.
const CAMERA_START: Key = Key::PanelCameraStart;
/// While the camera component installs (ADR-0033).
const CAMERA_INSTALLING: Key = Key::PanelCameraInstalling;

/// Whether a control can be used, and if not, why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Availability {
    /// Why the control is disabled; `None` when it can be used.
    pub reason: Option<SharedString>,
}

impl Availability {
    /// Usable.
    pub fn ready() -> Self {
        Self { reason: None }
    }

    /// Disabled because of `reason`.
    pub fn blocked(reason: impl Into<SharedString>) -> Self {
        Self {
            reason: Some(reason.into()),
        }
    }
}

/// What pressing Go Live does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveAction {
    /// Go live on the channels that are on.
    Start,
    /// End the stream now; what a delayed stream holds is dropped.
    Stop,
    /// Play out what a delayed stream holds, then end it (ADR-0413).
    Finish,
}

/// The Go Live control, derived from the stream's status (ADR-0072).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoLiveControl {
    /// Button label: "Go Live", "End Live" while live, the time left while
    /// a delayed stream plays out, or what is in progress.
    pub label: SharedString,
    /// The language the control speaks.
    pub language: Language,
    /// What a press does; `None` when the control is disabled.
    pub action: Option<LiveAction>,
    /// Why it is disabled, or what it is doing.
    pub availability: Availability,
    /// Why the last start or stop failed, until the next one: the status
    /// line shows it while nothing is hovered.
    pub problem: Option<SharedString>,
    /// Whether the stream plays out what it holds before it ends: a press
    /// asks whether to cut it.
    pub finishing: bool,
}

impl GoLiveControl {
    /// The control for `status` (`None` before the first read), with
    /// `pending` in flight and `channels_on` channels switched on. It can
    /// start only with a channel on; with every channel off its reason
    /// says so, before the stream's own (checking, or not available).
    pub fn from_status(
        status: Option<&LiveStatus>,
        pending: Option<LiveAction>,
        channels_on: usize,
    ) -> Self {
        Self::from_status_in(status, pending, channels_on, Language::English)
    }

    /// [`Self::from_status`], in `language`. The stream's own reasons
    /// and problems, which the port gives in English, are said in it too.
    pub fn from_status_in(
        status: Option<&LiveStatus>,
        pending: Option<LiveAction>,
        channels_on: usize,
        language: Language,
    ) -> Self {
        let said = |key| text(key, language);
        let heard =
            |words: &str| SharedString::from(Reason::from(words.to_owned()).said_in(language));
        let control = |label, action: Option<LiveAction>, availability| Self {
            label: said(label).into(),
            language,
            action,
            availability,
            problem: None,
            finishing: false,
        };
        let blocked = |key| Availability::blocked(said(key));
        match (status, pending) {
            (_, Some(LiveAction::Start)) | (Some(LiveStatus::Starting), _) => {
                control(Key::GoLiveStartingLabel, None, blocked(Key::GoLiveStarting))
            }
            (_, Some(LiveAction::Stop | LiveAction::Finish)) | (Some(LiveStatus::Stopping), _) => {
                control(Key::GoLiveEndingLabel, None, blocked(Key::GoLiveStopping))
            }
            (Some(LiveStatus::Live { .. }), None) => control(
                Key::GoLiveEnd,
                Some(LiveAction::Stop),
                Availability::ready(),
            ),
            // With every channel off, that is the reason, whatever else
            // stands in the way: it is the one the user can act on here.
            (status, None) if channels_on == 0 => {
                let mut off = control(Key::GoLiveLabel, None, blocked(Key::GoLiveNoChannel));
                if let Some(LiveStatus::Ready { problem }) = status {
                    off.problem = problem.as_deref().map(heard);
                }
                off
            }
            (None, None) => control(Key::GoLiveLabel, None, blocked(Key::GoLiveChecking)),
            (Some(LiveStatus::Unavailable { reason }), None) => {
                control(Key::GoLiveLabel, None, Availability::blocked(heard(reason)))
            }
            (Some(LiveStatus::Ready { problem }), None) => {
                let mut ready = control(
                    Key::GoLiveLabel,
                    Some(LiveAction::Start),
                    Availability::ready(),
                );
                ready.problem = problem.as_deref().map(heard);
                ready
            }
        }
    }

    /// The control while there is no scene to stream (ADR-0411): it does
    /// not start, and says to add one. A stream that runs can still end.
    #[must_use]
    pub fn without_a_scene(mut self) -> Self {
        if self.action == Some(LiveAction::Start) {
            self.action = None;
            self.availability = Availability::blocked(text(Key::GoLiveNoScene, self.language));
        }
        self
    }

    /// The control while the stream plays out what it holds, `left` before
    /// it ends (ADR-0413): it counts down, and a press asks whether to cut.
    #[must_use]
    pub fn ending_in(mut self, left: Option<Duration>) -> Self {
        if let Some(left) = left.filter(|_| self.action == Some(LiveAction::Stop)) {
            self.label = fill(
                Key::GoLiveEndsIn,
                self.language,
                &[("left", &elapsed(whole_seconds(left)))],
            )
            .into();
            self.finishing = true;
        }
        self
    }

    /// Whether the control is disabled.
    #[cfg(test)]
    pub fn is_blocked(&self) -> bool {
        self.action.is_none()
    }

    /// What the status line says while the pointer is over the control.
    pub fn hint(&self) -> SharedString {
        match (&self.availability.reason, self.action) {
            (Some(reason), _) => reason.clone(),
            (None, Some(_)) if self.finishing => text(Key::GoLiveCutHint, self.language).into(),
            (None, Some(LiveAction::Stop)) => text(Key::GoLiveStop, self.language).into(),
            (None, _) => text(Key::GoLiveStart, self.language).into(),
        }
    }
}

/// What pressing Record, or Pause beside it, does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordAction {
    /// Start a recording.
    Start,
    /// Stop it.
    Stop,
    /// Pause it (TASK.md 8.1b).
    Pause,
    /// Resume it.
    Resume,
}

/// Pause, or Resume while paused: the button beside the timer while a
/// recording runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PauseToggle {
    /// Whether the recording is paused.
    pub paused: bool,
    /// Button label: "Pause" or "Resume".
    pub label: &'static str,
    /// Accessible name.
    pub name: &'static str,
    /// What a press does; `None` while a pause or a resume is in flight.
    pub action: Option<RecordAction>,
    /// The language the toggle speaks.
    pub language: Language,
}

impl PauseToggle {
    fn new(paused: bool, in_flight: bool, language: Language) -> Self {
        let (label, name, action) = if paused {
            (
                Key::RecordResumeLabel,
                Key::RecordResumeName,
                RecordAction::Resume,
            )
        } else {
            (
                Key::RecordPauseLabel,
                Key::RecordPauseName,
                RecordAction::Pause,
            )
        };
        Self {
            paused,
            label: text(label, language),
            name: text(name, language),
            action: (!in_flight).then_some(action),
            language,
        }
    }

    /// What the status line says while the pointer is over it.
    pub fn hint(&self) -> SharedString {
        let key = if self.paused {
            Key::RecordResumeHint
        } else {
            Key::RecordPauseHint
        };
        text(key, self.language).into()
    }
}

/// The Record control, derived from the recorder's status (ADR-0027).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordControl {
    /// Button label: "Record", "Stop" while a recording runs, or what is
    /// in progress.
    pub label: SharedString,
    /// The time recorded, `m:ss` or `h:mm:ss`, while a recording runs: the
    /// timer beside the button.
    pub elapsed: Option<SharedString>,
    /// Accessible name.
    pub name: &'static str,
    /// What a press does; `None` when the control is disabled.
    pub action: Option<RecordAction>,
    /// Pause or Resume, while a recording runs.
    pub pause: Option<PauseToggle>,
    /// Why it is disabled, or what it is doing.
    pub reason: Option<SharedString>,
    /// What the status line says while nothing is hovered: what a
    /// recording captures, the file being or last written, or why the
    /// last start or stop failed. `None` leaves the line to the others.
    pub idle: Option<SharedString>,
    /// The language the control speaks.
    pub language: Language,
}

impl RecordControl {
    /// The control while there is no scene to record (ADR-0411): it does
    /// not start, and says to add one. A recording that runs still stops.
    #[must_use]
    pub fn without_a_scene(mut self) -> Self {
        if self.action == Some(RecordAction::Start) {
            self.action = None;
            self.reason = Some(text(Key::GoLiveNoScene, self.language).into());
        }
        self
    }

    /// The control for `status` (`None` until the first status arrives)
    /// while `pending` is in flight.
    pub fn from_status(status: Option<&RecorderStatus>, pending: Option<RecordAction>) -> Self {
        Self::from_status_in(status, pending, Language::English)
    }

    /// [`Self::from_status`], in `language`. The recorder's own
    /// sentences (what a recording captures, why it cannot start, a
    /// note), which the port gives in English, are said in it too.
    pub fn from_status_in(
        status: Option<&RecorderStatus>,
        pending: Option<RecordAction>,
        language: Language,
    ) -> Self {
        let said = |key| text(key, language);
        let heard =
            |words: &str| SharedString::from(Reason::from(words.to_owned()).said_in(language));
        let file = |key, path: &Path| fill(key, language, &[("file", &file_name(path))]);
        let record = said(Key::RecordLabel);
        let busy = |label, reason| Self {
            label: said(label).into(),
            elapsed: None,
            name: record,
            action: None,
            pause: None,
            reason: Some(said(reason).into()),
            idle: Some(said(reason).into()),
            language,
        };
        let disabled = |reason: SharedString| Self {
            label: record.into(),
            elapsed: None,
            name: record,
            action: None,
            pause: None,
            reason: Some(reason),
            idle: None,
            language,
        };
        // A pause or a resume in flight only holds the toggle back: it
        // returns at once.
        let toggling = matches!(pending, Some(RecordAction::Pause | RecordAction::Resume));
        let pending = pending.filter(|_| !toggling);
        match (pending, status) {
            (Some(RecordAction::Start), _) | (None, Some(RecorderStatus::Starting)) => {
                busy(Key::RecordStartingLabel, Key::RecordStarting)
            }
            (Some(RecordAction::Stop), _) => busy(Key::RecordStoppingLabel, Key::RecordStopping),
            // Filtered out above.
            (Some(RecordAction::Pause | RecordAction::Resume), status) => {
                Self::from_status_in(status, None, language)
            }
            (None, None) => disabled(said(Key::RecordChecking).into()),
            (None, Some(RecorderStatus::Unavailable { reason })) => disabled(heard(reason)),
            (
                None,
                Some(RecorderStatus::Ready {
                    setup,
                    last,
                    problem,
                }),
            ) => Self {
                label: record.into(),
                elapsed: None,
                name: record,
                action: Some(RecordAction::Start),
                pause: None,
                reason: None,
                idle: Some(match (problem, last) {
                    (Some(problem), _) => heard(problem),
                    (None, Some(last)) => saved_line(last, language).into(),
                    (None, None) => heard(setup),
                }),
                language,
            },
            (
                None,
                Some(RecorderStatus::Recording {
                    path,
                    recorded,
                    note,
                    paused,
                }),
            ) => Self {
                label: said(Key::RecordStopLabel).into(),
                elapsed: Some(elapsed(*recorded).into()),
                name: said(Key::RecordStopName),
                action: Some(RecordAction::Stop),
                pause: Some(PauseToggle::new(*paused, toggling, language)),
                reason: None,
                // A note, such as why there is no sound, matters more
                // than the file's name (ADR-0074).
                idle: Some(match (note, paused) {
                    (Some(note), _) => heard(note),
                    (None, true) => file(Key::RecordPaused, path).into(),
                    (None, false) => file(Key::RecordRecordingTo, path).into(),
                }),
                language,
            },
            (None, Some(RecorderStatus::Stopping { path })) => Self {
                idle: Some(file(Key::RecordSaving, path).into()),
                ..busy(Key::RecordStoppingLabel, Key::RecordStopping)
            },
        }
    }

    /// What the status line says while the pointer is over the control,
    /// naming `shortcut`, the keys that start and stop a recording.
    pub fn hint(&self, shortcut: &str) -> SharedString {
        if let Some(reason) = &self.reason {
            return reason.clone();
        }
        let key = match self.action {
            Some(RecordAction::Stop) => Key::RecordStopHint,
            _ => Key::RecordStartHint,
        };
        fill(key, self.language, &[("shortcut", shortcut)]).into()
    }

    /// Whether the control is disabled.
    pub fn is_blocked(&self) -> bool {
        self.action.is_none()
    }
}

/// What the status area offers after the recorder's sentence, until the
/// next recording starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordFollowUp {
    /// Open the last recording's folder with the file selected.
    ShowInFolder(PathBuf),
    /// Open the folder of the last replay or screenshot with the file
    /// selected.
    ShowSaved(PathBuf),
    /// Open the Recording page of Settings: the last start failed on the
    /// recordings folder.
    OpenSettings,
}

impl RecordFollowUp {
    /// The follow-up for `status` while `pending` is in flight.
    /// `folder_problem` tells whether the last start failed on the
    /// recordings folder.
    pub fn from_status(
        status: Option<&RecorderStatus>,
        pending: Option<RecordAction>,
        folder_problem: bool,
    ) -> Option<Self> {
        if pending.is_some() {
            return None;
        }
        let Some(RecorderStatus::Ready { last, problem, .. }) = status else {
            return None;
        };
        if folder_problem && problem.is_some() {
            return Some(Self::OpenSettings);
        }
        last.as_ref()
            .map(|last| Self::ShowInFolder(last.path.clone()))
    }

    /// The control's label.
    pub fn label(&self) -> &'static str {
        match self {
            Self::ShowInFolder(_) | Self::ShowSaved(_) => say(Key::PanelShowInFolder),
            Self::OpenSettings => say(Key::PanelSettings),
        }
    }

    /// What the control does, for assistive technologies.
    pub fn description(&self) -> &'static str {
        match self {
            Self::ShowInFolder(_) => say(Key::PanelShowRecording),
            Self::ShowSaved(_) => say(Key::PanelShowSaved),
            Self::OpenSettings => say(Key::PanelOpenSettings),
        }
    }
}

/// What the status line says when say(Key::PanelShowInFolder) finds the file gone.
pub const RECORDING_MISSING: Key = Key::RecordMissing;
/// The same, for the last replay or screenshot.
pub const SAVED_MISSING: Key = Key::PanelSavedMissing;

/// A control of the bar that saves a file beside the recording
/// (`TASK.md` 8.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Capture {
    /// Replay: what the replay buffer holds (ADR-0121).
    Replay,
    /// Screenshot: the program's latest frame (ADR-0122).
    Screenshot,
}

impl Capture {
    /// Why the control is disabled while nothing stands behind it.
    pub(crate) fn unwired(self) -> Key {
        match self {
            Self::Replay => REPLAY_UNWIRED,
            Self::Screenshot => SCREENSHOT_UNWIRED,
        }
    }

    /// What a press does.
    pub(crate) fn ready(self) -> Key {
        match self {
            Self::Replay => REPLAY_READY,
            Self::Screenshot => SCREENSHOT_READY,
        }
    }

    /// While its file is written.
    pub(crate) fn saving(self) -> Key {
        match self {
            Self::Replay => REPLAY_SAVING,
            Self::Screenshot => SCREENSHOT_SAVING,
        }
    }

    /// What the status line says once the file is saved: its name, and
    /// that it is in the recordings folder, never the folder's path.
    pub(crate) fn saved(self, path: &Path) -> Sentence {
        Sentence::new(match self {
            Self::Replay => Key::PanelReplaySaved,
            Self::Screenshot => Key::PanelScreenshotSaved,
        })
        .with("file", file_name(path))
    }

    /// What the status line says when the save failed, with the port's
    /// sentence.
    pub(crate) fn failed(self, reason: &str) -> Sentence {
        Sentence::new(match self {
            Self::Replay => Key::PanelReplayFailed,
            Self::Screenshot => Key::PanelScreenshotFailed,
        })
        .with_clause("reason", reason.to_owned())
    }
}

/// Replay and Screenshot as they stand: whether each can be pressed, and
/// what the last save said, with its say(Key::PanelShowInFolder).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputControls<'a> {
    /// Replay: why it is disabled, if it is.
    pub replay: Availability,
    /// Screenshot: why it is disabled, if it is.
    pub screenshot: Availability,
    /// What the last save said, until the next one or the next Record or
    /// Go Live.
    pub note: Option<SharedString>,
    /// say(Key::PanelShowInFolder) for the file the last save wrote, as the view
    /// keeps it: drawing copies no path.
    pub follow_up: Option<&'a RecordFollowUp>,
    /// The status line's sentence when nothing else has one.
    pub(crate) idle: Key,
    /// A save runs.
    pub saving: bool,
    /// Where the clips kept without a recording stand.
    pub clips: ClipState,
}

impl<'a> OutputControls<'a> {
    /// Neither control has anything behind it.
    #[cfg(test)]
    pub fn unwired() -> OutputControls<'static> {
        OutputControls::new([false, false], [false, false], None, None)
    }

    /// The controls for `wired` (Replay, Screenshot: a service stands
    /// behind it) and `pending` (its save runs), with the last save's
    /// `note` and `follow_up`.
    pub fn new(
        wired: [bool; 2],
        pending: [bool; 2],
        note: Option<SharedString>,
        follow_up: Option<&'a RecordFollowUp>,
    ) -> Self {
        let availability = |capture: Capture, wired: bool, pending: bool| {
            if !wired {
                Availability::blocked(say(capture.unwired()))
            } else if pending {
                Availability::blocked(say(capture.saving()))
            } else {
                Availability::ready()
            }
        };
        let idle = match wired {
            [false, false] => IDLE_STATUS,
            [true, false] => IDLE_REPLAY,
            [false, true] => IDLE_SCREENSHOT,
            [true, true] => IDLE_OUTPUTS,
        };
        Self {
            replay: availability(Capture::Replay, wired[0], pending[0]),
            screenshot: availability(Capture::Screenshot, wired[1], pending[1]),
            note,
            follow_up,
            idle,
            saving: pending[0] || pending[1],
            clips: ClipState::Off,
        }
    }

    /// The same, with the clips at `clips`.
    #[must_use]
    pub fn with_clips(mut self, clips: ClipState) -> Self {
        self.clips = clips;
        self
    }

    /// `capture`'s availability.
    pub fn availability(&self, capture: Capture) -> &Availability {
        match capture {
            Capture::Replay => &self.replay,
            Capture::Screenshot => &self.screenshot,
        }
    }

    /// What the status line says over `capture`: why it is disabled, or
    /// what a press does.
    pub fn hint(&self, capture: Capture) -> SharedString {
        self.availability(capture)
            .reason
            .clone()
            .unwrap_or_else(|| say(capture.ready()).into())
    }
}

/// "Saved Clip.mp4", or how many frames the file lost when it did, dropped
/// at the capture or kept out of it by the timestamp guard: first, so a
/// long name never pushes the count out of the line.
fn saved_line(last: &RecordedFile, language: Language) -> String {
    let count = last.dropped.to_string();
    let key = match last.dropped {
        0 => Key::RecordSaved,
        1 => Key::RecordSavedLostOne,
        _ => Key::RecordSavedLost,
    };
    fill(
        key,
        language,
        &[("file", &file_name(&last.path)), ("count", &count)],
    )
}

/// The last component of `path`: the user sees the file's name, never the
/// folder it is in.
fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

/// `left` rounded up to whole seconds, so a countdown ends on 0:00.
pub fn whole_seconds(left: Duration) -> Duration {
    Duration::from_secs(
        left.as_secs()
            .saturating_add(u64::from(left.subsec_nanos() > 0)),
    )
}

/// `recorded` as `m:ss`, or `h:mm:ss` from the first hour.
pub fn elapsed(recorded: Duration) -> String {
    let seconds = recorded.as_secs();
    let (hours, minutes, seconds) = (seconds / 3_600, seconds % 3_600 / 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// What pressing the virtual camera control does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraAction {
    /// Start the virtual camera.
    Start,
    /// Stop it.
    Stop,
    /// Open the setup dialog, which installs the camera component and
    /// starts the camera (ADR-0033). In flight, the install.
    Setup,
}

/// The virtual camera control, derived from the port's status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VirtualCameraControl {
    /// Button label.
    pub label: &'static str,
    /// Lit when the camera runs.
    pub kind: ButtonKind,
    /// What a press does; `None` when the control is disabled.
    pub action: Option<CameraAction>,
    /// Why it is disabled, what it is doing, or why it must be set up
    /// first.
    pub reason: Option<SharedString>,
}

impl VirtualCameraControl {
    /// The control for `status` (`None` until the first status arrives)
    /// while `pending` is in flight. `setup_offered` says whether the app
    /// can install what a `NotInstalled` camera lacks (ADR-0033); when it
    /// cannot (v4l2loopback on Linux), the control stays disabled with
    /// the port's reason.
    pub fn from_status(
        status: Option<&VirtualCameraStatus>,
        pending: Option<CameraAction>,
        setup_offered: bool,
    ) -> Self {
        let heard = |reason: &str| SharedString::from(service_words(reason));
        let disabled = |label, reason: SharedString| Self {
            label: say(label),
            kind: ButtonKind::Secondary,
            action: None,
            reason: Some(reason),
        };
        match (pending, status) {
            (Some(CameraAction::Start), _) => {
                disabled(Key::PanelStarting, say(Key::PanelCameraStarting).into())
            }
            (Some(CameraAction::Stop), _) => {
                disabled(Key::PanelStopping, say(Key::PanelCameraStopping).into())
            }
            (Some(CameraAction::Setup), _) => {
                disabled(Key::PanelInstalling, say(CAMERA_INSTALLING).into())
            }
            (None, None) => disabled(Key::PanelCamera, say(Key::PanelCameraChecking).into()),
            (None, Some(VirtualCameraStatus::Unsupported { reason })) => {
                disabled(Key::PanelCamera, heard(reason))
            }
            (None, Some(VirtualCameraStatus::NotInstalled { reason })) if !setup_offered => {
                disabled(Key::PanelCamera, heard(reason))
            }
            // The component is missing or this account is not allowed:
            // a press opens the setup dialog.
            (None, Some(VirtualCameraStatus::NotInstalled { reason })) => Self {
                label: say(Key::PanelCamera),
                kind: ButtonKind::Secondary,
                action: Some(CameraAction::Setup),
                reason: Some(heard(reason)),
            },
            (None, Some(VirtualCameraStatus::Ready)) => Self {
                label: say(Key::PanelCamera),
                kind: ButtonKind::Secondary,
                action: Some(CameraAction::Start),
                reason: None,
            },
            (None, Some(VirtualCameraStatus::Running)) => Self {
                label: say(Key::PanelCameraOn),
                kind: ButtonKind::Primary,
                action: Some(CameraAction::Stop),
                reason: None,
            },
        }
    }

    /// What the status line says while the pointer is over the control.
    pub fn hint(&self) -> SharedString {
        if let Some(reason) = &self.reason {
            return reason.clone();
        }
        match self.action {
            Some(CameraAction::Stop) => say(Key::PanelCameraStop).into(),
            _ => say(CAMERA_START).into(),
        }
    }
}

/// A control of the transport bar the pointer can rest on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Hint {
    /// Go Live.
    GoLive,
    /// Record.
    Record,
    /// Pause or Resume, beside Record.
    Pause,
    /// Virtual camera.
    VirtualCamera,
    /// Replay.
    Replay,
    /// The switch of the clips.
    Clips,
    /// Screenshot.
    Screenshot,
    /// The compact resource readout.
    Readout,
    /// The recordings library's toggle.
    Library,
    /// The chat toggle.
    Chat,
}

/// What the transport bar's status line says.
#[derive(Debug)]
pub struct StatusLine<'a> {
    /// The control under the pointer, if any.
    pub hovered: Option<Hint>,
    /// The last virtual camera error, shown until the next camera action.
    pub camera_error: Option<&'a SharedString>,
    /// Go Live as it stands.
    pub go_live: &'a GoLiveControl,
    /// Record as it stands.
    pub record: &'a RecordControl,
    /// What the view found about the last recording (it was moved or
    /// deleted), shown in place of the recorder's sentence.
    pub record_note: Option<&'a SharedString>,
    /// What the status area offers after the recorder's sentence.
    pub follow_up: Option<&'a RecordFollowUp>,
    /// The virtual camera control as it stands.
    pub camera: &'a VirtualCameraControl,
    /// Replay and Screenshot as they stand, with the last save's note.
    pub outputs: &'a OutputControls<'a>,
    /// The keys the hints name.
    pub keys: &'a HintKeys,
}

impl StatusLine<'_> {
    /// The text of the status line. With nothing hovered: the last camera
    /// error, else what the last replay or screenshot said, else what the
    /// view found about the last recording, else why the last Go Live
    /// failed, else what the recorder has to say, else the outputs' idle
    /// sentence ([`IDLE_STATUS`] while neither can be used).
    pub fn text(&self) -> SharedString {
        if let Some(note) = self.note_kept() {
            return note.clone();
        }
        let Some(hovered) = self.hovered else {
            return self
                .camera_error
                .or(self.outputs.note.as_ref())
                .or(self.record_note)
                .or(self.go_live.problem.as_ref())
                .or(self.record.idle.as_ref())
                .cloned()
                .unwrap_or_else(|| say(self.outputs.idle).into());
        };
        match hovered {
            Hint::GoLive => self.go_live.hint(),
            Hint::Record => self.record.hint(&self.keys.record),
            Hint::Pause => self
                .record
                .pause
                .as_ref()
                .map_or_else(|| self.record.hint(&self.keys.record), PauseToggle::hint),
            Hint::VirtualCamera => self.camera.hint(),
            Hint::Replay => clip_hint(self.outputs, &self.keys.clip),
            Hint::Clips => clips_switch_hint(&self.outputs.clips),
            Hint::Screenshot => self.outputs.hint(Capture::Screenshot),
            Hint::Readout => readout_hint(&self.keys.performance),
            Hint::Library => library_hint(&self.keys.library),
            Hint::Chat => chat_hint(&self.keys.chat),
        }
    }

    /// The last save's note while the pointer rests on Replay or
    /// Screenshot: a click leaves the pointer there, and the line then
    /// says where the file went rather than what a press does. Not while
    /// a save runs (the line says so) nor over a camera error.
    fn note_kept(&self) -> Option<&SharedString> {
        let over = matches!(self.hovered, Some(Hint::Replay | Hint::Screenshot));
        if !over || self.outputs.saving || self.camera_error.is_some() {
            return None;
        }
        self.outputs.note.as_ref()
    }

    /// The follow-up the status area shows, beside the sentence: the last
    /// save's, else the recorder's; none over a camera error. It never
    /// depends on the pointer: what comes and goes under it would move the
    /// controls away from it.
    pub fn shown_follow_up(&self) -> Option<&RecordFollowUp> {
        if self.camera_error.is_some() {
            None
        } else if self.outputs.note.is_some() {
            self.outputs.follow_up
        } else {
            self.follow_up
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::super::actions::{CHAT, LIBRARY, PERFORMANCE, RECORD};
    use super::*;

    /// The English text of `key`.
    fn en(key: Key) -> &'static str {
        text(key, Language::English)
    }

    /// The default keys, named by every status line of these tests.
    fn default_keys() -> &'static HintKeys {
        static KEYS: std::sync::OnceLock<HintKeys> = std::sync::OnceLock::new();
        KEYS.get_or_init(HintKeys::defaults)
    }

    /// The English hint of Record for `key`, with its shortcut.
    fn record_hint(key: Key) -> String {
        fill(key, Language::English, &[("shortcut", RECORD.label)])
    }

    /// Longest fixed text the status line may show, in characters, a proxy
    /// for its width. In the smallest window checked, 1280×720, the status
    /// line is 288 px wide; an earlier idle text, 58 characters, took 274 px
    /// in Segoe UI at 11 px (both measured on Windows at 100 %). Longer texts
    /// were cut off there, and the status line is the only place a
    /// disabled control's reason is visible. Reasons that come from a port
    /// or an error are not covered.
    const STATUS_BUDGET: usize = 58;

    #[test]
    fn written_out_hints_name_their_shortcuts() {
        assert_eq!(
            record_hint(Key::RecordStartHint),
            format!("Start recording ({}).", RECORD.label)
        );
        assert_eq!(
            record_hint(Key::RecordStopHint),
            format!("Stop recording ({}).", RECORD.label)
        );
        assert_eq!(
            readout_hint(PERFORMANCE.label),
            format!("Resource use. Click for details ({}).", PERFORMANCE.label)
        );
        assert_eq!(
            chat_hint(CHAT.label),
            format!("Show or hide chat ({}).", CHAT.label)
        );
        assert_eq!(
            library_hint(LIBRARY.label),
            format!("Show or hide the recordings ({}).", LIBRARY.label)
        );
    }

    fn live_ready(problem: Option<&str>) -> LiveStatus {
        LiveStatus::Ready {
            problem: problem.map(str::to_owned),
        }
    }

    #[test]
    fn go_live_waits_for_the_stream_then_for_a_channel() {
        let control = GoLiveControl::from_status;
        let reason = |control: GoLiveControl| control.availability.reason;
        assert_eq!(
            reason(control(None, None, 3)).as_deref(),
            Some(en(Key::GoLiveChecking))
        );
        let unavailable = LiveStatus::Unavailable {
            reason: "Streaming is not available in this build.".into(),
        };
        assert_eq!(
            reason(control(Some(&unavailable), None, 3)).as_deref(),
            Some("Streaming is not available in this build.")
        );
        // Every channel off: that is what Go Live says, before the rest.
        for status in [None, Some(&unavailable)] {
            let off = control(status, None, 0);
            assert_eq!(
                reason(off.clone()).as_deref(),
                Some(en(Key::GoLiveNoChannel))
            );
            assert!(off.is_blocked());
        }
        let ready = live_ready(None);
        assert_eq!(
            reason(control(Some(&ready), None, 0)).as_deref(),
            Some(en(Key::GoLiveNoChannel))
        );
        let start = control(Some(&ready), None, 2);
        assert_eq!(start.action, Some(LiveAction::Start));
        assert_eq!(start.label, "Go Live");
        assert_eq!(start.hint(), en(Key::GoLiveStart));
        assert!(!start.is_blocked());
    }

    #[test]
    fn go_live_waits_for_a_scene_but_still_ends_a_stream() {
        let shown = |status: &LiveStatus, channels, language| {
            GoLiveControl::from_status_in(Some(status), None, channels, language).without_a_scene()
        };
        let ready = live_ready(None);
        let blocked = shown(&ready, 2, Language::English);
        assert!(blocked.is_blocked());
        assert_eq!(blocked.hint(), "Add a scene first.");
        assert_eq!(
            shown(&ready, 2, Language::French).hint(),
            "Ajoutez d’abord une scène."
        );
        // Every channel off is still said first, and a stream still ends.
        assert_eq!(
            shown(&ready, 0, Language::English).hint(),
            en(Key::GoLiveNoChannel)
        );
        let live = LiveStatus::Live { destinations: 1 };
        assert_eq!(
            shown(&live, 1, Language::English).action,
            Some(LiveAction::Stop)
        );
    }

    #[test]
    fn go_live_ends_the_stream_while_live_and_waits_meanwhile() {
        let control = GoLiveControl::from_status;
        let live = LiveStatus::Live { destinations: 2 };
        let end = control(Some(&live), None, 2);
        assert_eq!(
            (end.label.as_ref(), end.action),
            ("End Live", Some(LiveAction::Stop))
        );
        assert_eq!(end.hint(), en(Key::GoLiveStop));
        // Channels switched off while live do not block ending it.
        assert_eq!(control(Some(&live), None, 0).action, Some(LiveAction::Stop));
        let ready = live_ready(None);
        for (status, pending, label) in [
            (Some(&ready), Some(LiveAction::Start), "Starting…"),
            (Some(&LiveStatus::Starting), None, "Starting…"),
            (Some(&live), Some(LiveAction::Stop), "Ending…"),
            (Some(&LiveStatus::Stopping), None, "Ending…"),
        ] {
            let waiting = control(status, pending, 2);
            assert_eq!(waiting.label, label);
            assert!(waiting.is_blocked());
        }
    }

    #[test]
    fn a_failed_start_is_said_until_the_next_one() {
        let unwired = OutputControls::unwired();
        let failed = live_ready(Some("Could not go live: The stream could not start."));
        let control = GoLiveControl::from_status(Some(&failed), None, 2);
        assert_eq!(
            control.problem.as_deref(),
            Some("Could not go live: The stream could not start.")
        );
        assert_eq!(control.action, Some(LiveAction::Start));
        let record = RecordControl::from_status(Some(&ready(None, None)), None);
        let camera =
            VirtualCameraControl::from_status(Some(&VirtualCameraStatus::Ready), None, true);
        let line = StatusLine {
            hovered: None,
            camera_error: None,
            go_live: &control,
            record: &record,
            record_note: None,
            follow_up: None,
            camera: &camera,
            outputs: &unwired,
            keys: default_keys(),
        };
        assert_eq!(
            line.text(),
            "Could not go live: The stream could not start."
        );
    }

    const SETUP: &str = "Primary display, 1920×1080 at 30 fps, H.264 (NVENC).";
    /// The longest name the recorder gives a file.
    const LONGEST_NAME: &str = "Open Record 2026-12-13 14-05-09 (99).mp4";

    fn ready(last: Option<&str>, problem: Option<&str>) -> RecorderStatus {
        RecorderStatus::Ready {
            setup: SETUP.into(),
            last: last.map(|name| RecordedFile {
                path: Path::new("Videos").join("Open Record").join(name),
                recorded: Duration::from_secs(5),
                bytes: 1_000,
                frames: 150,
                dropped: 0,
                complete: true,
            }),
            problem: problem.map(str::to_owned),
        }
    }

    fn recording(seconds: u64) -> RecorderStatus {
        RecorderStatus::Recording {
            path: Path::new("Videos").join("Open Record").join("Clip.mp4"),
            recorded: Duration::from_millis(seconds * 1_000 + 700),
            note: None,
            paused: false,
        }
    }

    #[test]
    fn go_live_and_record_speak_french_around_the_ports_own_words() {
        let fr = Language::French;
        let go_live = GoLiveControl::from_status_in(Some(&live_ready(None)), None, 2, fr);
        assert_eq!(go_live.label, "Lancer le direct");
        assert_eq!(go_live.hint(), "Passer en direct sur les chaînes allumées.");
        let off = GoLiveControl::from_status_in(Some(&live_ready(None)), None, 0, fr);
        assert_eq!(off.hint(), "Allumez d’abord une chaîne.");
        let unavailable = LiveStatus::Unavailable {
            reason: "No encoder.".into(),
        };
        let blocked = GoLiveControl::from_status_in(Some(&unavailable), None, 2, fr);
        assert_eq!(blocked.hint(), "No encoder.", "the port's words stay");
        let record = RecordControl::from_status_in(Some(&recording(3)), None, fr);
        assert_eq!(record.label, "Arrêter");
        assert_eq!(record.name, "Arrêter l’enregistrement");
        assert_eq!(
            record.hint(RECORD.label),
            format!("Arrêter l’enregistrement ({}).", RECORD.label)
        );
        assert_eq!(record.idle.as_deref(), Some("En cours\u{a0}: Clip.mp4"));
        let pause = record.pause.expect("a recording offers Pause");
        assert_eq!(pause.label, "Pause");
        assert_eq!(pause.name, "Mettre l’enregistrement en pause");
        let saved = RecordControl::from_status_in(Some(&ready(Some("Clip.mp4"), None)), None, fr);
        assert_eq!(saved.label, "Enregistrer");
        assert_eq!(saved.idle.as_deref(), Some("Enregistré\u{a0}: Clip.mp4"));
    }

    #[test]
    fn a_recording_offers_pause_then_resume_held_back_while_in_flight() {
        let control = RecordControl::from_status(Some(&recording(3)), None);
        let toggle = control.pause.expect("Pause while recording");
        assert_eq!(
            (toggle.label, toggle.action, toggle.hint().as_ref()),
            ("Pause", Some(RecordAction::Pause), en(Key::RecordPauseHint))
        );
        assert_eq!(control.action, Some(RecordAction::Stop));

        let RecorderStatus::Recording {
            path,
            recorded,
            note,
            ..
        } = recording(3)
        else {
            unreachable!()
        };
        let paused = RecorderStatus::Recording {
            path,
            recorded,
            note,
            paused: true,
        };
        let control = RecordControl::from_status(Some(&paused), None);
        let toggle = control.pause.expect("Resume while paused");
        assert_eq!(
            (toggle.label, toggle.action, toggle.hint().as_ref()),
            (
                "Resume",
                Some(RecordAction::Resume),
                en(Key::RecordResumeHint)
            )
        );
        assert_eq!(control.idle.as_deref(), Some("Paused: Clip.mp4"));
        assert_eq!(control.elapsed.as_deref(), Some("0:03"));

        // In flight, the toggle waits and Stop stays.
        let control = RecordControl::from_status(Some(&paused), Some(RecordAction::Resume));
        assert_eq!(control.pause.and_then(|toggle| toggle.action), None);
        assert_eq!(control.action, Some(RecordAction::Stop));
        // Nothing to pause otherwise.
        assert_eq!(
            RecordControl::from_status(Some(&ready(None, None)), None).pause,
            None
        );
    }

    #[test]
    fn record_waits_for_the_first_status_and_shows_an_unavailable_reason() {
        let checking = RecordControl::from_status(None, None);
        assert!(checking.is_blocked());
        assert_eq!(checking.reason.as_deref(), Some(en(Key::RecordChecking)));
        assert_eq!(checking.idle, None);

        let unavailable = RecorderStatus::Unavailable {
            reason: "Recording is not available on this system yet.".into(),
        };
        let control = RecordControl::from_status(Some(&unavailable), None);
        assert!(control.is_blocked());
        assert_eq!(
            control.hint(RECORD.label),
            "Recording is not available on this system yet."
        );
        assert_eq!(control.idle, None);
    }

    #[test]
    fn a_ready_recorder_says_what_it_records_then_the_last_file() {
        let control = RecordControl::from_status(Some(&ready(None, None)), None);
        assert_eq!(control.action, Some(RecordAction::Start));
        assert_eq!(control.label, "Record");
        assert_eq!(
            control.hint(RECORD.label),
            record_hint(Key::RecordStartHint)
        );
        assert_eq!(control.idle.as_deref(), Some(SETUP));

        let saved = RecordControl::from_status(Some(&ready(Some("Clip.mp4"), None)), None);
        // The name only, never the folder.
        assert_eq!(saved.idle.as_deref(), Some("Saved Clip.mp4"));
        for (dropped, line) in [
            (1, "One frame lost in Clip.mp4"),
            (12, "12 frames lost in Clip.mp4"),
        ] {
            let mut status = ready(Some("Clip.mp4"), None);
            if let RecorderStatus::Ready {
                last: Some(last), ..
            } = &mut status
            {
                last.dropped = dropped;
            }
            let saved = RecordControl::from_status(Some(&status), None);
            assert_eq!(saved.idle.as_deref(), Some(line));
        }

        let failed = RecordControl::from_status(
            Some(&ready(
                Some("Clip.mp4"),
                Some("Could not start recording: No display."),
            )),
            None,
        );
        assert_eq!(
            failed.idle.as_deref(),
            Some("Could not start recording: No display.")
        );
        assert_eq!(failed.action, Some(RecordAction::Start));
    }

    #[test]
    fn the_timer_reads_minutes_then_hours() {
        for (seconds, text) in [
            (0, "0:00"),
            (59, "0:59"),
            (60, "1:00"),
            (3_599, "59:59"),
            (3_600, "1:00:00"),
            (359_999, "99:59:59"),
        ] {
            assert_eq!(elapsed(Duration::from_secs(seconds)), text);
        }
        // Part of a second is not shown yet.
        assert_eq!(elapsed(Duration::from_millis(1_999)), "0:01");
    }

    #[test]
    fn only_a_running_recording_has_a_timer() {
        for status in [ready(None, None), RecorderStatus::Starting] {
            let control = RecordControl::from_status(Some(&status), None);
            assert_eq!(control.elapsed, None, "{status:?}");
        }
        assert_eq!(RecordControl::from_status(None, None).elapsed, None);
    }

    #[test]
    fn a_running_recording_shows_its_time_and_stops() {
        let control = RecordControl::from_status(Some(&recording(65)), None);
        assert_eq!(control.action, Some(RecordAction::Stop));
        assert_eq!(control.label, "Stop");
        assert_eq!(control.elapsed.as_deref(), Some("1:05"));
        assert_eq!(control.name, "Stop recording");
        assert_eq!(control.hint(RECORD.label), record_hint(Key::RecordStopHint));
        assert_eq!(control.idle.as_deref(), Some("Recording to Clip.mp4"));
    }

    #[test]
    fn a_recording_without_sound_says_why_instead_of_its_name() {
        let RecorderStatus::Recording { path, recorded, .. } = recording(4) else {
            unreachable!();
        };
        let status = RecorderStatus::Recording {
            path,
            recorded,
            note: Some("Recording without sound: audio did not start.".into()),
            paused: false,
        };
        let control = RecordControl::from_status(Some(&status), None);
        assert_eq!(control.action, Some(RecordAction::Stop));
        assert_eq!(control.elapsed.as_deref(), Some("0:04"));
        assert_eq!(
            control.idle.as_deref(),
            Some("Recording without sound: audio did not start.")
        );
    }

    #[test]
    fn record_is_disabled_while_starting_or_stopping() {
        for (status, pending, label) in [
            (ready(None, None), Some(RecordAction::Start), "Starting…"),
            (RecorderStatus::Starting, None, "Starting…"),
            (recording(3), Some(RecordAction::Stop), "Stopping…"),
            (
                RecorderStatus::Stopping {
                    path: PathBuf::from("Clip.mp4"),
                },
                None,
                "Stopping…",
            ),
        ] {
            let control = RecordControl::from_status(Some(&status), pending);
            assert!(control.is_blocked(), "{status:?}");
            assert_eq!(control.label, label);
        }
        let saving = RecordControl::from_status(
            Some(&RecorderStatus::Stopping {
                path: PathBuf::from("Clip.mp4"),
            }),
            None,
        );
        assert_eq!(saving.idle.as_deref(), Some("Saving Clip.mp4…"));
    }

    #[test]
    fn a_stream_that_plays_out_counts_down_and_can_still_be_cut() {
        let live = LiveStatus::Live { destinations: 1 };
        let control = |pending| {
            GoLiveControl::from_status(Some(&live), pending, 1)
                .ending_in(Some(Duration::from_millis(41_200)))
        };
        let ending = control(None);
        assert_eq!(ending.label, "Ends in 0:42");
        assert_eq!(ending.action, Some(LiveAction::Stop));
        assert!(ending.finishing);
        assert_eq!(
            ending.hint(),
            "End the stream now instead of letting it finish."
        );
        // Being cut: nothing counts down any more.
        let cut = control(Some(LiveAction::Stop));
        assert_eq!((cut.label.as_ref(), cut.finishing), ("Ending…", false));
    }

    #[test]
    fn elapsed_time_reads_minutes_then_hours() {
        assert_eq!(elapsed(Duration::ZERO), "0:00");
        assert_eq!(elapsed(Duration::from_millis(59_999)), "0:59");
        assert_eq!(elapsed(Duration::from_secs(600)), "10:00");
        assert_eq!(elapsed(Duration::from_secs(3_600 + 62)), "1:01:02");
    }

    #[test]
    fn the_camera_is_checked_before_its_status_arrives() {
        let control = VirtualCameraControl::from_status(None, None, true);
        assert_eq!(control.action, None);
        assert_eq!(
            control.reason.as_deref(),
            Some("Checking the virtual camera…")
        );
    }

    #[test]
    fn an_unsupported_camera_is_disabled_with_the_ports_reason() {
        let unsupported = VirtualCameraStatus::Unsupported {
            reason: "Needs Windows 11.".into(),
        };
        let control = VirtualCameraControl::from_status(Some(&unsupported), None, true);
        assert_eq!(control.action, None);
        assert_eq!(control.reason.as_deref(), Some("Needs Windows 11."));
    }

    #[test]
    fn a_camera_not_installed_offers_the_setup_and_says_why() {
        let missing = VirtualCameraStatus::NotInstalled {
            reason: "The camera is not installed yet.".into(),
        };
        let control = VirtualCameraControl::from_status(Some(&missing), None, true);
        assert_eq!(control.action, Some(CameraAction::Setup));
        assert_eq!(control.label, "Virtual camera");
        assert_eq!(control.hint(), "The camera is not installed yet.");

        let installing =
            VirtualCameraControl::from_status(Some(&missing), Some(CameraAction::Setup), true);
        assert_eq!(installing.action, None);
        assert_eq!(installing.label, "Installing…");
        assert_eq!(installing.hint(), say(CAMERA_INSTALLING));

        // Nothing the app can install (v4l2loopback on Linux): disabled,
        // with the port's reason.
        let loopback = VirtualCameraStatus::NotInstalled {
            reason: "Load v4l2loopback.".into(),
        };
        let control = VirtualCameraControl::from_status(Some(&loopback), None, false);
        assert_eq!(control.action, None);
        assert_eq!(control.hint(), "Load v4l2loopback.");
    }

    #[test]
    fn a_ready_camera_starts_and_a_running_one_stops() {
        let ready =
            VirtualCameraControl::from_status(Some(&VirtualCameraStatus::Ready), None, true);
        assert_eq!(ready.action, Some(CameraAction::Start));
        assert_eq!(ready.kind, ButtonKind::Secondary);
        assert_eq!(ready.reason, None);

        let running =
            VirtualCameraControl::from_status(Some(&VirtualCameraStatus::Running), None, true);
        assert_eq!(running.action, Some(CameraAction::Stop));
        assert_eq!(running.kind, ButtonKind::Primary);
        assert_eq!(running.label, "Virtual camera on");
    }

    #[test]
    fn a_pending_action_disables_the_camera() {
        let starting = VirtualCameraControl::from_status(
            Some(&VirtualCameraStatus::Ready),
            Some(CameraAction::Start),
            true,
        );
        assert_eq!(starting.label, "Starting…");
        assert_eq!(starting.action, None);
        let stopping = VirtualCameraControl::from_status(
            Some(&VirtualCameraStatus::Running),
            Some(CameraAction::Stop),
            true,
        );
        assert_eq!(stopping.label, "Stopping…");
        assert_eq!(stopping.action, None);
    }

    #[test]
    fn the_hints_name_the_keys_the_user_bound() {
        let unwired = OutputControls::unwired();
        let go_live = GoLiveControl::from_status(None, None, 0);
        let ready_record = RecordControl::from_status(Some(&ready(None, None)), None);
        let running = RecordControl::from_status(Some(&recording(3)), None);
        let camera =
            VirtualCameraControl::from_status(Some(&VirtualCameraStatus::Ready), None, true);
        let keys = HintKeys {
            record: "Ctrl+Alt+R".into(),
            performance: "F9".into(),
            chat: "Ctrl+Alt+C".into(),
            library: "Alt+L".into(),
            clip: "F10".into(),
        };
        let line = |record: &RecordControl, hovered| {
            StatusLine {
                hovered: Some(hovered),
                camera_error: None,
                go_live: &go_live,
                record,
                record_note: None,
                follow_up: None,
                camera: &camera,
                outputs: &unwired,
                keys: &keys,
            }
            .text()
        };
        assert_eq!(
            line(&ready_record, Hint::Record),
            "Start recording (Ctrl+Alt+R)."
        );
        assert_eq!(line(&running, Hint::Record), "Stop recording (Ctrl+Alt+R).");
        assert_eq!(
            line(&ready_record, Hint::Readout),
            "Resource use. Click for details (F9)."
        );
        assert_eq!(
            line(&ready_record, Hint::Chat),
            "Show or hide chat (Ctrl+Alt+C)."
        );
        assert_eq!(
            line(&ready_record, Hint::Library),
            "Show or hide the recordings (Alt+L)."
        );
    }

    #[test]
    fn the_status_line_names_the_hovered_controls_reason() {
        let unwired = OutputControls::unwired();
        let go_live = GoLiveControl::from_status(None, None, 1);
        let record = RecordControl::from_status(None, None);
        let camera = VirtualCameraControl::from_status(
            Some(&VirtualCameraStatus::Unsupported {
                reason: "Not in this build.".into(),
            }),
            None,
            true,
        );
        let line = |hovered, camera_error| StatusLine {
            hovered,
            camera_error,
            go_live: &go_live,
            record: &record,
            record_note: None,
            follow_up: None,
            camera: &camera,
            outputs: &unwired,
            keys: default_keys(),
        };
        assert_eq!(line(None, None).text(), say(IDLE_STATUS));
        assert_eq!(
            line(Some(Hint::GoLive), None).text(),
            en(Key::GoLiveChecking)
        );
        assert_eq!(
            line(Some(Hint::Record), None).text(),
            en(Key::RecordChecking)
        );
        assert_eq!(line(Some(Hint::Replay), None).text(), say(REPLAY_UNWIRED));
        assert_eq!(
            line(Some(Hint::Screenshot), None).text(),
            say(SCREENSHOT_UNWIRED)
        );
        assert_eq!(
            line(Some(Hint::VirtualCamera), None).text(),
            "Not in this build."
        );
        assert!(line(Some(Hint::Chat), None).text().contains("+Shift+C"));
        assert!(line(Some(Hint::Readout), None).text().contains("+Shift+P"));

        let error: SharedString = "Could not start the virtual camera.".into();
        assert_eq!(line(None, Some(&error)).text(), error);
        // Hovering a control still explains that control.
        assert_eq!(
            line(Some(Hint::Record), Some(&error)).text(),
            en(Key::RecordChecking)
        );
    }

    #[test]
    fn the_idle_line_tells_what_the_recorder_does() {
        let unwired = OutputControls::unwired();
        let go_live = GoLiveControl::from_status(None, None, 0);
        let camera =
            VirtualCameraControl::from_status(Some(&VirtualCameraStatus::Ready), None, true);
        let text = |record: &RecordControl, camera_error| {
            StatusLine {
                hovered: None,
                camera_error,
                go_live: &go_live,
                record,
                record_note: None,
                follow_up: None,
                camera: &camera,
                outputs: &unwired,
                keys: default_keys(),
            }
            .text()
        };
        let ready = RecordControl::from_status(Some(&ready(None, None)), None);
        assert_eq!(text(&ready, None), SETUP);
        let running = RecordControl::from_status(Some(&recording(2)), None);
        assert_eq!(text(&running, None), "Recording to Clip.mp4");
        // A fresh camera error is shown first.
        let error: SharedString = "Could not start the virtual camera.".into();
        assert_eq!(text(&running, Some(&error)), error);
        // Nothing from the recorder: the general sentence.
        let unavailable = RecordControl::from_status(
            Some(&RecorderStatus::Unavailable {
                reason: "Not in this build.".into(),
            }),
            None,
        );
        assert_eq!(text(&unavailable, None), say(IDLE_STATUS));
    }

    fn clip() -> PathBuf {
        Path::new("Videos").join("Open Record").join("Clip.mp4")
    }

    #[test]
    fn a_saved_recording_offers_show_in_folder_until_the_next_start() {
        let follow_up = RecordFollowUp::from_status;
        let saved = ready(Some("Clip.mp4"), None);
        let show = Some(RecordFollowUp::ShowInFolder(clip()));
        assert_eq!(follow_up(Some(&saved), None, false), show);
        // A recording that ended with an error kept its file: shown too.
        let incomplete = ready(
            Some("Clip.mp4"),
            Some("The recording ended with an error; the file was kept."),
        );
        assert_eq!(follow_up(Some(&incomplete), None, false), show);
        // Nothing recorded yet, a start or stop in flight, a recording
        // running: nothing to show.
        assert_eq!(follow_up(Some(&ready(None, None)), None, false), None);
        assert_eq!(
            follow_up(Some(&saved), Some(RecordAction::Start), false),
            None
        );
        assert_eq!(
            follow_up(Some(&RecorderStatus::Starting), None, false),
            None
        );
        assert_eq!(follow_up(Some(&recording(3)), None, false), None);
        assert_eq!(follow_up(None, None, false), None);
    }

    #[test]
    fn a_start_that_failed_on_the_folder_links_to_the_recording_settings() {
        let follow_up = RecordFollowUp::from_status;
        let failed = ready(
            Some("Clip.mp4"),
            Some("Could not start recording: The folder is not available."),
        );
        assert_eq!(
            follow_up(Some(&failed), None, true),
            Some(RecordFollowUp::OpenSettings)
        );
        // Any other failure keeps the last file at hand.
        assert_eq!(
            follow_up(Some(&failed), None, false),
            Some(RecordFollowUp::ShowInFolder(clip()))
        );
        // The link goes with the sentence that explains it.
        assert_eq!(
            follow_up(Some(&ready(Some("Clip.mp4"), None)), None, true),
            Some(RecordFollowUp::ShowInFolder(clip()))
        );
        let first_start = ready(
            None,
            Some("Could not start recording: There is no Videos folder."),
        );
        assert_eq!(
            follow_up(Some(&first_start), None, true),
            Some(RecordFollowUp::OpenSettings)
        );
    }

    #[test]
    fn a_saves_note_stays_under_the_pointer_on_its_control() {
        let go_live = GoLiveControl::from_status(None, None, 0);
        let record = RecordControl::from_status(Some(&ready(None, None)), None);
        let camera =
            VirtualCameraControl::from_status(Some(&VirtualCameraStatus::Ready), None, true);
        let saved = RecordFollowUp::ShowSaved(clip());
        let note: SharedString = "Replay saved as Clip.mp4.".into();
        let outputs = OutputControls::new(
            [true, true],
            [false, false],
            Some(note.clone()),
            Some(&saved),
        );
        let saving = OutputControls::new(
            [true, true],
            [true, false],
            Some(note.clone()),
            Some(&saved),
        );
        let line = |hovered, outputs| StatusLine {
            hovered,
            camera_error: None,
            go_live: &go_live,
            record: &record,
            record_note: None,
            follow_up: None,
            camera: &camera,
            outputs,
            keys: default_keys(),
        };
        for hovered in [None, Some(Hint::Replay), Some(Hint::Screenshot)] {
            assert_eq!(line(hovered, &outputs).text(), note);
            assert_eq!(line(hovered, &outputs).shown_follow_up(), Some(&saved));
        }
        // Another control explains itself.
        assert_eq!(
            line(Some(Hint::Record), &outputs).shown_follow_up(),
            Some(&saved)
        );
        // While a save runs, the line says so.
        assert_eq!(line(Some(Hint::Replay), &saving).text(), say(REPLAY_SAVING));
        assert_eq!(
            line(Some(Hint::Replay), &saving).shown_follow_up(),
            Some(&saved)
        );
    }

    #[test]
    fn the_follow_up_goes_with_the_recorders_sentence() {
        let unwired = OutputControls::unwired();
        let go_live = GoLiveControl::from_status(None, None, 0);
        let camera =
            VirtualCameraControl::from_status(Some(&VirtualCameraStatus::Ready), None, true);
        let record = RecordControl::from_status(Some(&ready(Some("Clip.mp4"), None)), None);
        let show = RecordFollowUp::ShowInFolder(clip());
        let missing: SharedString = en(RECORDING_MISSING).into();
        let error: SharedString = "Could not start the virtual camera.".into();
        let line = |hovered, camera_error, record_note| StatusLine {
            hovered,
            camera_error,
            go_live: &go_live,
            record: &record,
            record_note,
            follow_up: Some(&show),
            camera: &camera,
            outputs: &unwired,
            keys: default_keys(),
        };
        assert_eq!(line(None, None, None).text(), "Saved Clip.mp4");
        assert_eq!(line(None, None, None).shown_follow_up(), Some(&show));
        // A file found gone is said in place of "Saved …"; the action stays
        // so it can be tried again.
        assert_eq!(
            line(None, None, Some(&missing)).text(),
            en(RECORDING_MISSING)
        );
        assert_eq!(
            line(None, None, Some(&missing)).shown_follow_up(),
            Some(&show)
        );
        // A camera error takes the whole line, a hovered control does not.
        assert_eq!(
            line(Some(Hint::Chat), None, None).shown_follow_up(),
            Some(&show)
        );
        assert_eq!(line(None, Some(&error), None).shown_follow_up(), None);
        assert_eq!(line(None, Some(&error), Some(&missing)).text(), error);
    }

    #[test]
    fn follow_up_texts_are_short_and_plain() {
        let show = RecordFollowUp::ShowInFolder(clip());
        assert_eq!(show.label(), "Show in folder");
        assert_eq!(RecordFollowUp::OpenSettings.label(), "Settings");
        for follow_up in [show, RecordFollowUp::OpenSettings] {
            let description = follow_up.description();
            assert!(description.ends_with('.'), "{description}");
            assert!(description.chars().count() <= STATUS_BUDGET);
        }
        for language in Language::ALL {
            let missing = text(RECORDING_MISSING, language);
            assert!(missing.chars().count() <= STATUS_BUDGET, "{missing}");
            assert!(missing.ends_with('.'), "{missing}");
        }
    }

    #[test]
    fn every_fixed_status_text_fits_the_smallest_window() {
        let hints = [
            None,
            Some(Hint::GoLive),
            Some(Hint::Record),
            Some(Hint::VirtualCamera),
            Some(Hint::Replay),
            Some(Hint::Screenshot),
            Some(Hint::Readout),
            Some(Hint::Library),
            Some(Hint::Chat),
        ];
        let cameras = [
            (None, None),
            (Some(VirtualCameraStatus::Ready), None),
            (Some(VirtualCameraStatus::Running), None),
            (Some(VirtualCameraStatus::Ready), Some(CameraAction::Start)),
            (Some(VirtualCameraStatus::Running), Some(CameraAction::Stop)),
            (Some(VirtualCameraStatus::Ready), Some(CameraAction::Setup)),
        ];
        // The recorder's own sentences (setup, reasons, problems) come from
        // a port; these use the launcher's longest setup and the longest
        // name the recorder gives a file.
        let records = [
            (None, None),
            (Some(ready(None, None)), None),
            (Some(ready(Some(LONGEST_NAME), None)), None),
            (Some(ready(None, None)), Some(RecordAction::Start)),
            (Some(RecorderStatus::Starting), None),
            (
                Some(RecorderStatus::Recording {
                    path: PathBuf::from(LONGEST_NAME),
                    recorded: Duration::from_secs(3_725),
                    note: None,
                    paused: false,
                }),
                None,
            ),
            (Some(recording(3)), Some(RecordAction::Stop)),
            (
                Some(RecorderStatus::Stopping {
                    path: PathBuf::from(LONGEST_NAME),
                }),
                None,
            ),
        ];
        let lives = [
            None,
            Some(live_ready(None)),
            Some(LiveStatus::Starting),
            Some(LiveStatus::Live { destinations: 3 }),
            Some(LiveStatus::Stopping),
        ];
        // Every state of Replay and Screenshot: unwired, ready, saving.
        let mut every_output = Vec::new();
        for wired in [[false, false], [true, false], [false, true], [true, true]] {
            for pending in [[false, false], [true, true]] {
                every_output.push(OutputControls::new(wired, pending, None, None));
            }
        }
        for (outputs, language) in every_output
            .iter()
            .flat_map(|outputs| Language::ALL.map(|language| (outputs, language)))
        {
            for live in &lives {
                for channels_on in [0, 2] {
                    let go_live =
                        GoLiveControl::from_status_in(live.as_ref(), None, channels_on, language);
                    for (record_status, record_pending) in &records {
                        let record = RecordControl::from_status_in(
                            record_status.as_ref(),
                            *record_pending,
                            language,
                        );
                        for (status, pending) in &cameras {
                            let camera =
                                VirtualCameraControl::from_status(status.as_ref(), *pending, true);
                            for hovered in hints {
                                let text = StatusLine {
                                    hovered,
                                    camera_error: None,
                                    go_live: &go_live,
                                    record: &record,
                                    record_note: None,
                                    follow_up: None,
                                    camera: &camera,
                                    outputs,
                                    keys: default_keys(),
                                }
                                .text();
                                assert!(
                                    text.chars().count() <= STATUS_BUDGET,
                                    "{text:?} is longer than {STATUS_BUDGET} characters"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}
