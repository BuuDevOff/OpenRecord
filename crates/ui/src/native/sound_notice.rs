//! The window's notification of an input whose device is missing while the
//! user records or streams, and of its return: it names the input, as a
//! mixer strip does. The system is told in the fixed words of
//! [`BackgroundEvent::InputMissing`] and [`BackgroundEvent::InputBack`],
//! which name none: they can show on the lock screen.

use super::notifications::Notification;
use super::system_notices::BackgroundEvent;
use crate::locale::{fill, Key, Language};

/// An input of the mixer whose device went missing, or came back, while
/// something is recorded or streamed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputNews {
    /// The input, as the mixer names it; may be empty.
    pub input: String,
    /// Whether its device is back; missing otherwise.
    pub back: bool,
}

impl InputNews {
    /// What the window says of it, in `language`; told outside too.
    pub(crate) fn notification(&self, language: Language) -> Notification {
        let (event, named) = if self.back {
            (BackgroundEvent::InputBack, Key::NotifyInputBack)
        } else {
            (BackgroundEvent::InputMissing, Key::NotifyInputMissing)
        };
        let said = event.notification(language);
        let input = self.input.trim();
        if input.is_empty() {
            return said;
        }
        Notification {
            title: fill(named, language, &[("input", input)]).into(),
            ..said
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::NotificationTone;

    fn news(input: &str, back: bool) -> InputNews {
        InputNews {
            input: input.into(),
            back,
        }
    }

    #[test]
    fn the_window_names_the_missing_input_and_the_system_does_not() {
        for (language, back, title, tone) in [
            (
                Language::English,
                false,
                "No sound from Nova mic",
                NotificationTone::Warning,
            ),
            (
                Language::English,
                true,
                "Sound back from Nova mic",
                NotificationTone::Done,
            ),
            (
                Language::French,
                false,
                "Aucun son de l’entrée Nova mic",
                NotificationTone::Warning,
            ),
            (
                Language::French,
                true,
                "Le son de l’entrée Nova mic est revenu",
                NotificationTone::Done,
            ),
        ] {
            let said = news("Nova mic", back).notification(language);
            assert_eq!(said.title, title);
            assert_eq!(said.tone, tone);
            let event = said.outside.expect("told outside");
            assert_eq!(said.body, event.notification(language).body);
            let outside = event.notice(language);
            assert!(!outside.title.contains("Nova") && !outside.body.contains("Nova"));
            // An input without a name is told in the same words as outside.
            assert_eq!(
                news(" ", back).notification(language).title,
                outside.title.as_str()
            );
        }
    }
}
