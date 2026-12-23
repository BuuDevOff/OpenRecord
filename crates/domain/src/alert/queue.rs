//! The alerts waiting to be shown, and the one shown now.
//!
//! An alert widget shows one alert at a time. [`AlertQueue`] decides which
//! and when:
//!
//! - **One at a time.** An alert is shown for [`AlertPacing::shown_for`],
//!   then the widget stays empty for [`AlertPacing::gap`].
//! - **Rate limit.** At most [`AlertPacing::limit`] alerts start in any
//!   window, so a flood of events cannot keep the widget flashing for the
//!   whole stream; the others wait.
//! - **Coalescing.** A follow arriving while another follow of the same
//!   platform waits joins it: the waiting alert counts them. Gifts of
//!   subscriptions by one viewer add up the same way.
//! - **Bounded.** At most [`MAX_PENDING_ALERTS`] alerts wait. When full, a
//!   platform's alert takes the place of the oldest waiting test alert;
//!   otherwise the new alert is dropped, and counted.
//!
//! The queue reads no clock: the caller passes the time as a [`Duration`]
//! since any fixed origin of a monotonic clock.

use std::collections::VecDeque;
use std::num::NonZeroU32;
use std::time::Duration;

use super::event::{AlertEvent, AlertOrigin, Moderated, TakenBack};
use crate::chat::{RateLimit, RateLimiter};
use crate::platform::PlatformId;

/// Most alerts that wait at once.
pub const MAX_PENDING_ALERTS: usize = 50;

/// How alerts follow one another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlertPacing {
    /// How long one alert is shown.
    pub shown_for: Duration,
    /// How long the widget stays empty between two alerts.
    pub gap: Duration,
    /// At most this many alerts start in any window.
    pub limit: RateLimit,
}

/// Default cap: twelve alerts a minute.
const DEFAULT_LIMIT: RateLimit = RateLimit::new(
    match NonZeroU32::new(12) {
        Some(max) => max,
        None => unreachable!(),
    },
    Duration::from_secs(60),
);

impl Default for AlertPacing {
    /// Five seconds each, one second apart, at most twelve a minute.
    fn default() -> Self {
        Self {
            shown_for: Duration::from_secs(5),
            gap: Duration::from_secs(1),
            limit: DEFAULT_LIMIT,
        }
    }
}

/// What became of an alert given to [`AlertQueue::push`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pushed {
    /// It waits for its turn.
    Queued,
    /// A waiting alert tells it too.
    Merged,
    /// The queue was full: it will not be shown.
    Dropped,
}

/// An alert waiting, with how many events it tells.
#[derive(Debug, Clone)]
struct Waiting {
    event: AlertEvent,
    count: u32,
}

/// The alert shown now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayingAlert {
    event: AlertEvent,
    count: u32,
    started: Duration,
    ends: Duration,
}

impl PlayingAlert {
    /// The alert; when it tells several events, the first of them.
    #[must_use]
    pub fn event(&self) -> &AlertEvent {
        &self.event
    }

    /// How many events it tells: more than one for coalesced follows.
    #[must_use]
    pub fn count(&self) -> u32 {
        self.count
    }

    /// When it started.
    #[must_use]
    pub fn started(&self) -> Duration {
        self.started
    }

    /// When it ends.
    #[must_use]
    pub fn ends(&self) -> Duration {
        self.ends
    }

    /// How long it has been shown at `now`.
    #[must_use]
    pub fn age(&self, now: Duration) -> Duration {
        now.saturating_sub(self.started)
    }
}

/// The alerts of one widget: one shown, the others waiting.
#[derive(Debug, Clone)]
pub struct AlertQueue {
    pacing: AlertPacing,
    limiter: RateLimiter,
    waiting: VecDeque<Waiting>,
    playing: Option<PlayingAlert>,
    /// The earliest time the next alert may start: the end of the last
    /// one and the gap.
    free_at: Duration,
    dropped: u64,
}

impl AlertQueue {
    /// An empty queue paced by `pacing`.
    #[must_use]
    pub fn new(pacing: AlertPacing) -> Self {
        Self {
            pacing,
            limiter: RateLimiter::new(pacing.limit),
            waiting: VecDeque::new(),
            playing: None,
            free_at: Duration::ZERO,
            dropped: 0,
        }
    }

    /// The pacing applied.
    #[must_use]
    pub fn pacing(&self) -> AlertPacing {
        self.pacing
    }

