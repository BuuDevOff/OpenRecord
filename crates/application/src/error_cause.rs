//! What an [`ApplicationError`] comes down to, by a stable identifier
//! (ADR-0294).
//!
//! The text of an error is English and may hold what the system said: it
//! is for the log. The interface says a failure in the language the user
//! chose, so it needs something to look a sentence up by. A variant of
//! [`ErrorCause`] is that: its identifier never changes once shipped.
//!
//! Adapters put their failures into text ([`ApplicationError::Adapter`]),
//! so the cause is read back from it: from the number the system gives an
//! input or output failure, which every language of the system writes the
//! same ("os error 5"), then from the fixed words of our own adapters. A
//! text nothing here knows is [`ErrorCause::Other`], never a wrong cause.

use openrecord_domain::DomainError;

use crate::ApplicationError;

/// What a failure comes down to, for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorCause {
    /// The disk holds no more.
    DiskFull,
    /// The system does not let this user do it.
    AccessDenied,
    /// The disk or the file cannot be written.
    ReadOnly,
    /// Another program, or this one, holds the file.
    InUse,
    /// A file, a folder or an entry is not there.
    Missing,
    /// The system's credential store is locked.
    CredentialsLocked,
    /// The system's credential store failed or is not there.
    CredentialsUnavailable,
    /// The secret stored cannot be read back.
    SecretUnreadable,
    /// The secret is longer than the store takes.
    SecretTooLong,
    /// The file was written by a newer version.
    NewerVersion,
    /// The file is not one of ours, or is damaged.
    Unreadable,
    /// The file or what it holds is too large.
    TooLarge,
    /// A value is outside what is allowed.
    NotValid,
    /// The network did not answer.
    Offline,
    /// The operation was cancelled.
    Cancelled,
    /// This system or this build cannot do it.
    NotAvailable,
    /// None of the others is known to be the cause.
    Other,
}

impl ErrorCause {
    /// Every cause.
    pub const ALL: [Self; 17] = [
        Self::DiskFull,
        Self::AccessDenied,
        Self::ReadOnly,
        Self::InUse,
        Self::Missing,
        Self::CredentialsLocked,
        Self::CredentialsUnavailable,
        Self::SecretUnreadable,
        Self::SecretTooLong,
        Self::NewerVersion,
        Self::Unreadable,
        Self::TooLarge,
        Self::NotValid,
        Self::Offline,
        Self::Cancelled,
        Self::NotAvailable,
        Self::Other,
    ];

    /// The stable identifier of the cause.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::DiskFull => "disk_full",
            Self::AccessDenied => "access_denied",
            Self::ReadOnly => "read_only",
            Self::InUse => "in_use",
            Self::Missing => "missing",
            Self::CredentialsLocked => "credentials_locked",
            Self::CredentialsUnavailable => "credentials_unavailable",
            Self::SecretUnreadable => "secret_unreadable",
            Self::SecretTooLong => "secret_too_long",
            Self::NewerVersion => "newer_version",
            Self::Unreadable => "unreadable",
            Self::TooLarge => "too_large",
            Self::NotValid => "not_valid",
            Self::Offline => "offline",
            Self::Cancelled => "cancelled",
            Self::NotAvailable => "not_available",
            Self::Other => "other",
        }
    }

    /// The cause `text`, what an adapter said, names.
    #[must_use]
    pub fn of_text(text: &str) -> Self {
        if let Some(cause) = system_error(text).and_then(Self::of_system_error) {
            return cause;
        }
        WORDS
            .iter()
            .find(|(words, _)| text.contains(words))
            .map_or(Self::Other, |(_, cause)| *cause)
    }

    /// The cause of the [`ApplicationError`] whose text is `text`, the same
    /// as [`ApplicationError::cause`] gives: for a port that carries the
    /// failure as text. `None` for a text no such error writes; an adapter's
    /// words nothing here knows are [`Self::Other`].
    #[must_use]
    pub fn of_failure(text: &str) -> Option<Self> {
        if let Some(said) = text.strip_prefix(ADAPTER) {
            return Some(Self::of_text(said));
        }
        FAILURES
            .iter()
            .find(|(start, _)| text.starts_with(start))
            .map(|(_, cause)| *cause)
    }

    /// The cause the system's error number `code` names, if it is one of
    /// those a user can act on.
    const fn of_system_error(code: i32) -> Option<Self> {
        if cfg!(windows) {
            match code {
                39 | 112 => Some(Self::DiskFull),
                5 => Some(Self::AccessDenied),
                19 => Some(Self::ReadOnly),
                32 | 33 => Some(Self::InUse),
                2 | 3 | 15 | 53 | 67 => Some(Self::Missing),
                10_050..=10_061 | 11_001..=11_004 => Some(Self::Offline),
                _ => None,
            }
        } else {
            match code {
                28 => Some(Self::DiskFull),
                1 | 13 => Some(Self::AccessDenied),
                30 => Some(Self::ReadOnly),
                16 | 26 => Some(Self::InUse),
                2 => Some(Self::Missing),
                _ => None,
            }
        }
    }
}

