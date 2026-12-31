//! The answers of a condition over time.

use std::time::Duration;

use super::condition::{Check, Group, Test};

/// What a condition is worth at one moment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reading {
    /// The whole; `None` when it is not known.
    pub truth: Option<bool>,
    /// Each check, in the order of [`Group::checks`].
    pub checks: Vec<Option<bool>>,
    /// When a check that waits for its time will have waited enough, if
    /// nothing changes: read again then.
    pub next: Option<Duration>,
}

/// Since when a check has had its answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Since {
    answer: Option<bool>,
    at: Duration,
}

/// Follows the checks of one condition. Make another for another
/// condition.
#[derive(Debug, Clone, Default)]
pub struct Watched {
    since: Vec<Since>,
}

impl Watched {
    /// Read `condition` at `now`, `test` answering each state, `None` when
    /// it cannot. Events are false here: see [`Self::told`].
    pub fn read(
        &mut self,
        condition: &Group,
        now: Duration,
        test: &mut dyn FnMut(&Test) -> Option<bool>,
    ) -> Reading {
        let checks = condition.checks();
        let first = Since {
            answer: None,
            at: now,
        };
        self.since.resize(checks.len(), first);
        let mut next: Option<Duration> = None;
        let answers: Vec<Option<bool>> = checks
            .iter()
            .zip(&mut self.since)
            .map(|(check, since)| {
                if check.test.is_event() {
                    return Some(false);
                }
                let answer = test(&check.test).map(|answer| answer != check.negated);
                if since.answer != answer {
                    *since = Since { answer, at: now };
                }
                let ready = since.at + Duration::from_millis(u64::from(check.for_ms));
                if answer == Some(true) && now < ready {
                    next = Some(next.map_or(ready, |next| next.min(ready)));
                    return Some(false);
                }
                answer
            })
            .collect();
        Reading {
            truth: condition.truth(&answers),
            checks: answers,
            next,
        }
    }

    /// What `condition` is worth as an event is told: `reading` with the
    /// events `is_it` knows as true. `None` when the condition does not
    /// wait for it.
    pub fn told(
        condition: &Group,
        reading: &Reading,
        is_it: &dyn Fn(&Test) -> bool,
    ) -> Option<Reading> {
        let mut answers = reading.checks.clone();
        let mut concerned = false;
        let checks: Vec<&Check> = condition.checks();
        for (check, answer) in checks.iter().zip(&mut answers) {
            if check.test.is_event() && is_it(&check.test) {
                concerned = true;
                *answer = Some(true);
            }
        }
        concerned.then(|| Reading {
            truth: condition.truth(&answers),
            checks: answers,
            next: None,
        })
    }
}
