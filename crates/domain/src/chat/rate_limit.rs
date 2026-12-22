//! A limit on how often messages are sent to one chat.
//!
//! Providers cap how many messages an account may send to a chat in a
//! period, and some of them lock an account out for a while when the cap
//! is passed. [`RateLimiter`] keeps Open Record under a [`RateLimit`]: it
//! remembers when the last messages were sent and refuses one that would
//! make more than `max` in any `window`, saying how long to wait.
//!
//! The domain reads no clock: the caller passes the time as a
//! [`Duration`] since any fixed origin of a monotonic clock (such as the
//! moment the application started).

use std::collections::VecDeque;
use std::num::NonZeroU32;
use std::time::Duration;

/// At most `max` messages in any `window`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RateLimit {
    /// Most messages in one window.
    pub max: NonZeroU32,
    /// The window.
    pub window: Duration,
}

impl RateLimit {
    /// At most `max` messages in any `window`.
    #[must_use]
    pub const fn new(max: NonZeroU32, window: Duration) -> Self {
        Self { max, window }
    }
}

/// Keeps a chat's outgoing messages under a [`RateLimit`] (a sliding
/// window over the times of the last messages sent).
#[derive(Debug, Clone)]
pub struct RateLimiter {
    limit: RateLimit,
    sent: VecDeque<Duration>,
}

impl RateLimiter {
    /// A limiter for `limit` that has seen no message.
    #[must_use]
    pub fn new(limit: RateLimit) -> Self {
        Self {
            limit,
            sent: VecDeque::new(),
        }
    }

    /// The limit applied.
    #[must_use]
    pub fn limit(&self) -> RateLimit {
        self.limit
    }

    /// `Ok` if a message may be sent at `now`; otherwise how long to wait
    /// until one may. Changes nothing.
    pub fn check(&self, now: Duration) -> Result<(), Duration> {
        let max = self.limit.max.get() as usize;
        let in_window = self
            .sent
            .iter()
            .filter(|&&at| now.saturating_sub(at) < self.limit.window)
            .count();
        if in_window < max {
            return Ok(());
        }
        // The oldest message in the window leaves it first.
        let oldest = self.sent[self.sent.len() - in_window];
        Err((oldest + self.limit.window).saturating_sub(now))
    }

    /// Record a message sent at `now` if the limit allows it; otherwise
    /// return how long to wait, recording nothing. A `now` earlier than
    /// the last message recorded counts as that message's time.
    pub fn try_acquire(&mut self, now: Duration) -> Result<(), Duration> {
        let now = self.sent.back().map_or(now, |&last| now.max(last));
        self.check(now)?;
        while self
            .sent
            .front()
            .is_some_and(|&at| now.saturating_sub(at) >= self.limit.window)
        {
            self.sent.pop_front();
        }
        self.sent.push_back(now);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limit(max: u32, window_secs: u64) -> RateLimit {
        RateLimit::new(
            NonZeroU32::new(max).expect("non-zero"),
            Duration::from_secs(window_secs),
        )
    }

    fn secs(value: u64) -> Duration {
        Duration::from_secs(value)
    }

    #[test]
    fn up_to_max_messages_pass_in_one_window() {
        let mut limiter = RateLimiter::new(limit(3, 30));
        for _ in 0..3 {
            assert_eq!(limiter.try_acquire(secs(0)), Ok(()));
        }
        assert_eq!(limiter.try_acquire(secs(0)), Err(secs(30)));
        assert_eq!(limiter.try_acquire(secs(10)), Err(secs(20)));
        assert_eq!(limiter.check(secs(29)), Err(secs(1)));
    }

    #[test]
    fn the_window_slides() {
        let mut limiter = RateLimiter::new(limit(2, 30));
        limiter.try_acquire(secs(0)).expect("first");
        limiter.try_acquire(secs(20)).expect("second");
        // The first leaves the window at 30 s, the second at 50 s.
        assert_eq!(limiter.try_acquire(secs(29)), Err(secs(1)));
        assert_eq!(limiter.try_acquire(secs(30)), Ok(()));
        assert_eq!(limiter.try_acquire(secs(31)), Err(secs(19)));
        assert_eq!(limiter.try_acquire(secs(50)), Ok(()));
    }

    #[test]
    fn a_refused_message_is_not_counted() {
        let mut limiter = RateLimiter::new(limit(1, 10));
        limiter.try_acquire(secs(0)).expect("first");
        for at in 1..10 {
            assert!(limiter.try_acquire(secs(at)).is_err());
        }
        assert_eq!(limiter.try_acquire(secs(10)), Ok(()));
    }

    #[test]
    fn twenty_in_thirty_seconds() {
        // A provider's documented cap such as 20 messages per 30 seconds:
        // a burst of 20 passes, the 21st waits for the first to expire.
        let mut limiter = RateLimiter::new(limit(20, 30));
        let mut passed = 0;
        for ms in (0..1000).step_by(10) {
            if limiter.try_acquire(Duration::from_millis(ms)).is_ok() {
                passed += 1;
            }
        }
        assert_eq!(passed, 20);
        assert_eq!(
            limiter.check(Duration::from_millis(1000)),
            Err(Duration::from_secs(29))
        );
    }

    #[test]
    fn time_going_back_is_clamped() {
        let mut limiter = RateLimiter::new(limit(1, 10));
        limiter.try_acquire(secs(100)).expect("first");
        // An earlier time counts as the last message's time.
        assert_eq!(limiter.try_acquire(secs(5)), Err(secs(10)));
        assert_eq!(limiter.try_acquire(secs(110)), Ok(()));
    }

    #[test]
    fn memory_stays_bounded_by_max() {
        let mut limiter = RateLimiter::new(limit(5, 1));
        for at in 0..10_000 {
            let _ = limiter.try_acquire(Duration::from_millis(at * 7));
            assert!(limiter.sent.len() <= 5);
        }
    }
}
