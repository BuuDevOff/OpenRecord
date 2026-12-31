//! System notifications (ADR-0065).
//!
//! A notice never holds a path, a stream key, a URL, a window title or a
//! file name: its text can appear on the lock screen. Logs name the topic,
//! never the text. [`SystemNotifier::post`] only queues, so a control
//! thread may call it; a real-time thread (audio callback, mux loop) never
//! does. Delivery is not reported.

use thiserror::Error;

/// What a notice is about. A later notice on the same topic replaces
/// the earlier one where the system supports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NoticeTopic {
    /// A recording started, stopped or failed.
    Recording,
    /// A stream started, stopped or failed.
    Stream,
    /// Disk space or the recordings folder.
    Storage,
    /// Recordings left by a crash.
    Recovery,
    /// A replay saved (ADR-0247).
    Replay,
    /// What is recorded or streamed misses some of its sound.
    Sound,
    /// A rule of Advanced Automation was turned off (ADR-0466).
    Automation,
}

impl NoticeTopic {
    /// Stable tag handed to the system: "recording", "stream",
    /// "storage", "recovery", "replay", "sound", "automation".
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Recording => "recording",
            Self::Stream => "stream",
            Self::Storage => "storage",
            Self::Recovery => "recovery",
            Self::Replay => "replay",
            Self::Sound => "sound",
            Self::Automation => "automation",
        }
    }
}

/// One notice.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Notice {
    /// What it is about.
    pub topic: NoticeTopic,
    /// One short sentence.
    pub title: String,
    /// One or two short sentences.
    pub body: String,
}

/// Why a notice could not be queued.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum NotifyError {
    /// The build or session has no notifier at all.
    #[error("System notifications are not available.")]
    Unavailable,
}

/// Shows notices outside the window.
pub trait SystemNotifier: Send + Sync {
    /// Queue `notice`; never waits for the system.
    fn post(&self, notice: &Notice) -> Result<(), NotifyError>;

    /// Remove the notice on `topic`, if one is shown.
    fn withdraw(&self, topic: NoticeTopic) -> Result<(), NotifyError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_stable() {
        let tags = [
            NoticeTopic::Recording,
            NoticeTopic::Stream,
            NoticeTopic::Storage,
            NoticeTopic::Recovery,
            NoticeTopic::Replay,
            NoticeTopic::Sound,
        ]
        .map(NoticeTopic::tag);
        assert_eq!(
            tags,
            [
                "recording",
                "stream",
                "storage",
                "recovery",
                "replay",
                "sound"
            ]
        );
    }
}
