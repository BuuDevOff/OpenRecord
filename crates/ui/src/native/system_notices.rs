//! Background events told outside the window too (ADR-0247): a replay
//! saved, a remux finished or failed, a channel that dropped, a recording stopped
//! for low disk space or that ended on its own.
//!
//! A notification that carries a [`BackgroundEvent`] is shown in the
//! window as always and, when the window is not in front and the user
//! left system notifications on, posted to the [`SystemNotifier`] the
//! composition root set (Windows toasts, `openrecord-platform`). What the
//! system shows is the event's own text from the catalog, never the
//! window's notification: that one may name a file, and a system notice
//! can show on the lock screen. When the window comes back to the front,
//! the notices posted while it was away are withdrawn: the window's
//! notification centre holds them.
//!
//! Without a notifier (a build or install where Windows does not know the
//! app's id), and while the window is in front, only the window's own
//! notifications are shown.

use std::sync::Arc;

use openrecord_application::ports::notifications::{Notice, NoticeTopic, SystemNotifier};
use openrecord_application::services::program_output::RecordingEnd;

use super::notifications::{Notification, NotificationTone};
use crate::locale::{text, Key, Language};

/// A background event that is also told outside the window when the
/// window is not in front.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BackgroundEvent {
    /// A replay was saved.
    ReplaySaved,
    /// A replay the user asked for was not.
    ReplayFailed,
    /// A recording was remuxed (converted) to its final container.
    RemuxFinished,
    /// The automatic conversion of a recording failed: there is no
    /// converted copy.
    RemuxFailed,
    /// The title of a channel was not set on its platform at Go Live, and
    /// why.
    TitleNotSet(TitleProblem),
    /// A live channel dropped: it is reconnecting, or it stopped.
    ChannelDropped,
    /// A recording stopped because the disk was nearly full.
    LowSpaceStop,
    /// A recording ended on its own, and why: nobody pressed Stop.
    RecordingEnded(RecordingEnd),
    /// The device of an input is missing while the user records or
    /// streams: its part stays silent.
    InputMissing,
    /// It is back.
    InputBack,
    /// A recording or a stream started without any sound.
    NoSound,
    /// Nothing was heard in a recording or a stream since it started.
    NothingHeard,
    /// What the viewers of a delayed stream did not see was saved.
    DelayClipSaved,
    /// It could not be saved.
    DelayClipFailed,
    /// The clips saved are near the space the user gave them, or past it:
    /// the next ones make the oldest go (ADR-0389).
    ClipsNearLimit,
    /// The oldest clips went to the recycle bin to make room.
    ClipsRemoved,
    /// The clips are past their limit, and none could be moved there.
    ClipsNotRemoved,
    /// A file of the settings could not be read as Open Record started: it
    /// was moved aside, and what it held starts again.
    SetAside(SavedFile),
    /// What became of the settings as Open Record started, when they are
    /// not simply the ones it left.
    Settings(SettingsNews),
    /// A rule of Advanced Automation ran without end and was turned off
    /// (ADR-0466).
    RuleTurnedOff,
}

/// A file Open Record keeps, whose loss the user would notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SavedFile {
    /// The settings: the defaults apply, the recordings folder too.
    Settings,
    /// The channels: the list is empty.
    Channels,
    /// The audio routing: the default one applies.
    Audio,
}

/// What the user has to know of the settings a start found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsNews {
    /// A newer Open Record wrote them: they are left as they are, and what
    /// changes in this run is not kept.
    Newer,
    /// They could not be opened, nor moved aside: what changes in this run
    /// is not kept.
    NotOpened,
    /// The scenes that were open could not be opened again: others, or
    /// none, are, and the file is left as it was.
    ScenesUnread,
    /// The import that waited for this start was applied.
    Imported,
    /// The reset that waited for this start was applied.
    Reset,
    /// It was too, but some of the stream keys could not be deleted.
    ResetKeysLeft,
    /// The change that waited was damaged: nothing was applied.
    ChangeUnreadable,
    /// A newer Open Record prepared it: nothing was applied.
    ChangeNewer,
    /// It could not be applied, and is tried again at the next start.
    ChangeWaits,
}

