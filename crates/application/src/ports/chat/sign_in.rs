//! The sign-ins chat adapters use (ADR-0305): some platforms let a chat be
//! read, or written to, only with the token of an account linked in
//! Settings > Accounts.

use std::fmt;

use openrecord_domain::platform::PlatformId;

use crate::ports::destinations::Secret;

/// An account's sign-in, as an adapter uses it.
#[derive(Clone)]
pub struct ChatSignIn {
    /// The OAuth access token.
    pub token: Secret,
    /// The app's client identifier at the platform.
    pub client_id: String,
}

impl fmt::Debug for ChatSignIn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ChatSignIn")
    }
}

/// The sign-ins of the linked channels.
pub trait ChatSignIns: Send + Sync {
    /// Whether an account is linked to `channel` on `platform`, whose
    /// sign-in asks for every scope of `scopes`. May read the credential
    /// store, never the network.
    fn linked(&self, platform: &PlatformId, channel: &str, scopes: &[&str]) -> bool;

    /// The sign-in of `channel` on `platform`, its token refreshed first
    /// when it is about to expire; `None` without one. Blocks on the
    /// network: called on an adapter's thread only.
    fn sign_in(&self, platform: &PlatformId, channel: &str) -> Option<ChatSignIn>;

    /// The platform refused the token of `channel`: the next
    /// [`ChatSignIns::sign_in`] gets a fresh one.
    fn refused(&self, platform: &PlatformId, channel: &str);
}

/// No channel has a sign-in.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoSignIns;

impl ChatSignIns for NoSignIns {
    fn linked(&self, _: &PlatformId, _: &str, _: &[&str]) -> bool {
        false
    }

    fn sign_in(&self, _: &PlatformId, _: &str) -> Option<ChatSignIn> {
        None
    }

    fn refused(&self, _: &PlatformId, _: &str) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sign_in_never_prints_its_token() {
        let sign_in = ChatSignIn {
            token: Secret::new("secret-token"),
            client_id: "client".to_owned(),
        };
        assert_eq!(format!("{sign_in:?}"), "ChatSignIn");
        let twitch = PlatformId::new("twitch");
        assert!(!NoSignIns.linked(&twitch, "nova", &[]));
        assert!(NoSignIns.sign_in(&twitch, "nova").is_none());
        NoSignIns.refused(&twitch, "nova");
    }
}