    /// Pace the next alerts by `pacing`. The alert shown keeps its end;
    /// a new rate limit starts counting from now.
    pub fn set_pacing(&mut self, pacing: AlertPacing) {
        if pacing.limit != self.pacing.limit {
            self.limiter = RateLimiter::new(pacing.limit);
        }
        self.pacing = pacing;
    }

    /// Give the queue an alert.
    pub fn push(&mut self, event: AlertEvent) -> Pushed {
        if let Some(waiting) = self
            .waiting
            .iter_mut()
            .find(|waiting| waiting.event.absorbs(&event))
        {
            waiting.event.absorb(&event);
            waiting.count = waiting.count.saturating_add(1);
            return Pushed::Merged;
        }
        if self.waiting.len() >= MAX_PENDING_ALERTS {
            let test = self
                .waiting
                .iter()
                .position(|waiting| waiting.event.origin() == AlertOrigin::Test);
            match test {
                Some(at) if event.origin() == AlertOrigin::Provider => {
                    self.waiting.remove(at);
                }
                _ => {
                    self.dropped = self.dropped.saturating_add(1);
                    return Pushed::Dropped;
                }
            }
        }
        self.waiting.push_back(Waiting { event, count: 1 });
        Pushed::Queued
    }

    /// The alert shown at `now`, after ending the one whose time is over
    /// and starting the next one when the gap and the rate limit allow.
    /// `now` should not go back.
    pub fn advance(&mut self, now: Duration) -> Option<&PlayingAlert> {
        if self.playing.as_ref().is_some_and(|alert| alert.ends <= now) {
            self.playing = None;
        }
        if self.playing.is_none()
            && now >= self.free_at
            && !self.waiting.is_empty()
            && self.limiter.try_acquire(now).is_ok()
        {
            if let Some(next) = self.waiting.pop_front() {
                let ends = now.saturating_add(self.pacing.shown_for);
                self.free_at = ends.saturating_add(self.pacing.gap);
                self.playing = Some(PlayingAlert {
                    event: next.event,
                    count: next.count,
                    started: now,
                    ends,
                });
            }
        }
        self.playing.as_ref()
    }

    /// The alert shown, as of the last [`AlertQueue::advance`].
    #[must_use]
    pub fn playing(&self) -> Option<&PlayingAlert> {
        self.playing.as_ref()
    }

    /// When [`AlertQueue::advance`] should be called next for the widget
    /// to change on its own: the end of the alert shown, or the moment the
    /// next one may start; `None` when nothing is shown or waits.
    #[must_use]
    pub fn next_change(&self, now: Duration) -> Option<Duration> {
        if let Some(alert) = &self.playing {
            return Some(alert.ends.max(now));
        }
        if self.waiting.is_empty() {
            return None;
        }
        let limited = self
            .limiter
            .check(now)
            .err()
            .map_or(now, |wait| now.saturating_add(wait));
        Some(limited.max(self.free_at).max(now))
    }

    /// How many alerts wait.
    #[must_use]
    pub fn waiting(&self) -> usize {
        self.waiting.len()
    }

    /// How many alerts were dropped because the queue was full.
    #[must_use]
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// End the alert shown at `now`; the next one waits for the gap.
    pub fn skip(&mut self, now: Duration) {
        if self.playing.take().is_some() {
            self.free_at = now.saturating_add(self.pacing.gap);
        }
    }

    /// Apply what a moderator of `platform` removed from its chat at `now`:
    /// the alerts it told, waiting or shown, lose the viewer's words or go
    /// ([`Moderated`]). Whether any did. Follows told together go by the
    /// first of them, the only one named.
    pub fn take_back(
        &mut self,
        platform: &PlatformId,
        moderated: Moderated<'_>,
        now: Duration,
    ) -> bool {
        let mut changed = false;
        self.waiting.retain_mut(|waiting| {
            let taken = waiting.event.take_back(platform, moderated);
            changed |= taken != TakenBack::Nothing;
            taken != TakenBack::Whole
        });
        let shown = self.playing.as_mut().map_or(TakenBack::Nothing, |alert| {
            alert.event.take_back(platform, moderated)
        });
        if shown == TakenBack::Whole {
            self.skip(now);
        }
        changed || shown != TakenBack::Nothing
    }

