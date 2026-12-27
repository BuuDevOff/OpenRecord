//! The alerts of the alert widgets (ADR-0239).
//!
//! [`AlertService`] keeps one [`AlertQueue`] per alert widget source of
//! the scenes ([`AlertService::set_widgets`]). A platform's alert
//! ([`AlertService::receive`]) goes to every widget that accepts it; a
//! test alert ([`AlertService::test`]) goes to the one widget the user
//! tests, whatever its filters, and nowhere else: the service has no way
//! out to a platform, and a test alert names no viewer.
//!
//! Source identifiers are per collection (ADR-0129): a widget is named
//! with the collection it is of ([`WidgetKey`]), so that the alerts of one
//! never go on in the widget that has its number once another collection
//! is opened, whichever view follows the switch first (ADR-0350).
//!
//! An alert, a test alert included, is queued only for a widget someone
//! draws ([`AlertService::watch`]), and the ones it holds go with its last
//! drawer: a scene does not come on with alerts long gone.
//!
//! In studio mode the Program draws a widget as it was at the last
//! Transition while the Preview draws the edited one (ADR-0273): each
//! drawer has its own settings, which say what it shows of the one queue
//! they share. Only the pace is that of the settings given last.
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
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use openrecord_domain::alert::{
    AlertCard, AlertEvent, AlertKindTag, AlertOrigin, AlertPhrases, AlertQueue, Moderated,
    PlayingAlert, Pushed, SecretMask,
};
use openrecord_domain::chat::UnixMillis;
use openrecord_domain::ids::SourceId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::source::{AlertLook, AlertWidget};
use openrecord_media_core::VideoFrame;

use crate::ports::alert::AlertWidgetRenderer;

/// An alert widget source: its number, and the collection it is of by the
/// scene service's `opened()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WidgetKey {
    opened: u64,
    source: SourceId,
}

impl From<(u64, SourceId)> for WidgetKey {
    /// The source of the collection opened as `opened`.
    fn from((opened, source): (u64, SourceId)) -> Self {
        Self { opened, source }
    }
}

impl From<SourceId> for WidgetKey {
    /// The source of the first collection, for a scene service that never
    /// opens another one.
    fn from(source: SourceId) -> Self {
        Self { opened: 0, source }
    }
}

/// One alert widget and its alerts.
struct Lane {
    widget: AlertWidget,
    queue: AlertQueue,
    /// The inputs that draw it now, each with the settings it draws.
    drawers: BTreeMap<u64, AlertWidget>,
    /// Whether [`AlertService::set_widgets`] named it last.
    listed: bool,
}

impl Lane {
    fn new(widget: AlertWidget) -> Self {
        Self {
            queue: AlertQueue::new(widget.pacing()),
            widget,
            drawers: BTreeMap::new(),
            listed: false,
        }
    }

    /// Take new settings; whether they changed.
    fn take_settings(&mut self, widget: AlertWidget) -> bool {
        if self.widget == widget {
            return false;
        }
        self.queue.set_pacing(widget.pacing());
        self.widget = widget;
        true
    }
}

struct State {
    lanes: BTreeMap<WidgetKey, Lane>,
    /// The number of the next watch.
    next_drawer: u64,
    phrases: AlertPhrases,
    mask: SecretMask,
    revision: u64,
}

/// Reads the secrets no alert may show.
type SecretSource = Arc<dyn Fn() -> Vec<String> + Send + Sync>;

/// The alerts of every alert widget.
pub struct AlertService {
    state: Mutex<State>,
    origin: Instant,
    /// Where [`AlertService::refresh_secrets`] reads the secrets.
    secrets: Mutex<Option<SecretSource>>,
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
    /// Nothing draws the widget now: its scene is not shown, or its item
    /// is hidden.
    NotDrawn,
    /// The widget's queue is full of alerts waiting.
    QueueFull,
}