/// What [`ApplicationError::Adapter`] writes before the adapter's words.
const ADAPTER: &str = "adapter failure: ";

/// What the other variants of [`ApplicationError`] write first.
const FAILURES: [(&str, ErrorCause); 5] = [
    ("entity not found: ", ErrorCause::Missing),
    ("invariant violated: ", ErrorCause::NotValid),
    ("invalid state transition: ", ErrorCause::NotValid),
    ("operation cancelled", ErrorCause::Cancelled),
    (
        "not implemented on this platform: ",
        ErrorCause::NotAvailable,
    ),
];

/// The number in "(os error 5)", which `std::io::Error` writes after what
/// the system said.
fn system_error(text: &str) -> Option<i32> {
    let (_, after) = text.rsplit_once("(os error ")?;
    after.split_once(')')?.0.parse().ok()
}

/// Words the adapters of this workspace write, and the cause they name,
/// the more precise first.
const WORDS: &[(&str, ErrorCause)] = &[
    ("disk is full", ErrorCause::DiskFull),
    ("disk full", ErrorCause::DiskFull),
    ("no storage space", ErrorCause::DiskFull),
    ("storage is locked", ErrorCause::CredentialsLocked),
    (
        "secure credential storage",
        ErrorCause::CredentialsUnavailable,
    ),
    ("secret is unreadable", ErrorCause::SecretUnreadable),
    (
        "stored credentials match",
        ErrorCause::CredentialsUnavailable,
    ),
    ("secret exceeds", ErrorCause::SecretTooLong),
    ("permission denied", ErrorCause::AccessDenied),
    ("read-only", ErrorCause::ReadOnly),
    ("already open", ErrorCause::InUse),
    ("resource busy", ErrorCause::InUse),
    ("newer Open Record", ErrorCause::NewerVersion),
    ("newer version", ErrorCause::NewerVersion),
    ("format version", ErrorCause::NewerVersion),
    ("larger than", ErrorCause::TooLarge),
    ("too large", ErrorCause::TooLarge),
    ("not an Open Record", ErrorCause::Unreadable),
    (
        "is not valid and could not be moved",
        ErrorCause::Unreadable,
    ),
    ("could not be read", ErrorCause::Unreadable),
    ("is not readable", ErrorCause::Unreadable),
    ("entity not found", ErrorCause::Missing),
    ("not found", ErrorCause::Missing),
    ("cannot list the releases", ErrorCause::Offline),
    ("timed out", ErrorCause::Offline),
    ("not valid", ErrorCause::NotValid),
    ("out of bounds", ErrorCause::NotValid),
    ("is above 100", ErrorCause::NotValid),
    ("is not one of its steps", ErrorCause::NotValid),
    ("not an absolute path", ErrorCause::NotValid),
    ("name cannot be stored", ErrorCause::NotValid),
    ("keeps no stream", ErrorCause::NotAvailable),
];

