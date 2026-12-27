//! What a failed check or update comes down to, for the user (ADR-0036).
//!
//! The adapter says what failed in English, with the words of the network
//! or of the system: that is for the log. A user needs to know what to do
//! next, in their language: the interface has one sentence for each
//! problem here.

use crate::errors::ApplicationError;
use crate::ErrorCause;

/// Why a check or an update failed, as far as the user can act on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UpdateProblem {
    /// GitHub did not answer: no network, most often.
    Unreachable,
    /// GitHub answered that there were too many requests.
    Busy,
    /// GitHub answered something else than what was asked.
    Unavailable,
    /// The download ended before the file did.
    Cut,
    /// The installer is not the one the release names, and was deleted.
    Mismatch,
    /// The release has no checksum for its installer.
    NoChecksum,
    /// The disk is full.
    DiskFull,
    /// The installer could not be written.
    NotSaved,
    /// The installer did not start.
    NotStarted,
    /// None of the others is known to be the reason.
    Other,
}

/// What the adapter's words start with or hold, the more precise first.
const WORDS: &[(&str, UpdateProblem)] = &[
    ("does not match its SHA-256", UpdateProblem::Mismatch),
    ("has no line for", UpdateProblem::NoChecksum),
    ("is malformed", UpdateProblem::NoChecksum),
    ("cannot start the installer", UpdateProblem::NotStarted),
    ("cannot save the installer", UpdateProblem::NotSaved),
    ("cannot keep", UpdateProblem::NotSaved),
    ("cannot create the download folder", UpdateProblem::NotSaved),
    ("the download was cut", UpdateProblem::Cut),
    ("http status: 403", UpdateProblem::Busy),
    ("http status: 429", UpdateProblem::Busy),
    ("http status:", UpdateProblem::Unavailable),
    ("unexpected answer", UpdateProblem::Unavailable),
    ("larger than request limit", UpdateProblem::Unavailable),
    ("cannot download", UpdateProblem::Unreachable),
    ("cannot list the releases", UpdateProblem::Unreachable),
];

impl UpdateProblem {
    /// Every problem.
    pub const ALL: [Self; 10] = [
        Self::Unreachable,
        Self::Busy,
        Self::Unavailable,
        Self::Cut,
        Self::Mismatch,
        Self::NoChecksum,
        Self::DiskFull,
        Self::NotSaved,
        Self::NotStarted,
        Self::Other,
    ];

    /// The problem behind `error`, which a check, a download or the start
    /// of an installer gave.
    #[must_use]
    pub fn of(error: &ApplicationError) -> Self {
        let ApplicationError::Adapter(said) = error else {
            return Self::Other;
        };
        let problem = WORDS
            .iter()
            .find(|(words, _)| said.contains(words))
            .map_or(Self::Other, |(_, problem)| *problem);
        if problem == Self::NotSaved && error.cause() == ErrorCause::DiskFull {
            return Self::DiskFull;
        }
        problem
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;

    #[test]
    fn a_full_disk_is_told_from_a_file_that_cannot_be_written() {
        let full = io::Error::from_raw_os_error(if cfg!(windows) { 112 } else { 28 });
        let denied = io::Error::from_raw_os_error(if cfg!(windows) { 5 } else { 13 });
        for doing in ["save the installer", "keep OpenRecord-0.2.0-setup.exe"] {
            let said =
                |error: &io::Error| ApplicationError::Adapter(format!("cannot {doing}: {error}"));
            assert_eq!(UpdateProblem::of(&said(&full)), UpdateProblem::DiskFull);
            assert_eq!(UpdateProblem::of(&said(&denied)), UpdateProblem::NotSaved);
        }
        // The disk of whoever starts the installer is not this problem.
        let start = ApplicationError::Adapter(format!("cannot start the installer: {denied}"));
        assert_eq!(UpdateProblem::of(&start), UpdateProblem::NotStarted);
    }

    #[test]
    fn what_nobody_wrote_is_no_problem_in_particular() {
        for error in [
            ApplicationError::Adapter("something else".to_owned()),
            ApplicationError::Cancelled,
        ] {
            assert_eq!(UpdateProblem::of(&error), UpdateProblem::Other);
        }
    }
}
