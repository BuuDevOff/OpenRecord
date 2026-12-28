//! The system's recycle bin (ADR-0228): files the user deletes from the
//! recordings library go there, so they can be restored.
//!
//! On Windows the adapter hands the files to the shell's file operation
//! with undo. Where Open Record cannot reach a recycle bin yet, the
//! adapter refuses by naming the system ([`RecycleBin::unsupported_on`]);
//! it never falls back to removing the files for good. A file that
//! cannot go to the recycle bin (its drive has none, the bin removes
//! files at once, the file is larger than the bin holds) stays where it
//! is, and the error says why (ADR-0241).
//!
//! The port is synchronous and may wait on the disk: call it from a
//! background thread. No error message holds a path.

use std::path::PathBuf;

use thiserror::Error;

/// The name the system gives the place deleted files go to, in English.
#[cfg(windows)]
#[macro_export]
macro_rules! recycle_bin_name {
    () => {
        "Recycle Bin"
    };
}

/// The name the system gives the place deleted files go to, in English.
#[cfg(not(windows))]
#[macro_export]
macro_rules! recycle_bin_name {
    () => {
        "Trash"
    };
}

/// What [`RecycleError::NoRecycleBin`] says.
const NO_BIN: &str = concat!(
    "This drive has no ",
    recycle_bin_name!(),
    ", so Open Record will not delete the file. Delete it yourself if you want it gone."
);

/// What [`RecycleError::RecycleBinOff`] says.
const BIN_OFF: &str = concat!("The ", recycle_bin_name!(), " of this drive removes files at once, so Open Record will not delete the file. Delete it yourself if you want it gone.");

/// What [`RecycleError::TooLargeForRecycleBin`] says.
const BIN_TOO_SMALL: &str = concat!("The file is larger than the ", recycle_bin_name!(), " of this drive can hold, so Open Record will not delete it. Delete it yourself if you want it gone.");

/// What [`RecycleError::NotRecyclable`] says.
const NOT_FOR_THE_BIN: &str = concat!(
    "This file cannot go to the ",
    recycle_bin_name!(),
    ", so Open Record will not delete it. Delete it yourself if you want it gone."
);

/// What [`RecycleError::DeletedForGood`] says.
const GONE_FOR_GOOD: &str = concat!(
    "The system removed the file for good instead of moving it to the ",
    recycle_bin_name!(),
    "."
);

/// Why files did not go to the recycle bin. The sentences are for the
/// user's screen and name no file.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RecycleError {
    /// This system has no recycle bin Open Record can reach yet.
    #[error("Moving files to the trash is not available on {system} yet.")]
    Unsupported {
        /// The system, as its users name it (`macOS`, `Linux`).
        system: &'static str,
    },
    /// None of the files is there any more.
    #[error("The file is no longer there.")]
    Gone,
    /// The operation was cancelled, or the user kept the files when the
    /// system asked whether to delete them for good.
    #[error("The file was kept.")]
    Kept,
    /// The file's drive has no Recycle Bin (a removable drive, a network
    /// share, a drive the system cannot name): the files stay, nothing
    /// is removed for good.
    #[error("{}", NO_BIN)]
    NoRecycleBin,
    /// The Recycle Bin of the file's drive is set to remove files at once
    /// (by the user or by a policy): the files stay.
    #[error("{}", BIN_OFF)]
    RecycleBinOff,
    /// The files are larger than the Recycle Bin of their drive may hold:
    /// the system would remove them for good, so they stay.
    #[error("{}", BIN_TOO_SMALL)]
    TooLargeForRecycleBin,
    /// The system's flags for a delete did not ask for the recycle bin,
    /// and Open Record stopped it: the files stay.
    #[error("{}", NOT_FOR_THE_BIN)]
    NotRecyclable,
    /// The system removed a file for good although it was asked to
    /// recycle it. Never reported as a move to the recycle bin.
    #[error("{}", GONE_FOR_GOOD)]
    DeletedForGood,
    /// The system refused: the file is open in another program, or this
    /// user may not remove it.
    #[error("The system did not move the file. It may be open in another program.")]
    Refused,
}

/// Moves files to the system's recycle bin.
pub trait RecycleBin: Send + Sync {
    /// The system's name when it has no recycle bin Open Record can
    /// reach; `None` where [`RecycleBin::recycle`] works.
    fn unsupported_on(&self) -> Option<&'static str>;

    /// Move `files` to the recycle bin in one operation, so one undo
    /// brings them all back. A file that is not there is skipped. Blocks
    /// until the system answers.
    ///
    /// # Errors
    ///
    /// [`RecycleError::Gone`] when none of `files` is there;
    /// [`RecycleError::DeletedForGood`] when the system removed one of
    /// them although it was asked to recycle it (that file is gone);
    /// otherwise why the files that were there stay.
    fn recycle(&self, files: &[PathBuf]) -> Result<(), RecycleError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_that_keeps_the_file_says_where_to_delete_it() {
        assert_eq!(
            RecycleError::NoRecycleBin.to_string(),
            concat!(
                "This drive has no ",
                recycle_bin_name!(),
                ", so Open Record will not delete the file. Delete it yourself if you want it gone."
            )
        );
        for kept in [
            RecycleError::NoRecycleBin,
            RecycleError::RecycleBinOff,
            RecycleError::TooLargeForRecycleBin,
            RecycleError::NotRecyclable,
        ] {
            let sentence = kept.to_string();
            assert!(sentence.contains("will not delete"), "{sentence}");
            assert!(sentence.ends_with("Delete it yourself if you want it gone."));
            assert!(!sentence.contains("  "), "{sentence}");
        }
        let gone = RecycleError::DeletedForGood.to_string();
        assert!(gone.contains("for good") && gone.contains("instead of"));
    }
}
