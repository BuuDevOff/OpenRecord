//! The alerts of the alert widgets (ADR-0239).
//!
//! [`AlertService`] keeps one [`AlertQueue`] per alert widget source of
//! the scenes ([`AlertService::set_widgets`]). A platform's alert
//! ([`AlertService::receive`]) goes to every widget that accepts it; a
//! test alert ([`AlertService::test`]) goes to the one widget the user
//! tests, whatever its filters, and nowhere else: the service has no way
//! out to a platform, and a test alert names no viewer.
//!
//! Whoever draws a widget asks [`AlertService::shown`] at the time of the
//! frame: the card of the alert shown, its strings cleaned and masked
//! ([`AlertCard::new`]), and how far it has come in or gone. While a card
//! is shown its look changes with every frame; otherwise the widget only
//! changes at [`AlertService::next_change`].
//!
//! The secrets an alert must never show (the stream keys, given by the
//! composition root through [`AlertService::set_secrets`]) are kept in
//! memory only and never printed.
//!
//! Times are passed in as a [`Duration`] since a fixed origin of a
//! monotonic clock, so tests need no clock; [`AlertService::clock`] gives
//! the service's own, which every caller in the application uses.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use openrecord_domain::alert::{
    AlertCard, AlertEvent, AlertKindTag, AlertPhrases, AlertQueue, PlayingAlert, Pushed, SecretMask,
};
use openrecord_domain::chat::UnixMillis;
use openrecord_domain::ids::SourceId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::source::{AlertLook, AlertWidget};
use openrecord_media_core::VideoFrame;

use crate::ports::alert::AlertWidgetRenderer;

/// One alert widget and its alerts.
struct Lane {
    widget: AlertWidget,
    queue: AlertQueue,
}

struct State {
    lanes: BTreeMap<SourceId, Lane>,
    phrases: AlertPhrases,
    mask: SecretMask,
    revision: u64,
}

/// The alerts of every alert widget.
pub struct AlertService {
    state: Mutex<State>,
    origin: Instant,
}

impl fmt::Debug for AlertService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = self.lock();
        f.debug_struct("AlertService")
            .field("widgets", &state.lanes.len())
            .field("revision", &state.revision)
            .finish_non_exhaustive()
    }
}

impl Default for AlertService {
    fn default() -> Self {
        Self::new()
    }
}

/// Why a test alert was not queued.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestAlertRefused {
    /// No alert widget has this source identifier.
    NoWidget,
    /// The widget's queue is full of alerts waiting.
    QueueFull,
}

impl fmt::Display for TestAlertRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoWidget => "This alert widget is not in the scenes.",
            Self::QueueFull => "Too many alerts are waiting to be shown.",
        })
    }
}

impl std::error::Error for TestAlertRefused {}