impl ApplicationError {
    /// What this failure comes down to, for the interface to say in the
    /// language the user chose. The text of the error is for the log.
    #[must_use]
    pub fn cause(&self) -> ErrorCause {
        match self {
            Self::Domain(DomainError::NotFound(_)) => ErrorCause::Missing,
            Self::Domain(_) => ErrorCause::NotValid,
            Self::Cancelled => ErrorCause::Cancelled,
            Self::NotImplemented(_) => ErrorCause::NotAvailable,
            Self::Adapter(text) => ErrorCause::of_text(text),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::io;

    use super::*;

    #[test]
    fn identifiers_are_unique_and_do_not_change() {
        let ids: HashSet<&str> = ErrorCause::ALL.iter().map(|cause| cause.id()).collect();
        assert_eq!(ids.len(), ErrorCause::ALL.len());
        assert_eq!(ErrorCause::DiskFull.id(), "disk_full");
        assert_eq!(ErrorCause::Other.id(), "other");
    }

    #[test]
    fn a_system_failure_is_known_by_its_number_in_any_language() {
        let cases = if cfg!(windows) {
            [(112, ErrorCause::DiskFull), (5, ErrorCause::AccessDenied)]
        } else {
            [(28, ErrorCause::DiskFull), (13, ErrorCause::AccessDenied)]
        };
        for (code, cause) in cases {
            let error = io::Error::from_raw_os_error(code);
            let said =
                ApplicationError::Adapter(format!("cannot access preferences.json: {error}"));
            assert_eq!(said.cause(), cause, "{said}");
        }
        assert_eq!(system_error("Accès refusé. (os error 5)"), Some(5));
        assert_eq!(system_error("no number (os error x)"), None);
        assert_eq!(system_error("nothing"), None);
    }

    #[test]
    fn the_text_of_a_failure_names_the_cause_the_failure_has() {
        for error in [
            ApplicationError::Domain(DomainError::NotFound("scene 3".to_owned())),
            ApplicationError::Domain(DomainError::InvariantViolated("two".to_owned())),
            ApplicationError::Domain(DomainError::InvalidStateTransition("off".to_owned())),
            ApplicationError::Adapter("the disk is full".to_owned()),
            ApplicationError::Adapter("something nobody wrote".to_owned()),
            ApplicationError::Cancelled,
            ApplicationError::NotImplemented("sound"),
        ] {
            let text = error.to_string();
            assert_eq!(ErrorCause::of_failure(&text), Some(error.cause()), "{text}");
        }
        assert_eq!(ErrorCause::of_failure("the disk is full"), None);
    }

    #[test]
    fn the_words_of_our_adapters_name_their_cause() {
        for (text, cause) in [
            (
                "secure credential storage is locked or access was denied",
                ErrorCause::CredentialsLocked,
            ),
            (
                "secure credential storage failed",
                ErrorCause::CredentialsUnavailable,
            ),
            (
                "the file is not an Open Record effect preset",
                ErrorCause::Unreadable,
            ),
            (
                "the preset was exported by a newer Open Record (format version 9)",
                ErrorCause::NewerVersion,
            ),
            ("the workspace state is not valid", ErrorCause::NotValid),
            ("something nobody wrote", ErrorCause::Other),
        ] {
            let error = ApplicationError::Adapter(text.to_owned());
            assert_eq!(error.cause(), cause, "{text}");
        }
        let gone = ApplicationError::Domain(DomainError::NotFound("scene 3".to_owned()));
        assert_eq!(gone.cause(), ErrorCause::Missing);
        assert_eq!(ApplicationError::Cancelled.cause(), ErrorCause::Cancelled);
    }
}
