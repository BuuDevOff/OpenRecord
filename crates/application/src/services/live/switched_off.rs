//! A channel switched off or removed while the stream starts.
//!
//! Until the stream runs, one channel cannot be stopped alone
//! ([`GoLive::stop_destination`] answers that nothing is live), and the
//! start has read the channels already. So once it runs, the channels it
//! went to are compared with the ones on now: one that is no more leaves
//! the air, instead of going on with its switch off, or with no row left to
//! stop it with.

use openrecord_domain::ids::DestinationId;
use tracing::{info, warn};

use super::LiveService;
use crate::ports::live::GoLive;

impl LiveService {
    /// Stop each of `started`, the channels the stream that just started
    /// goes to, that is not on any more. A switch moved from here on finds
    /// the stream live and stops its channel itself.
    pub(super) fn stop_switched_off(&self, started: &[DestinationId]) {
        let Ok(on) = self.enabled() else {
            return;
        };
        for id in started {
            if on.iter().any(|destination| destination.id == *id) {
                continue;
            }
            info!(
                destination = id.get(),
                "a channel was switched off while the stream started"
            );
            if let Err(error) = self.stop_destination(*id) {
                warn!(%error, destination = id.get(), "it could not be stopped");
            }
        }
    }
}