/// Why a title was not set, as far as the user can act on it (ADR-0341).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TitleProblem {
    /// The account is not connected, or its sign-in is no longer enough.
    Account,
    /// The platform puts the title on a broadcast, and there is not one
    /// open, or several.
    NoBroadcast,
    /// The platform opened no broadcast for the stream: nobody sees it
    /// there yet (ADR-0370).
    BroadcastNotOpened,
    /// The platform refused the title or the category.
    Refused,
    /// The platform could not be reached, or asked to wait.
    Unreachable,
}

impl SettingsNews {
    /// Its title and body keys.
    const fn keys(self) -> (Key, Key) {
        match self {
            Self::Newer => (Key::SettingsNewsNewer, Key::SettingsNewsNewerBody),
            Self::NotOpened => (Key::SettingsNewsNotOpened, Key::SettingsNewsNotOpenedBody),
            Self::ScenesUnread => (Key::SettingsNewsScenes, Key::SettingsNewsScenesBody),
            Self::Imported => (Key::SettingsNewsImported, Key::SettingsNewsImportedBody),
            Self::Reset => (Key::SettingsNewsReset, Key::SettingsNewsResetBody),
            Self::ResetKeysLeft => (Key::SettingsNewsReset, Key::SettingsNewsKeysLeftBody),
            Self::ChangeUnreadable => (Key::SettingsNewsUnchanged, Key::SettingsNewsUnreadableBody),
            Self::ChangeNewer => (
                Key::SettingsNewsUnchanged,
                Key::SettingsNewsPreparedNewerBody,
            ),
            Self::ChangeWaits => (Key::SettingsNewsUnchanged, Key::SettingsNewsWaitsBody),
        }
    }
}

impl BackgroundEvent {
    /// Every event.
    pub const ALL: [Self; 36] = [
        Self::ReplaySaved,
        Self::ReplayFailed,
        Self::RemuxFinished,
        Self::RemuxFailed,
        Self::TitleNotSet(TitleProblem::Account),
        Self::TitleNotSet(TitleProblem::NoBroadcast),
        Self::TitleNotSet(TitleProblem::BroadcastNotOpened),
        Self::TitleNotSet(TitleProblem::Refused),
        Self::TitleNotSet(TitleProblem::Unreachable),
        Self::ChannelDropped,
        Self::LowSpaceStop,
        Self::RecordingEnded(RecordingEnd::Write),
        Self::RecordingEnded(RecordingEnd::Stalled),
        Self::RecordingEnded(RecordingEnd::Pipeline),
        Self::InputMissing,
        Self::InputBack,
        Self::NoSound,
        Self::NothingHeard,
        Self::DelayClipSaved,
        Self::DelayClipFailed,
        Self::ClipsNearLimit,
        Self::ClipsRemoved,
        Self::ClipsNotRemoved,
        Self::SetAside(SavedFile::Settings),
        Self::SetAside(SavedFile::Channels),
        Self::SetAside(SavedFile::Audio),
        Self::Settings(SettingsNews::Newer),
        Self::Settings(SettingsNews::NotOpened),
        Self::Settings(SettingsNews::ScenesUnread),
        Self::Settings(SettingsNews::Imported),
        Self::Settings(SettingsNews::Reset),
        Self::Settings(SettingsNews::ResetKeysLeft),
        Self::Settings(SettingsNews::ChangeUnreadable),
        Self::Settings(SettingsNews::ChangeNewer),
        Self::Settings(SettingsNews::ChangeWaits),
        Self::RuleTurnedOff,
    ];

    /// The topic its notice replaces on.
    pub(crate) const fn topic(self) -> NoticeTopic {
        match self {
            Self::ReplaySaved
            | Self::ReplayFailed
            | Self::DelayClipSaved
            | Self::DelayClipFailed => NoticeTopic::Replay,
            Self::RemuxFinished | Self::RemuxFailed | Self::RecordingEnded(_) => {
                NoticeTopic::Recording
            }
            Self::TitleNotSet(_) | Self::ChannelDropped => NoticeTopic::Stream,
            Self::InputMissing | Self::InputBack | Self::NoSound | Self::NothingHeard => {
                NoticeTopic::Sound
            }
            Self::ClipsNearLimit
            | Self::ClipsRemoved
            | Self::ClipsNotRemoved
            | Self::LowSpaceStop
            | Self::SetAside(_)
            | Self::Settings(_) => NoticeTopic::Storage,
            Self::RuleTurnedOff => NoticeTopic::Automation,
        }
    }