impl fmt::Display for TestAlertRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoWidget => "This alert widget is not in the scenes.",
            Self::NotDrawn => "Nothing draws this alert widget now.",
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
                next_drawer: 0,
                phrases: AlertPhrases::english(),
                mask: SecretMask::default(),
                revision: 0,
            }),
            origin: Instant::now(),
            secrets: Mutex::new(None),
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
    /// takes its alerts with it, once nothing draws it any more.
    pub fn set_widgets<K: Into<WidgetKey>>(
        &self,
        widgets: impl IntoIterator<Item = (K, AlertWidget)>,
    ) {
        let mut state = self.lock();
        let mut lanes = std::mem::take(&mut state.lanes);
        let mut changed = false;
        for (source, widget) in widgets {
            let source = source.into();
            let mut lane = if let Some(mut lane) = lanes.remove(&source) {
                changed |= lane.take_settings(widget);
                lane
            } else {
                changed = true;
                Lane::new(widget)
            };
            lane.listed = true;
            state.lanes.insert(source, lane);
        }
        for (source, mut lane) in lanes {
            if lane.drawers.is_empty() {
                changed = true;
            } else {
                lane.listed = false;
                state.lanes.insert(source, lane);
            }
        }
        if changed {
            state.revision = state.revision.wrapping_add(1);
        }
    }

    /// Draw the widget `source`, with these settings, until the watch is
    /// dropped: alerts are queued for it meanwhile. Several may draw one
    /// widget at once (the preview, each canvas), and they show the same
    /// alert, each as its own settings say.
    #[must_use]
    pub fn watch(
        self: &Arc<Self>,
        source: impl Into<WidgetKey>,
        widget: &AlertWidget,
    ) -> AlertWatch {
        let source = source.into();
        let mut state = self.lock();
        let drawer = state.next_drawer;
        state.next_drawer += 1;
        let lane = state
            .lanes
            .entry(source)
            .or_insert_with(|| Lane::new(widget.clone()));
        lane.take_settings(widget.clone());
        lane.drawers.insert(drawer, widget.clone());
        state.revision = state.revision.wrapping_add(1);
        drop(state);
        AlertWatch {
            service: Arc::clone(self),
            source,
            drawer,
        }
    }

    /// The watch `drawer` of `source` ended. The alerts of a widget nothing
    /// draws any more are forgotten.
    fn unwatch(&self, source: WidgetKey, drawer: u64) {
        let mut state = self.lock();
        let Some(lane) = state.lanes.get_mut(&source) else {
            return;
        };
        lane.drawers.remove(&drawer);
        if !lane.drawers.is_empty() {
            return;
        }
        if lane.listed {
            lane.queue.clear();
        } else {
            state.lanes.remove(&source);
        }
        state.revision = state.revision.wrapping_add(1);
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

    /// Read the secrets no alert may show with `source`, at each
    /// [`AlertService::refresh_secrets`]. Nothing is read now.
    pub fn read_secrets_with(&self, source: impl Fn() -> Vec<String> + Send + Sync + 'static) {
        *self.secrets.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(source));
    }

    /// Read the secrets again. May block on the credential store: the chat
    /// calls it off the UI thread, before it joins the chats whose alerts
    /// could show one.
    pub fn refresh_secrets(&self) {
        let source = self
            .secrets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(source) = source {
            self.set_secrets(source());
        }
    }

    /// A platform's alert, given to every widget that some drawer
    /// ([`AlertService::watch`]) shows it on. How many widgets queued
    /// it or told it with a waiting one.
    pub fn receive(&self, event: &AlertEvent) -> usize {
        let mut state = self.lock();
        let mut taken = 0;
        for lane in state.lanes.values_mut() {
            if lane.drawers.values().any(|widget| widget.accepts(event))
                && lane.queue.push(event.clone()) != Pushed::Dropped
            {
                taken += 1;
            }
        }
        if taken > 0 {
            state.revision = state.revision.wrapping_add(1);
        }
        taken
    }

    /// Apply what a moderator of `platform` removed from its chat at `now`:
    /// the alerts it told, waiting or shown, lose the viewer's words or go
    /// ([`Moderated`]).
    pub fn take_back(&self, platform: &PlatformId, moderated: Moderated<'_>, now: Duration) {
        let mut state = self.lock();
        let mut changed = false;
        for lane in state.lanes.values_mut() {
            changed |= lane.queue.take_back(platform, moderated, now);
        }
        if changed {
            state.revision = state.revision.wrapping_add(1);
        }
    }

    /// Queue a test alert of `tag` on `platform` for the widget `source`
    /// only, whatever kinds and platforms it shows: the user asked to see
    /// it. It names no viewer and is never sent anywhere.
    ///
    /// # Errors
    ///
    /// No widget has that identifier, nothing draws it now, or its queue
    /// is full.
    pub fn test(
        &self,
        source: impl Into<WidgetKey>,
        tag: AlertKindTag,
        platform: PlatformId,
        at: UnixMillis,
    ) -> Result<(), TestAlertRefused> {
        let mut state = self.lock();
        let lane = state
            .lanes
            .get_mut(&source.into())
            .ok_or(TestAlertRefused::NoWidget)?;
        if lane.drawers.is_empty() {
            return Err(TestAlertRefused::NotDrawn);
        }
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
    /// when no alert is shown or the widget is unknown. Drawn with the
    /// settings given last; a drawer asks [`AlertWatch::shown`].
    pub fn shown(
        &self,
        source: impl Into<WidgetKey>,
        now: Duration,
    ) -> Option<(AlertCard, AlertLook)> {
        self.shown_to(source.into(), None, now)
    }

    /// The same for the watch `drawer`, with its own settings: `None` too
    /// for a platform's alert those leave out.
    fn shown_to(
        &self,
        source: WidgetKey,
        drawer: Option<u64>,
        now: Duration,
    ) -> Option<(AlertCard, AlertLook)> {
        let mut guard = self.lock();
        let state = &mut *guard;
        let lane = state.lanes.get_mut(&source)?;
        let before = lane.queue.playing().map(PlayingAlert::started);
        let playing = lane.queue.advance(now);
        let after = playing.map(PlayingAlert::started);
        let widget = drawer
            .and_then(|drawer| lane.drawers.get(&drawer))
            .unwrap_or(&lane.widget);
        let shown = playing
            .filter(|alert| {
                let event = alert.event();
                event.origin() == AlertOrigin::Test || widget.accepts(event)
            })
            .map(|alert| {
                let card = AlertCard::new(alert, &state.phrases, &state.mask, widget.show_message);
                let look = widget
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
        source: impl Into<WidgetKey>,
        now: Duration,
    ) -> Result<VideoFrame, String> {
        let source = source.into();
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
    pub fn skip(&self, source: impl Into<WidgetKey>, now: Duration) {
        let mut state = self.lock();
        if let Some(lane) = state.lanes.get_mut(&source.into()) {
            lane.queue.skip(now);
            state.revision = state.revision.wrapping_add(1);
        }
    }

    /// Forget every alert of the widget `source`, shown or waiting.
    pub fn clear(&self, source: impl Into<WidgetKey>) {
        let mut state = self.lock();
        if let Some(lane) = state.lanes.get_mut(&source.into()) {
            lane.queue.clear();
            state.revision = state.revision.wrapping_add(1);
        }
    }

    /// How many alerts wait for the widget `source`, and how many it
    /// dropped because too many waited.
    #[must_use]
    pub fn backlog(&self, source: impl Into<WidgetKey>) -> Option<(usize, u64)> {
        self.lock()
            .lanes
            .get(&source.into())
            .map(|lane| (lane.queue.waiting(), lane.queue.dropped()))
    }
}

/// A widget being drawn, see [`AlertService::watch`]. Dropping it tells
/// the service that this drawer stopped.
pub struct AlertWatch {
    service: Arc<AlertService>,
    source: WidgetKey,
    /// Which drawer of the widget this is.
    drawer: u64,
}

impl fmt::Debug for AlertWatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AlertWatch")
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

impl AlertWatch {
    /// Draw the widget with these settings from now on; its other drawers
    /// keep theirs. Its alerts, the one shown included, stay.
    pub fn follow(&self, widget: &AlertWidget) {
        let mut state = self.service.lock();
        let changed = state.lanes.get_mut(&self.source).is_some_and(|lane| {
            lane.drawers.insert(self.drawer, widget.clone());
            lane.take_settings(widget.clone())
        });
        if changed {
            state.revision = state.revision.wrapping_add(1);
        }
    }

    /// What the widget shows at `now` with this drawer's settings, see
    /// [`AlertService::shown`].
    #[must_use]
    pub fn shown(&self, now: Duration) -> Option<(AlertCard, AlertLook)> {
        self.service.shown_to(self.source, Some(self.drawer), now)
    }
}

impl Drop for AlertWatch {
    fn drop(&mut self) {
        self.service.unwatch(self.source, self.drawer);
    }
}

#[cfg(test)]
mod tests;