    /// Forget every alert, shown or waiting, and the test alerts with
    /// them. The time an alert shown had left holds nothing back any more:
    /// the next alert is shown at once, within the rate limit.
    pub fn clear(&mut self) {
        self.waiting.clear();
        if self.playing.take().is_some() {
            self.free_at = Duration::ZERO;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alert::{AlertKind, AlertKindTag};
    use crate::chat::{ProviderId, UnixMillis};

    fn secs(value: u64) -> Duration {
        Duration::from_secs(value)
    }

    fn event(kind: AlertKind, name: &str) -> AlertEvent {
        AlertEvent::new(
            PlatformId::new("twitch"),
            kind,
            name,
            UnixMillis::from_millis(0),
        )
    }

    fn raid(viewers: u32) -> AlertEvent {
        event(AlertKind::Raid { viewers }, "channel")
    }

    fn pacing(shown: u64, gap: u64, max: u32, window: u64) -> AlertPacing {
        AlertPacing {
            shown_for: secs(shown),
            gap: secs(gap),
            limit: RateLimit::new(NonZeroU32::new(max).unwrap(), secs(window)),
        }
    }

    fn viewers(alert: Option<&PlayingAlert>) -> Option<u32> {
        match alert?.event().kind() {
            AlertKind::Raid { viewers } => Some(*viewers),
            _ => None,
        }
    }

    #[test]
    fn alerts_are_shown_one_at_a_time_with_a_gap() {
        let mut queue = AlertQueue::new(pacing(5, 1, 100, 60));
        assert_eq!(queue.next_change(secs(0)), None);
        queue.push(raid(1));
        queue.push(raid(2));
        assert_eq!(queue.next_change(secs(0)), Some(secs(0)));
        assert_eq!(viewers(queue.advance(secs(0))), Some(1));
        assert_eq!(queue.next_change(secs(2)), Some(secs(5)));
        assert_eq!(viewers(queue.advance(secs(4))), Some(1));
        // Over at 5, then the gap until 6.
        assert_eq!(viewers(queue.advance(secs(5))), None);
        assert_eq!(queue.next_change(secs(5)), Some(secs(6)));
        assert_eq!(viewers(queue.advance(secs(6))), Some(2));
        assert_eq!(queue.playing().map(PlayingAlert::ends), Some(secs(11)));
        assert_eq!(queue.playing().map(|a| a.age(secs(8))), Some(secs(2)));
        assert_eq!(viewers(queue.advance(secs(11))), None);
        assert_eq!(queue.next_change(secs(11)), None);
    }

    #[test]
    fn the_rate_limit_holds_alerts_back() {
        // Two a minute, shown one second each with no gap.
        let mut queue = AlertQueue::new(pacing(1, 0, 2, 60));
        for n in 1..=3 {
            queue.push(raid(n));
        }
        assert_eq!(viewers(queue.advance(secs(0))), Some(1));
        assert_eq!(viewers(queue.advance(secs(1))), Some(2));
        assert_eq!(viewers(queue.advance(secs(2))), None);
        assert_eq!(queue.waiting(), 1);
        // The first start leaves the window at 60.
        assert_eq!(queue.next_change(secs(2)), Some(secs(60)));
        assert_eq!(viewers(queue.advance(secs(59))), None);
        assert_eq!(viewers(queue.advance(secs(60))), Some(3));
    }

    #[test]
    fn a_burst_of_follows_becomes_one_alert() {
        let mut queue = AlertQueue::new(AlertPacing::default());
        assert_eq!(
            queue.push(event(AlertKind::Follow, "first")),
            Pushed::Queued
        );
        for n in 0..49 {
            assert_eq!(
                queue.push(event(AlertKind::Follow, &format!("f{n}"))),
                Pushed::Merged
            );
        }
        queue.push(raid(3));
        assert_eq!(queue.waiting(), 2);
        let shown = queue.advance(secs(0)).unwrap();
        assert_eq!(shown.event().name(), "first");
        assert_eq!(shown.count(), 50);
        // A follow arriving while the first is shown waits for the next.
        assert_eq!(queue.push(event(AlertKind::Follow, "late")), Pushed::Queued);
    }

    #[test]
    fn one_viewers_gifts_add_up() {
        let mut queue = AlertQueue::new(AlertPacing::default());
        let gifts = |count| event(AlertKind::GiftedSubscriptions { count }, "gifter");
        queue.push(gifts(5));
        assert_eq!(queue.push(gifts(1)), Pushed::Merged);
        assert_eq!(queue.push(gifts(10)), Pushed::Merged);
        let shown = queue.advance(secs(0)).unwrap();
        assert_eq!(
            shown.event().kind(),
            &AlertKind::GiftedSubscriptions { count: 16 }
        );
    }

    #[test]
    fn a_full_queue_drops_new_alerts_but_makes_room_from_tests() {
        let mut queue = AlertQueue::new(AlertPacing::default());
        let test = AlertEvent::test(
            AlertKindTag::Raid,
            PlatformId::new("twitch"),
            UnixMillis::from_millis(0),
        );
        assert_eq!(queue.push(test.clone()), Pushed::Queued);
        for n in 1..MAX_PENDING_ALERTS {
            let n = u32::try_from(n).unwrap();
            assert_eq!(queue.push(raid(n)), Pushed::Queued);
        }
        assert_eq!(queue.waiting(), MAX_PENDING_ALERTS);
        // A test alert never pushes a platform's out.
        assert_eq!(queue.push(test), Pushed::Dropped);
        // A platform's alert takes the test alert's place.
        assert_eq!(queue.push(raid(1000)), Pushed::Queued);
        assert_eq!(queue.waiting(), MAX_PENDING_ALERTS);
        assert_eq!(queue.push(raid(1001)), Pushed::Dropped);
        assert_eq!(queue.dropped(), 2);
        assert_eq!(viewers(queue.advance(secs(0))), Some(1));
    }

    #[test]
    fn skip_and_clear() {
        let mut queue = AlertQueue::new(pacing(5, 2, 100, 60));
        queue.push(raid(1));
        queue.push(raid(2));
        queue.push(raid(3));
        queue.advance(secs(0));
        queue.skip(secs(1));
        assert_eq!(queue.playing(), None);
        assert_eq!(queue.next_change(secs(1)), Some(secs(3)));
        assert_eq!(viewers(queue.advance(secs(3))), Some(2));
        queue.clear();
        assert_eq!(queue.playing(), None);
        assert_eq!(queue.waiting(), 0);
        assert_eq!(queue.next_change(secs(3)), None);
        // The alert cleared would have held the next one until 10.
        queue.push(raid(4));
        assert_eq!(viewers(queue.advance(secs(4))), Some(4));
    }

    #[test]
    fn a_banned_viewers_alerts_end_and_wait_no_more() {
        let id = |value: &str| ProviderId::new(value).unwrap();
        let cheer = |bits, author: &str| {
            event(AlertKind::Cheer { bits }, author)
                .with_message("words")
                .with_ids(None, Some(id(author)))
        };
        let twitch = PlatformId::new("twitch");
        let mut queue = AlertQueue::new(pacing(5, 2, 100, 60));
        for (bits, author) in [(1, "troll"), (2, "troll"), (3, "ada")] {
            queue.push(cheer(bits, author));
        }
        queue.advance(secs(0));
        assert!(queue.take_back(&twitch, Moderated::Author(&id("troll")), secs(1)));
        assert_eq!((queue.playing(), queue.waiting()), (None, 1));
        // The next one waits for the gap, and keeps its words until the
        // chat is cleared.
        assert_eq!(queue.advance(secs(2)), None);
        let shown = queue.advance(secs(3)).unwrap().event().clone();
        assert_eq!((shown.name(), shown.message()), ("ada", Some("words")));
        assert!(queue.take_back(&twitch, Moderated::Everything, secs(4)));
        let shown = queue.playing().unwrap();
        assert_eq!((shown.event().message(), shown.ends()), (None, secs(8)));
        assert!(!queue.take_back(&twitch, Moderated::Everything, secs(4)));
    }

    #[test]
    fn new_pacing_applies_to_the_next_alert() {
        let mut queue = AlertQueue::new(pacing(5, 0, 100, 60));
        queue.push(raid(1));
        queue.push(raid(2));
        queue.advance(secs(0));
        queue.set_pacing(pacing(2, 0, 100, 60));
        assert_eq!(queue.pacing().shown_for, secs(2));
        // The alert shown keeps its end.
        assert_eq!(viewers(queue.advance(secs(4))), Some(1));
        assert_eq!(viewers(queue.advance(secs(5))), Some(2));
        assert_eq!(queue.playing().map(PlayingAlert::ends), Some(secs(7)));
    }
}
