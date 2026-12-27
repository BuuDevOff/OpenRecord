//! The window's notification of a channel whose title was not set on its
//! platform (ADR-0348): it names the channel, as several may go live
//! together. The system is told in the fixed words of
//! [`BackgroundEvent::TitleNotSet`], which name none: they can show on the
//! lock screen.

use openrecord_domain::platform::{self, PlatformId};

use super::notifications::Notification;
use super::system_notices::{BackgroundEvent, TitleProblem};
use crate::locale::{fill, Key, Language};

/// A channel whose title was not set, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleNotSet {
    /// The channel, as the user named it; may be empty.
    pub channel: String,
    /// Its platform.
    pub platform: PlatformId,
    /// Why.
    pub problem: TitleProblem,
}

impl TitleNotSet {
    /// What the window says of it, in `language`; told outside too.
    pub(crate) fn notification(&self, language: Language) -> Notification {
        let platform = platform::find(&self.platform)
            .map_or_else(|| self.platform.as_str(), |platform| platform.name);
        let channel = self.channel.trim();
        let (named, unnamed) = if self.problem == TitleProblem::BroadcastNotOpened {
            (
                Key::NotifyBroadcastNotOpened,
                Key::NotifyBroadcastNotOpenedOn,
            )
        } else {
            (Key::NotifyTitleNotSet, Key::NotifyTitleNotSetOn)
        };
        let title = if channel.is_empty() {
            fill(unnamed, language, &[("platform", platform)])
        } else {
            fill(
                named,
                language,
                &[("channel", channel), ("platform", platform)],
            )
        };
        Notification {
            title: title.into(),
            ..BackgroundEvent::TitleNotSet(self.problem).notification(language)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::NotificationTone;

    fn unset(channel: &str) -> TitleNotSet {
        TitleNotSet {
            channel: channel.into(),
            platform: PlatformId::new("twitch"),
            problem: TitleProblem::Refused,
        }
    }

    #[test]
    fn the_window_names_the_channel_and_the_system_does_not() {
        for (language, named, unnamed) in [
            (
                Language::English,
                "Title not set: nova_plays (Twitch)",
                "Title not set on Twitch",
            ),
            (
                Language::French,
                "Titre non défini\u{a0}: nova_plays (Twitch)",
                "Titre non défini sur Twitch",
            ),
        ] {
            let event = BackgroundEvent::TitleNotSet(TitleProblem::Refused);
            let said = unset("nova_plays").notification(language);
            assert_eq!(said.title, named);
            assert_eq!(said.body, event.notification(language).body);
            assert_eq!(said.tone, NotificationTone::Warning);
            assert_eq!(said.outside, Some(event));
            assert_eq!(unset(" ").notification(language).title, unnamed);
            let outside = event.notice(language);
            assert!(!outside.title.contains("nova") && !outside.body.contains("nova"));
        }
    }
}