impl AlertService {
    /// A service with no widget, the English sentences and no known
    /// secret.
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: Mutex::new(State {
                lanes: BTreeMap::new(),
                phrases: AlertPhrases::english(),
                mask: SecretMask::default(),
                revision: 0,
            }),
            origin: Instant::now(),
        }
    }

    /// The time since the service was made, on a monotonic clock: the
    /// `now` its callers pass, so that the views and the canvas agree.
    #[must_use]
    pub fn clock(&self) -> Duration {
        self.origin.elapsed()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes each time an alert is queued, starts or ends, or a widget
    /// changes, so a drawer knows when to look again.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.lock().revision
    }

    /// The alert widgets of the scenes, with their settings. A widget that
    /// stays keeps its alerts, paced by its new settings; a widget gone
    /// takes its alerts with it.
    pub fn set_widgets(&self, widgets: impl IntoIterator<Item = (SourceId, AlertWidget)>) {
        let mut state = self.lock();
        let mut lanes = std::mem::take(&mut state.lanes);
        let mut changed = false;
        for (source, widget) in widgets {
            let lane = if let Some(mut lane) = lanes.remove(&source) {
                if lane.widget != widget {
                    lane.queue.set_pacing(widget.pacing());
                    lane.widget = widget;
                    changed = true;
                }
                lane
            } else {
                changed = true;
                Lane {
                    queue: AlertQueue::new(widget.pacing()),
                    widget,
                }
            };
            state.lanes.insert(source, lane);
        }
        if changed || !lanes.is_empty() {
            state.revision = state.revision.wrapping_add(1);
        }
    }

    /// The sentences the widgets draw, in the user's language.
    pub fn set_phrases(&self, phrases: AlertPhrases) {
        let mut state = self.lock();
        if state.phrases != phrases {
            state.phrases = phrases;
            state.revision = state.revision.wrapping_add(1);
        }
    }

    /// The secrets no alert may show, such as the stream keys; kept in
    /// memory and never printed.
    pub fn set_secrets(&self, secrets: impl IntoIterator<Item = String>) {
        self.lock().mask = SecretMask::new(secrets);
    }

    /// A platform's alert, given to every widget that accepts it. How many
    /// widgets queued it or told it with a waiting one.
    pub fn receive(&self, event: &AlertEvent) -> usize {
        let mut state = self.lock();
        let mut taken = 0;
        for lane in state.lanes.values_mut() {
            if lane.widget.accepts(event) && lane.queue.push(event.clone()) != Pushed::Dropped {
                taken += 1;
            }
        }
        if taken > 0 {
            state.revision = state.revision.wrapping_add(1);
        }
        taken
    }

    /// Queue a test alert of `tag` on `platform` for the widget `source`
    /// only, whatever kinds and platforms it shows: the user asked to see
    /// it. It names no viewer and is never sent anywhere.
    ///
    /// # Errors
    ///
    /// No widget has that identifier, or its queue is full.
    pub fn test(
        &self,
        source: SourceId,
        tag: AlertKindTag,
        platform: PlatformId,
        at: UnixMillis,
    ) -> Result<(), TestAlertRefused> {
        let mut state = self.lock();
        let lane = state
            .lanes
            .get_mut(&source)
            .ok_or(TestAlertRefused::NoWidget)?;
        match lane.queue.push(AlertEvent::test(tag, platform, at)) {
            Pushed::Dropped => Err(TestAlertRefused::QueueFull),
            Pushed::Queued | Pushed::Merged => {
                state.revision = state.revision.wrapping_add(1);
                Ok(())
            }
        }
    }

    /// The card the widget `source` draws at `now` and how, after ending
    /// the alert whose time is over and starting the next one; `None`
    /// when no alert is shown or the widget is unknown.
    pub fn shown(&self, source: SourceId, now: Duration) -> Option<(AlertCard, AlertLook)> {
        let mut guard = self.lock();
        let state = &mut *guard;
        let lane = state.lanes.get_mut(&source)?;
        let before = lane.queue.playing().map(PlayingAlert::started);
        let playing = lane.queue.advance(now);
        let after = playing.map(PlayingAlert::started);
        let shown = playing.map(|alert| {
            let card = AlertCard::new(alert, &state.phrases, &state.mask, lane.widget.show_message);
            let look = lane
                .widget
                .animation
                .at(alert.age(now), alert.ends().saturating_sub(alert.started()));
            (card, look)
        });
        if before != after {
            state.revision = state.revision.wrapping_add(1);
        }
        shown
    }

    /// Draw the widget `source` at `now` with `renderer`; a transparent
    /// frame when no alert is shown.
    ///
    /// # Errors
    ///
    /// The widget is unknown, or the renderer's reason, never quoting a
    /// card.
    pub fn draw(
        &self,
        renderer: &dyn AlertWidgetRenderer,
        source: SourceId,
        now: Duration,
    ) -> Result<VideoFrame, String> {
        let widget = self
            .lock()
            .lanes
            .get(&source)
            .map(|lane| lane.widget.clone())
            .ok_or_else(|| TestAlertRefused::NoWidget.to_string())?;
        match self.shown(source, now) {
            Some((card, look)) => renderer.render(&widget, Some(&card), look),
            None => renderer.render(&widget, None, AlertLook::GONE),
        }
    }

    /// When some widget changes on its own next: an alert ends or the next
    /// may start. `None` when no alert is shown or waits anywhere.
    #[must_use]
    pub fn next_change(&self, now: Duration) -> Option<Duration> {
        self.lock()
            .lanes
            .values()
            .filter_map(|lane| lane.queue.next_change(now))
            .min()
    }

    /// End the alert the widget `source` shows; the next waits for the
    /// gap.
    pub fn skip(&self, source: SourceId, now: Duration) {
        let mut state = self.lock();
        if let Some(lane) = state.lanes.get_mut(&source) {
            lane.queue.skip(now);
            state.revision = state.revision.wrapping_add(1);
        }
    }

    /// Forget every alert of the widget `source`, shown or waiting.
    pub fn clear(&self, source: SourceId) {
        let mut state = self.lock();
        if let Some(lane) = state.lanes.get_mut(&source) {
            lane.queue.clear();
            state.revision = state.revision.wrapping_add(1);
        }
    }

    /// How many alerts wait for the widget `source`, and how many it
    /// dropped because too many waited.
    #[must_use]
    pub fn backlog(&self, source: SourceId) -> Option<(usize, u64)> {
        self.lock()
            .lanes
            .get(&source)
            .map(|lane| (lane.queue.waiting(), lane.queue.dropped()))
    }
}

#[cfg(test)]
mod tests;
