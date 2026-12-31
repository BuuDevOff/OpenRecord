//! What running plugins did that the user is told (ADR-0215, ADR-0256):
//! a plugin that stopped unexpectedly, one turned off after too many
//! stops, one that could not be started, and the notifications plugins
//! ask to show.
//!
//! The plugin host's adapter pushes events from its polling thread; the
//! interface takes them on its own timer and shows them, and reads
//! [`PluginEvents::revision`] to know when the installed plugins' states
//! changed. The queue is bounded: a flood never grows memory. Nothing
//! here logs what an event says: a plugin's text may hold user content.

use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use openrecord_domain::plugin::PluginId;

use crate::ports::plugin_host::PluginHostError;

/// The most events kept until they are taken; older ones are dropped.
pub const EVENTS_KEPT: usize = 50;

/// What happened to a plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginEventKind {
    /// It stopped unexpectedly and is started again after a wait.
    Stopped {
        /// Its stops within the last 10 minutes, this one included.
        faults: u32,
        /// Why, in the plugin's own words, if it said: a script's error
        /// with its file and line (ADR-0454).
        reason: Option<String>,
    },
    /// It stopped too often and was turned off until the user turns it
    /// on again.
    TurnedOff {
        /// Why it stopped the last time, as in [`Self::Stopped`].
        reason: Option<String>,
    },
    /// The user enabled it before, and it could not be started at launch:
    /// it was turned off.
    NotStarted(PluginHostError),
    /// It asked to show this notification (the `notify` permission).
    Said(String),
    /// It may know what the computer plays, and this system does not tell it
    /// (ADR-0460).
    PlayingNotTold,
}

/// One event of one plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginEvent {
    /// The plugin.
    pub plugin: PluginId,
    /// Its name, as its manifest gives it, for the user.
    pub name: String,
    /// What happened.
    pub kind: PluginEventKind,
}

/// The events of running plugins, waiting to be shown. Cheap to share.
#[derive(Debug, Default)]
pub struct PluginEvents {
    waiting: Mutex<VecDeque<PluginEvent>>,
    revision: AtomicU64,
    /// Told of every change.
    follower: OnceLock<Follower>,
}

/// What is called at every change.
struct Follower(Box<dyn Fn() + Send + Sync>);

impl fmt::Debug for Follower {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Follower")
    }
}

impl PluginEvents {
    /// Keep `event` until [`PluginEvents::take`], and count a change.
    /// Never blocks on the interface.
    pub fn push(&self, event: PluginEvent) {
        {
            let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
            if waiting.len() >= EVENTS_KEPT {
                waiting.pop_front();
            }
            waiting.push_back(event);
        }
        self.changed();
    }

    /// Count a change of a plugin's state that tells the user nothing on
    /// its own, such as a plugin that started.
    pub fn changed(&self) {
        self.revision.fetch_add(1, Ordering::Release);
        if let Some(Follower(told)) = self.follower.get() {
            told();
        }
    }

    /// Call `told` at every change from now on, on the thread it comes
    /// from: it returns at once. The first follower only.
    pub fn follow(&self, told: impl Fn() + Send + Sync + 'static) {
        let _ = self.follower.set(Follower(Box::new(told)));
    }

    /// A number that grows each time a plugin's state changes.
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    /// Every event kept since the last call, oldest first.
    pub fn take(&self) -> Vec<PluginEvent> {
        self.waiting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain(..)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(n: u32) -> PluginEvent {
        PluginEvent {
            plugin: PluginId::parse("org.example.notes").unwrap(),
            name: "Notes".into(),
            kind: PluginEventKind::Stopped {
                faults: n,
                reason: None,
            },
        }
    }

    #[test]
    fn events_are_taken_once_in_order_and_count_as_changes() {
        let events = PluginEvents::default();
        assert_eq!(events.revision(), 0);
        events.push(event(1));
        events.push(event(2));
        events.changed();
        assert_eq!(events.revision(), 3);
        assert_eq!(events.take(), vec![event(1), event(2)]);
        assert_eq!(events.take(), vec![]);
        assert_eq!(events.revision(), 3);
    }

    #[test]
    fn a_flood_keeps_only_the_latest_events() {
        let events = PluginEvents::default();
        let pushed = u32::try_from(EVENTS_KEPT).unwrap() + 10;
        for n in 0..pushed {
            events.push(event(n));
        }
        let kept = events.take();
        assert_eq!(kept.len(), EVENTS_KEPT);
        assert_eq!(kept[0], event(10));
        assert_eq!(kept.last(), Some(&event(pushed - 1)));
    }
}
