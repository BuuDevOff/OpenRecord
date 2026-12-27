//! What a sign-in tells about the channel it belongs to: its name, its
//! server and its stream key (TASK.md section 9.3, ADR-0370).
//!
//! Some platforms hand a streaming tool the stream key of the signed-in
//! user through their official API, so nobody copies one by hand.
//! [`PlatformChannels`] is that call. What it gives goes into the
//! destination list and the system's credential store, and nowhere else.
//!
//! No [`ChannelReadError`] carries text from a server, a URL, a token or a
//! key: each prints a fixed sentence.

use std::fmt;

use openrecord_domain::platform::PlatformId;
use thiserror::Error;

use super::Secret;

/// The channel a sign-in belongs to.
#[derive(Clone, PartialEq, Eq)]
pub struct SignedInChannel {
    /// The channel's name, as the platform's chat and pages use it.
    pub name: String,
    /// The server to stream to, or `None` for the platform's documented
    /// one.
    pub server_url: Option<String>,
    /// The stream key.
    pub stream_key: Secret,
}

impl fmt::Debug for SignedInChannel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SignedInChannel")
            .field("server_set", &self.server_url.is_some())
            .field("stream_key", &self.stream_key)
            .finish_non_exhaustive()
    }
}

/// Why the channel of a sign-in could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ChannelReadError {
    /// Open Record reads no channel through this platform's API.
    #[error("this platform gives no stream key to a sign-in")]
    NoApi,
    /// The platform did not accept the sign-in (HTTP 401).
    #[error("the platform did not accept the sign-in: connect again")]
    SignInRefused,
    /// The account may not stream yet, or did not grant access to its key
    /// (HTTP 403).
    #[error("the platform does not let this account stream yet: finish its live set-up there")]
    NotAllowed,
    /// The account has no channel to stream to.
    #[error("this account has no channel: create one on the platform first")]
    NoChannel,
    /// The platform asks to wait before the next request (HTTP 429).
    #[error("the platform asks to wait before the next request")]
    RateLimited,
    /// The platform could not be reached, or its answer could not be read.
    #[error("the platform could not be reached")]
    Unreachable,
}

/// Reads the channel of a sign-in from its platform.
///
/// It blocks on the network: callers on a UI thread run it on a
/// background executor.
pub trait PlatformChannels: Send + Sync {
    /// Whether [`Self::read`] can answer for `platform`.
    fn covers(&self, platform: &PlatformId) -> bool;

    /// The channel of the user `access_token` was given to by `platform`,
    /// for the app registered there as `client_id`.
    ///
    /// # Errors
    ///
    /// [`ChannelReadError`], one fixed sentence each.
    fn read(
        &self,
        platform: &PlatformId,
        access_token: &Secret,
        client_id: &str,
    ) -> Result<SignedInChannel, ChannelReadError>;
}
