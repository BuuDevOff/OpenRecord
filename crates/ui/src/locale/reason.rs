//! Why something failed, as a service says it, in the language of the
//! interface (ADR-0294).
//!
//! The services' errors are typed, and their `Display` is English: it is
//! for the log, and may hold what the system said. The interface maps each
//! error to a key of the catalog here, by its variant, or for an
//! [`ApplicationError`] by its [`ErrorCause`], which has a stable
//! identifier. A [`Reason`] keeps both: English shows the error's own
//! words, with their detail, another language the catalog's. It words
//! itself each time it is shown, so one a page keeps follows a change of
//! language.

use std::fmt;

use openrecord_application::{ApplicationError, ErrorCause};

use super::{current, Key, Language, Sentence};

/// Why something failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reason {
    /// The error's own words.
    english: String,
    /// The same in the catalog; `None` for words that are the same, or are
    /// known, in one language only.
    said: Option<Sentence>,
}

impl Reason {
    /// `error`'s own words in English, `said` in the other languages.
    pub(crate) fn new(error: impl fmt::Display, said: impl Into<Sentence>) -> Self {
        Self {
            english: error.to_string(),
            said: Some(said.into()),
        }
    }

    /// `error`'s own words, which the catalog has in the other languages
    /// under a `service.` identifier.
    pub(crate) fn of(error: &impl fmt::Display) -> Self {
        Self::from(error.to_string())
    }

    /// The reason in `language`: the service's own sentence when the
    /// catalog has it, else what the error comes down to.
    pub(crate) fn said_in(&self, language: Language) -> String {
        if language == Language::English {
            return self.english.clone();
        }
        super::service::translated(&self.english, language)
            .or_else(|| self.said.as_ref().map(|said| said.said_in(language)))
            .unwrap_or_else(|| self.english.clone())
    }
}

/// The reason in the language of the moment.
impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.said_in(current()))
    }
}

/// A sentence a service said in English: the catalog has the other
/// languages of those the app wires, by their words.
impl From<&str> for Reason {
    fn from(english: &str) -> Self {
        Self::from(english.to_owned())
    }
}

impl From<String> for Reason {
    fn from(english: String) -> Self {
        Self {
            english,
            said: None,
        }
    }
}

/// `text`, a sentence a service said through its port, in the language of
/// the moment: the ports carry why something failed as English text.
pub(crate) fn service_words(text: &str) -> String {
    Reason::from(text.to_owned()).to_string()
}

/// The key of `cause`.
pub(crate) fn cause_key(cause: ErrorCause) -> Key {
    match cause {
        ErrorCause::DiskFull => Key::CauseDiskFull,
        ErrorCause::AccessDenied => Key::CauseAccessDenied,
        ErrorCause::ReadOnly => Key::CauseReadOnly,
        ErrorCause::InUse => Key::CauseInUse,
        ErrorCause::Missing => Key::CauseMissing,
        ErrorCause::CredentialsLocked => Key::CauseCredentialsLocked,
        ErrorCause::CredentialsUnavailable => Key::CauseCredentialsUnavailable,
        ErrorCause::SecretUnreadable => Key::CauseSecretUnreadable,
        ErrorCause::SecretTooLong => Key::CauseSecretTooLong,
        ErrorCause::NewerVersion => Key::CauseNewerVersion,
        ErrorCause::Unreadable => Key::CauseUnreadable,
        ErrorCause::TooLarge => Key::CauseTooLarge,
        ErrorCause::NotValid => Key::CauseNotValid,
        ErrorCause::Offline => Key::CauseOffline,
        ErrorCause::Cancelled => Key::CauseCancelled,
        ErrorCause::NotAvailable => Key::CauseNotAvailable,
        ErrorCause::Other => Key::CauseOther,
    }
}

impl From<&ApplicationError> for Reason {
    fn from(error: &ApplicationError) -> Self {
        let words = error.to_string();
        // What an adapter said, without the layer it came from.
        let words = words.strip_prefix("adapter failure: ").unwrap_or(&words);
        Self::new(words, cause_key(error.cause()))
    }
}

impl From<ApplicationError> for Reason {
    fn from(error: ApplicationError) -> Self {
        Self::from(&error)
    }
}

#[cfg(test)]
mod tests {
    use super::super::text;
    use super::*;

    #[test]
    fn every_cause_has_a_key_whose_identifier_is_its_own() {
        for cause in ErrorCause::ALL {
            let key = cause_key(cause);
            assert_eq!(key.id(), format!("reason.{}", cause.id()));
            assert_ne!(
                text(key, Language::English),
                text(key, Language::French),
                "{cause:?}"
            );
        }
    }

    #[test]
    fn a_failure_keeps_its_own_words_in_english_and_is_said_in_french() {
        let locked = ApplicationError::Adapter(
            "secure credential storage is locked or access was denied".to_owned(),
        );
        let reason = Reason::from(&locked);
        let own = "secure credential storage is locked or access was denied";
        assert_eq!(reason.said_in(Language::English), own);
        assert_eq!(
            reason.said_in(Language::French),
            "le coffre d’identifiants du système est verrouillé"
        );
        assert_eq!(reason.to_string(), own);
        let port = Reason::from("The disk is full.".to_owned());
        assert_eq!(port.said_in(Language::French), "Le disque est plein.");
        let unknown = Reason::from("sector 7".to_owned());
        assert_eq!(unknown.said_in(Language::French), "sector 7");
    }
}
