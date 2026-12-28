//! Why a file or an address is not played, in one sentence for the user.
//! None names the file or the address.

use std::io;

use tracing::warn;

/// A file of a kind nothing here reads.
pub(crate) const UNKNOWN_KIND: &str = "This computer cannot read this kind of file.";

/// The sentence for a `kind` file ("video", "audio") that does not open.
pub(crate) fn not_opened(error: &io::Error, kind: &'static str) -> String {
    match error.kind() {
        io::ErrorKind::NotFound => format!("The {kind} file is missing."),
        io::ErrorKind::PermissionDenied => {
            format!("The {kind} file cannot be read: access is denied.")
        }
        cause => {
            warn!(%cause, kind, "a file could not be opened");
            format!("The {kind} file could not be opened.")
        }
    }
}

/// The sentence for a video whose format, `name` when it is known, nothing
/// here decodes.
pub(crate) fn no_decoder(name: Option<&str>) -> String {
    match name {
        Some(name) => format!("This computer has no decoder for this video's format ({name})."),
        None => "This computer has no decoder for this video's format.".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refusals_name_the_cause() {
        let missing = io::ErrorKind::NotFound.into();
        assert_eq!(not_opened(&missing, "video"), "The video file is missing.");
        let denied = io::ErrorKind::PermissionDenied.into();
        assert_eq!(
            not_opened(&denied, "audio"),
            "The audio file cannot be read: access is denied."
        );
        assert_eq!(
            no_decoder(Some("VP9")),
            "This computer has no decoder for this video's format (VP9)."
        );
    }
}
