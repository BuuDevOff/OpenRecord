//! Joining the chats of the user's destinations (ADR-0255).
//!
//! [`ChatService::join_destinations`] joins the chat of every enabled
//! destination whose platform has a provider, and leaves the chats of
//! those platforms that no destination asks for any more. The views call
//! it only when the user opens the chat; nothing calls it at startup, so
//! no chat server is contacted before the user asks for chat.

use std::collections::BTreeSet;
use std::sync::Arc;

use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Destination;
use tracing::warn;

use super::channels::ChannelKey;
use super::ChatService;
use crate::ports::chat::ChatProvider;

/// What [`ChatService::join_destinations`] did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct JoinReport {
    /// Channels joined, now or before.
    pub joined: usize,
    /// Channels whose provider refused the channel name: each is listed as
    /// a chat that gave up, for the user to be told.
    pub refused: usize,
    /// Channels left because no enabled destination names them any more.
    pub left: usize,
}

impl ChatService {
    /// Join the chat of every enabled destination of `destinations` whose
    /// platform has one of `providers`, and leave each chat of those
    /// platforms that none of them names. A chat already joined stays
    /// joined; chats of platforms without a provider here are left alone.
    ///
    /// The secrets the alert widgets hide are read again first: an alert
    /// can come as soon as a chat is joined.
    ///
    /// Leaving waits for an adapter's thread to stop, so call it off the
    /// UI thread. Never logs a channel name.
    pub fn join_destinations(
        self: &Arc<Self>,
        providers: &[Arc<dyn ChatProvider>],
        destinations: &[Destination],
    ) -> JoinReport {
        let alerts = self.alert_service();
        if let Some(alerts) = alerts.filter(|_| destinations.iter().any(|d| d.enabled)) {
            alerts.refresh_secrets();
        }
        let mut report = JoinReport::default();
        let mut wanted = BTreeSet::new();
        for destination in destinations.iter().filter(|d| d.enabled) {
            let Some(provider) = providers
                .iter()
                .find(|provider| provider.platform() == destination.platform)
            else {
                continue;
            };
            let key = ChannelKey::new(destination.platform.clone(), &destination.channel);
            if !wanted.insert(key.clone()) {
                continue;
            }
            match self.join(provider.as_ref(), &destination.channel) {
                Ok(()) => report.joined += 1,
                Err(error) => {
                    warn!(%error, "a destination's chat was not joined");
                    self.gave_up(&key, error);
                    report.refused += 1;
                }
            }
        }
        let platforms: BTreeSet<PlatformId> = providers
            .iter()
            .map(|provider| provider.platform())
            .collect();
        let mut known: BTreeSet<ChannelKey> = self.lock_joined().keys().cloned().collect();
        known.extend(self.lock().statuses.keys().cloned());
        let stale: Vec<ChannelKey> = known
            .into_iter()
            .filter(|key| platforms.contains(&key.platform) && !wanted.contains(key))
            .collect();
        for key in stale {
            self.leave(&key.platform, &key.channel);
            report.left += 1;
        }
        report
    }
}

#[cfg(test)]
#[path = "joining_tests.rs"]
mod tests;