    /// Its title and body keys.
    const fn keys(self) -> (Key, Key) {
        match self {
            Self::ReplaySaved => (
                Key::SystemNoticeReplaySaved,
                Key::SystemNoticeReplaySavedBody,
            ),
            Self::ReplayFailed => (
                Key::SystemNoticeReplayFailed,
                Key::SystemNoticeReplayFailedBody,
            ),
            Self::RemuxFinished => (Key::SystemNoticeRemuxDone, Key::SystemNoticeRemuxDoneBody),
            Self::RemuxFailed => (
                Key::SystemNoticeRemuxFailed,
                Key::SystemNoticeRemuxFailedBody,
            ),
            Self::TitleNotSet(TitleProblem::BroadcastNotOpened) => (
                Key::SystemNoticeBroadcastNotOpened,
                Key::SystemNoticeBroadcastNotOpenedBody,
            ),
            Self::TitleNotSet(problem) => (
                Key::SystemNoticeTitleNotSet,
                match problem {
                    TitleProblem::Account => Key::SystemNoticeTitleNotSetBody,
                    TitleProblem::NoBroadcast | TitleProblem::BroadcastNotOpened => {
                        Key::SystemNoticeTitleNoBroadcastBody
                    }
                    TitleProblem::Refused => Key::SystemNoticeTitleRefusedBody,
                    TitleProblem::Unreachable => Key::SystemNoticeTitleUnreachableBody,
                },
            ),
            Self::ChannelDropped => (
                Key::SystemNoticeChannelDropped,
                Key::SystemNoticeChannelDroppedBody,
            ),
            Self::LowSpaceStop => (Key::SystemNoticeLowSpace, Key::SystemNoticeLowSpaceBody),
            Self::RecordingEnded(end) => (
                Key::SystemNoticeRecordingEnded,
                match end {
                    RecordingEnd::Write => Key::SystemNoticeRecordingWriteBody,
                    RecordingEnd::Stalled => Key::SystemNoticeRecordingStalledBody,
                    RecordingEnd::Pipeline => Key::SystemNoticeRecordingPipelineBody,
                },
            ),
            Self::InputMissing => (
                Key::SystemNoticeInputMissing,
                Key::SystemNoticeInputMissingBody,
            ),
            Self::InputBack => (Key::SystemNoticeInputBack, Key::SystemNoticeInputBackBody),
            Self::NoSound => (Key::SystemNoticeNoSound, Key::SystemNoticeNoSoundBody),
            Self::NothingHeard => (
                Key::SystemNoticeNothingHeard,
                Key::SystemNoticeNothingHeardBody,
            ),
            Self::DelayClipSaved => (Key::SystemNoticeDelayClip, Key::SystemNoticeDelayClipBody),
            Self::DelayClipFailed => (
                Key::SystemNoticeDelayClipFailed,
                Key::SystemNoticeDelayClipFailedBody,
            ),
            Self::ClipsNearLimit => (Key::SystemNoticeClipsNear, Key::SystemNoticeClipsNearBody),
            Self::ClipsRemoved => (
                Key::SystemNoticeClipsRemoved,
                Key::SystemNoticeClipsRemovedBody,
            ),
            Self::ClipsNotRemoved => (
                Key::SystemNoticeClipsNotRemoved,
                Key::SystemNoticeClipsNotRemovedBody,
            ),
            Self::SetAside(SavedFile::Settings) => (
                Key::SystemNoticeSettingsAside,
                Key::SystemNoticeSettingsAsideBody,
            ),
            Self::SetAside(SavedFile::Channels) => (
                Key::SystemNoticeChannelsAside,
                Key::SystemNoticeChannelsAsideBody,
            ),
            Self::SetAside(SavedFile::Audio) => {
                (Key::SystemNoticeAudioAside, Key::SystemNoticeAudioAsideBody)
            }
            Self::Settings(news) => news.keys(),
            Self::RuleTurnedOff => (
                Key::SystemNoticeRuleTurnedOff,
                Key::SystemNoticeRuleTurnedOffBody,
            ),
        }
    }

    /// What the system shows of it, in `language`: fixed text that names
    /// no file, folder, channel or window.
    pub(crate) fn notice(self, language: Language) -> Notice {
        let (title, body) = self.keys();
        Notice {
            topic: self.topic(),
            title: text(title, language).to_owned(),
            body: text(body, language).to_owned(),
        }
    }

