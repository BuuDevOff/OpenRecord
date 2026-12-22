//! The English table of the reasons a service gives for a failure (ADR-0294).

use super::Key;

/// The keys that are clauses joined into a sentence.
#[cfg(test)]
pub(super) const FRAGMENTS: &[Key] = &[
    Key::CauseDiskFull,
    Key::CauseAccessDenied,
    Key::CauseReadOnly,
    Key::CauseInUse,
    Key::CauseMissing,
    Key::CauseCredentialsLocked,
    Key::CauseCredentialsUnavailable,
    Key::CauseSecretUnreadable,
    Key::CauseSecretTooLong,
    Key::CauseNewerVersion,
    Key::CauseUnreadable,
    Key::CauseTooLarge,
    Key::CauseNotValid,
    Key::CauseOffline,
    Key::CauseCancelled,
    Key::CauseNotAvailable,
    Key::CauseOther,
];

/// The keys of the reasons a service gives for a failure with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // What a failed read or save comes down to (ErrorCause).
    (Key::CauseDiskFull, "the disk is full"),
    (Key::CauseAccessDenied, "the system denied access"),
    (Key::CauseReadOnly, "the disk is read-only"),
    (Key::CauseInUse, "another program is using the file"),
    (Key::CauseMissing, "the file or folder no longer exists"),
    (
        Key::CauseCredentialsLocked,
        "the system's credential store is locked",
    ),
    (
        Key::CauseCredentialsUnavailable,
        "the system's credential store did not answer",
    ),
    (
        Key::CauseSecretUnreadable,
        "the saved secret cannot be read",
    ),
    (
        Key::CauseSecretTooLong,
        "the secret is longer than the credential store takes",
    ),
    (
        Key::CauseNewerVersion,
        "the file was saved by a newer Open Record",
    ),
    (
        Key::CauseUnreadable,
        "the file is damaged or is not the right one",
    ),
    (Key::CauseTooLarge, "the file is too large"),
    (Key::CauseNotValid, "a value is not allowed"),
    (Key::CauseOffline, "the network did not answer"),
    (Key::CauseCancelled, "it was cancelled"),
    (Key::CauseNotAvailable, "this build cannot do it"),
    (
        Key::CauseOther,
        "the system or a file refused it, the log says more",
    ),
];
