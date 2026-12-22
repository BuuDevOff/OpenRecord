//! The chat adapters' sign-ins, from the accounts linked to the
//! destinations in Settings > Accounts (ADR-0253, ADR-0305).

use std::fmt;
use std::sync::Arc;

use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Destination;

use super::channels::ChannelKey;
use crate::ports::chat::{ChatSignIn, ChatSignIns};
use crate::ports::destinations::DestinationRepository;
use crate::services::oauth::accounts::AccountLinks;

/// The accounts linked to the user's destinations. Several destinations
/// may name one channel: the first one with a linked account signs in.
pub struct DestinationSignIns {
    destinations: Arc<dyn DestinationRepository>,
    accounts: Arc<AccountLinks>,
}

impl fmt::Debug for DestinationSignIns {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DestinationSignIns")
    }
}

impl DestinationSignIns {
    /// The sign-ins of `accounts` for the channels `destinations` lists.
    #[must_use]
    pub fn new(destinations: Arc<dyn DestinationRepository>, accounts: Arc<AccountLinks>) -> Self {
        Self {
            destinations,
            accounts,
        }
    }

    /// The first enabled destination of `channel` on `platform` with a
    /// linked account.
    fn destination(&self, platform: &PlatformId, channel: &str) -> Option<Destination> {
        if !self.accounts.offers(platform) {
            return None;
        }
        let wanted = ChannelKey::new(platform.clone(), channel);
        self.destinations
            .list()
            .ok()?
            .into_iter()
            .filter(|destination| {
                destination.enabled
                    && destination.platform == *platform
                    && ChannelKey::new(platform.clone(), &destination.channel) == wanted
            })
            .find(|destination| self.accounts.is_linked(destination.id) == Ok(true))
    }
}

impl ChatSignIns for DestinationSignIns {
    fn linked(&self, platform: &PlatformId, channel: &str, scopes: &[&str]) -> bool {
        self.accounts.asks_for(platform, scopes) && self.destination(platform, channel).is_some()
    }

    fn sign_in(&self, platform: &PlatformId, channel: &str) -> Option<ChatSignIn> {
        let destination = self.destination(platform, channel)?;
        // Why it failed is in the log already, without the token.
        let (token, client_id) = self.accounts.access(&destination).ok()?;
        Some(ChatSignIn { token, client_id })
    }

    fn refused(&self, platform: &PlatformId, channel: &str) {
        if let Some(destination) = self.destination(platform, channel) {
            self.accounts.forget(destination.id);
        }
    }
}