    /// The window's notification of it when only the event is known, as
    /// when code off the UI thread posts it
    /// ([`super::NotificationInbox::post_event`]): the same text, told
    /// outside too.
    pub(crate) fn notification(self, language: Language) -> Notification {
        let (title, body) = self.keys();
        let tone = match self {
            Self::ReplaySaved
            | Self::RemuxFinished
            | Self::InputBack
            | Self::DelayClipSaved
            | Self::ClipsRemoved
            | Self::Settings(SettingsNews::Imported | SettingsNews::Reset) => {
                NotificationTone::Done
            }
            Self::ReplayFailed
            | Self::RemuxFailed
            | Self::NoSound
            | Self::DelayClipFailed
            | Self::RecordingEnded(_) => NotificationTone::Failure,
            Self::TitleNotSet(_)
            | Self::ChannelDropped
            | Self::LowSpaceStop
            | Self::ClipsNearLimit
            | Self::ClipsNotRemoved
            | Self::InputMissing
            | Self::NothingHeard
            | Self::SetAside(_)
            | Self::Settings(_)
            | Self::RuleTurnedOff => NotificationTone::Warning,
        };
        Notification::new(tone, text(title, language))
            .with_body(text(body, language))
            .told_outside(self)
    }
}

/// What became of an event offered to the system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Told {
    /// Posted to the system.
    Posted,
    /// The window is in front: its own notification is enough.
    InFront,
    /// The user turned system notifications off.
    TurnedOff,
    /// There is no system notifier, or it refused.
    Unavailable,
}

/// Whether an event goes to the system: only while the window is not in
/// front, and the user left system notifications on.
pub(crate) const fn tells_system(in_front: bool, enabled: bool) -> Told {
    match (in_front, enabled) {
        (true, _) => Told::InFront,
        (false, false) => Told::TurnedOff,
        (false, true) => Told::Posted,
    }
}

/// The window's side of system notifications: the notifier, the user's
/// switch, whether the window is in front, and the topics posted while it
/// was not.
pub(crate) struct Outside {
    notifier: Option<Arc<dyn SystemNotifier>>,
    enabled: bool,
    in_front: bool,
    posted: Vec<NoticeTopic>,
}

impl Default for Outside {
    /// No notifier: nothing leaves the window.
    fn default() -> Self {
        Self::new(None, true)
    }
}

impl Outside {
    /// Over `notifier`, on when `enabled`; the window counts as in front
    /// until told otherwise.
    pub(crate) fn new(notifier: Option<Arc<dyn SystemNotifier>>, enabled: bool) -> Self {
        Self {
            notifier,
            enabled,
            in_front: true,
            posted: Vec::new(),
        }
    }

    /// Whether a notifier stands behind it.
    pub(crate) fn available(&self) -> bool {
        self.notifier.is_some()
    }

    /// Whether the user's switch is on.
    pub(crate) fn enabled(&self) -> bool {
        self.enabled
    }

    /// Offer `event` to the system, in `language`.
    pub(crate) fn tell(&mut self, event: BackgroundEvent, language: Language) -> Told {
        let Some(notifier) = &self.notifier else {
            return Told::Unavailable;
        };
        let told = tells_system(self.in_front, self.enabled);
        if told != Told::Posted {
            return told;
        }
        if notifier.post(&event.notice(language)).is_err() {
            return Told::Unavailable;
        }
        let topic = event.topic();
        if !self.posted.contains(&topic) {
            self.posted.push(topic);
        }
        Told::Posted
    }

    /// The window came to the front or went from it. Coming back withdraws
    /// what was posted while it was away.
    pub(crate) fn set_in_front(&mut self, in_front: bool) {
        self.in_front = in_front;
        if in_front {
            self.withdraw_posted();
        }
    }

    /// The user turned system notifications on or off. Off withdraws what
    /// is still shown.
    pub(crate) fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.withdraw_posted();
        }
    }

    fn withdraw_posted(&mut self) {
        let posted = std::mem::take(&mut self.posted);
        if let Some(notifier) = &self.notifier {
            for topic in posted {
                // A notifier that went away has nothing left to withdraw.
                let _ = notifier.withdraw(topic);
            }
        }
    }
}

#[cfg(test)]
#[path = "system_notices_tests.rs"]
mod tests;
