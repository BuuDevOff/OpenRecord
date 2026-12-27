//! Setting a stream's title and category on its platform (TASK.md
//! section 9, ADR-0190).
//!
//! Some platforms let a streaming tool set the title and category of a
//! channel or broadcast through their official API, with the user's
//! sign-in. [`ProviderMetadata`] is that call, one destination at a time;
//! behind it, an adapter builds the platform's request and sends it with
//! the access token of the destination's sign-in. Which platforms have
//! such an API, and what their category is, is in
//! [`crate::services::destinations::metadata_api`].
//!
//! No [`MetadataError`] carries text from a server, a URL, a token or the
//! title: each prints a fixed sentence.

use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::metadata::StreamMetadata;
use thiserror::Error;

use super::Secret;

/// Why a title and category could not be set on the platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum MetadataError {
    /// Open Record knows no official API of this platform that sets them.
    #[error("this platform has no API Open Record can set the title with")]
    NoApi,
    /// The destination has no sign-in to the platform, or it lacks what
    /// the request needs (the channel or broadcast to update).
    #[error("sign in to the platform to set the title from Open Record")]
    NotSignedIn,
    /// The platform no longer accepts the sign-in (HTTP 401).
    #[error("the platform no longer accepts the sign-in: sign in again")]
    SignInExpired,
    /// The sign-in may not change the channel (HTTP 403).
    #[error("the sign-in may not change this channel's title")]
    NotAllowed,
    /// The platform puts the title on one broadcast, and the account has
    /// none open, or several that Open Record cannot tell apart.
    #[error("the account has no single broadcast open to put the title on")]
    NoBroadcast,
    /// The platform shows a stream only through a broadcast, and none
    /// could be opened for the stream about to start (ADR-0370).
    #[error("no broadcast could be opened for the stream: open one on the platform")]
    BroadcastNotOpened,
    /// The platform refused the title or the category (HTTP 400, 404 or
    /// 422).
    #[error("the platform refused the title or the category")]
    Refused,
    /// The platform asks to wait before the next request (HTTP 429).
    #[error("the platform asks to wait before setting the title again")]
    RateLimited,
    /// The category is not one the platform's API takes (not a number
    /// where it needs one), or a title it needs is missing.
    #[error("the title or category is not in the form the platform needs")]
    Invalid,
    /// The platform could not be reached, or answered with an error of
    /// its own (HTTP 5xx or a reply that could not be read).
    #[error("the platform could not be reached")]
    Unreachable,
}

/// Sets a destination's title and category on its platform.
///
/// It blocks on the network: callers on a UI thread run it on a
/// background executor.
pub trait ProviderMetadata: Send + Sync {
    /// Set `metadata` for destination `destination`, which streams to
    /// `platform`. An empty title or category is left as the platform
    /// has it, where its API allows; see
    /// [`crate::services::destinations::MetadataApi`].
    ///
    /// # Errors
    ///
    /// [`MetadataError`], one fixed sentence each.
    fn apply(
        &self,
        destination: DestinationId,
        platform: &PlatformId,
        metadata: &StreamMetadata,
    ) -> Result<(), MetadataError>;

    /// Make sure that the stream `destination` is about to send to
    /// `platform` with `stream_key` will be shown there, before it starts:
    /// on YouTube, viewers see a broadcast, which has to exist and be tied
    /// to the key. A platform that shows any stream it receives needs
    /// nothing, and so does a destination without a sign-in, or a key that
    /// is not the account's: the user prepared that one on the platform.
    ///
    /// # Errors
    ///
    /// [`MetadataError::BroadcastNotOpened`]. The stream still starts.
    fn prepare(
        &self,
        _destination: DestinationId,
        _platform: &PlatformId,
        _stream_key: &Secret,
        _metadata: &StreamMetadata,
    ) -> Result<(), MetadataError> {
        Ok(())
    }
}

/// The [`ProviderMetadata`] of a build that sets no title on any platform:
/// every call answers [`MetadataError::NoApi`].
#[derive(Debug, Clone, Copy, Default)]
pub struct NoProviderMetadata;

impl ProviderMetadata for NoProviderMetadata {
    fn apply(
        &self,
        _destination: DestinationId,
        _platform: &PlatformId,
        _metadata: &StreamMetadata,
    ) -> Result<(), MetadataError> {
        Err(MetadataError::NoApi)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_are_fixed_sentences() {
        for error in [
            MetadataError::NoApi,
            MetadataError::NotSignedIn,
            MetadataError::SignInExpired,
            MetadataError::NotAllowed,
            MetadataError::BroadcastNotOpened,
            MetadataError::Refused,
            MetadataError::RateLimited,
            MetadataError::Invalid,
            MetadataError::Unreachable,
        ] {
            let text = error.to_string();
            assert!(!text.is_empty() && !text.ends_with('.'), "{text}");
        }
        let metadata = StreamMetadata::new("A title", "").unwrap();
        assert_eq!(
            NoProviderMetadata.apply(
                DestinationId::from_raw(1),
                &PlatformId::new("twitch"),
                &metadata
            ),
            Err(MetadataError::NoApi)
        );
    }
}
