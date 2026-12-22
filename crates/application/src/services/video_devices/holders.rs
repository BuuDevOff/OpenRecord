//! Which session holds each camera or capture card (ADR-0296).
//!
//! Two views may ask for one device in two formats, which are two
//! sessions, but the device is one: a second open is refused, or takes
//! the device from the first. So a session holds its device before it
//! opens it. The first one to ask holds it until its last view goes, or
//! until it stops trying to open it; the others are lent its pictures
//! meanwhile, and never open the device beside it.
//!
//! Which format should win when two are asked for is not decided here:
//! the session that runs keeps the device, as before.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use crossbeam_channel::Receiver;

use crate::ports::video_devices::{VideoDeviceId, VideoDeviceMode};

use super::feed::{Published, Session};

/// A session as the holder of its device.
#[derive(Debug, Clone)]
pub(super) struct Holder {
    /// Gone with the session's last view.
    pub(super) session: Weak<Session>,
    /// What the session publishes, and who it is.
    pub(super) published: Arc<Mutex<Published>>,
    /// Disconnected once the session's thread let the device go.
    pub(super) finished: Receiver<()>,
    /// The session stopped trying to open the device.
    pub(super) gave_up: bool,
}

impl Holder {
    /// Whether a view still shows the session.
    pub(super) fn has_views(&self) -> bool {
        self.session.strong_count() > 0
    }

    /// Whether `other` is the same session.
    pub(super) fn is(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.published, &other.published)
    }
}

/// The answer to a session that asks for its device.
#[derive(Debug)]
pub(super) enum Claim {
    /// The session holds the device; it opens it once `previous`, a
    /// session without views, let it go.
    Held { previous: Option<Receiver<()>> },
    /// This other session holds the device.
    Lent(Holder),
    /// The session that held the device has no view left, and the one
    /// that asks was lent its pictures: it leaves the device for a moment
    /// to a source that reconnects. The session still closing the device,
    /// if any.
    Closing(Option<Holder>),
}

/// The holder of every device a session was started for.
#[derive(Debug, Default)]
pub(super) struct Holders {
    by_device: Mutex<HashMap<VideoDeviceId, Holder>>,
}

impl Holders {
    fn table(&self) -> MutexGuard<'_, HashMap<VideoDeviceId, Holder>> {
        self.by_device
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Ask for `device` on behalf of `me`: granted unless another session
    /// that has views holds it. One that gave up yields it to a session
    /// that did not (`tries`). A device left by its session goes at once
    /// to one that is `ready`, not to one that must wait first.
    pub(super) fn claim(
        &self,
        device: &VideoDeviceId,
        me: &Holder,
        tries: bool,
        ready: bool,
    ) -> Claim {
        let mut table = self.table();
        let previous = match table.get(device) {
            Some(holder) if holder.is(me) => return Claim::Held { previous: None },
            Some(holder) if holder.has_views() && !(holder.gave_up && tries) => {
                return Claim::Lent(holder.clone());
            }
            Some(holder) if holder.has_views() => None,
            left if !ready => return Claim::Closing(left.cloned()),
            Some(holder) => Some(holder.finished.clone()),
            None => None,
        };
        table.insert(device.clone(), me.clone());
        Claim::Held { previous }
    }

    /// Say whether the session `me` stopped trying to open `device`.
    /// Returns whether it holds the device: one that lost it while it had
    /// given up may not open it.
    pub(super) fn set_gave_up(&self, device: &VideoDeviceId, me: &Holder, gave_up: bool) -> bool {
        match self.table().get_mut(device) {
            Some(holder) if holder.is(me) => {
                holder.gave_up = gave_up;
                true
            }
            _ => false,
        }
    }

    /// Forget that `me` holds `device`, if it still does.
    pub(super) fn release(&self, device: &VideoDeviceId, me: &Holder) {
        let mut table = self.table();
        if table.get(device).is_some_and(|holder| holder.is(me)) {
            table.remove(device);
        }
    }

    /// The modes the session that holds `device` read, while it has the
    /// device open.
    pub(super) fn modes(&self, device: &VideoDeviceId) -> Option<Arc<[VideoDeviceMode]>> {
        let holder = self.table().get(device).cloned()?;
        let published = super::feed::lock(&holder.published);
        let format = published.format.as_ref()?;
        Some(Arc::clone(&format.modes))
    }
}
