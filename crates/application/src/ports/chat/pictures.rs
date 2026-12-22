//! Chat pictures (ADR-0280): the emote pictures and avatars a provider
//! references in a message, read over the network only once the user
//! turned them on.
//!
//! A [`PictureFetcher`] reads one picture by the reference the provider
//! gave ([`ImageRef`](openrecord_domain::chat::ImageRef), usually an
//! HTTPS URL). The reference is untrusted: an adapter reads only from the
//! hosts it was built for, follows no redirect, and stops reading past
//! the size it is given. The service that caches the pictures
//! (`services::chat::pictures`) checks what came back before anything
//! decodes it.

use thiserror::Error;

/// Why a picture was not read. The messages never repeat the reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum PictureFetchError {
    /// The reference is not one this fetcher reads from: not HTTPS, or a
    /// host it was not built for.
    #[error("This picture is not on a server Open Record reads pictures from.")]
    NotAllowed,
    /// The server could not be reached, or the connection broke.
    #[error("The picture's server could not be reached.")]
    Network,
    /// The server answered with something other than the picture.
    #[error("The picture's server did not send it.")]
    Refused,
    /// The picture is larger than the cap.
    #[error("The picture is too large.")]
    TooLarge,
}

/// Reads chat pictures.
pub trait PictureFetcher: Send + Sync {
    /// The bytes of the picture at `reference`, at most `max_bytes`.
    /// Blocks on the network: called on a helper thread, never on the UI
    /// thread or a chat adapter's thread.
    ///
    /// # Errors
    ///
    /// Why the picture was not read.
    fn fetch(&self, reference: &str, max_bytes: u64) -> Result<Vec<u8>, PictureFetchError>;
}

/// A fetcher that reads nothing: every reference is refused. The views'
/// in-memory services use it, so tests and demos contact no server.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoPictures;

impl PictureFetcher for NoPictures {
    fn fetch(&self, _: &str, _: u64) -> Result<Vec<u8>, PictureFetchError> {
        Err(PictureFetchError::NotAllowed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_pictures_reads_nothing() {
        assert_eq!(
            NoPictures.fetch("https://example.invalid/a.png", 1024),
            Err(PictureFetchError::NotAllowed)
        );
    }

    #[test]
    fn errors_never_repeat_the_reference() {
        for error in [
            PictureFetchError::NotAllowed,
            PictureFetchError::Network,
            PictureFetchError::Refused,
            PictureFetchError::TooLarge,
        ] {
            let shown = error.to_string();
            assert!(!shown.contains("http"), "{shown}");
            assert!(shown.ends_with('.'), "{shown}");
        }
    }
}
