//! What one destination actually broadcast (TASK.md 17.7a, the
//! "already broadcast only" option; ADR-0224 § 3 names the need).
//!
//! The content behind a cursor's position was not all sent: an Instant
//! Skip jumped over some, a GOP-tail catch-up dropped GOP ends, a gap
//! lost packets. A "newest capture sent" horizon cannot tell those apart,
//! so the ledger keeps the spans of capture time sent without a break.
//!
//! The caller calls [`BroadcastLedger::sent`] for every video packet of
//! the delayed content its lane took, and [`BroadcastLedger::splice`] at
//! every break in it: a new segment, a skip, a trimmed GOP end, a gap.
//! Only video counts: audio stored ahead of a keyframe leaves with the
//! segment that starts there, and must not stretch the span back over
//! video that was never sent. Filler (a flashback, the slate) is not
//! recorded: it adds nothing that viewers had not seen.
//!
//! Bounded: when full, the oldest span is forgotten, so less content
//! counts as broadcast, never more.

use std::collections::VecDeque;

use super::spans::CaptureSpan;

/// The spans of capture time one destination broadcast; see the module
/// documentation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BroadcastLedger {
    spans: VecDeque<CaptureSpan>,
    current: Option<(i64, i64)>,
    capacity: usize,
}

impl BroadcastLedger {
    /// The closed spans kept unless set otherwise.
    pub const DEFAULT_CAPACITY: usize = 256;

    /// Nothing broadcast yet; at most `capacity` closed spans (at least
    /// one).
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            spans: VecDeque::with_capacity(capacity),
            current: None,
            capacity,
        }
    }

    /// The lane took a video packet of the delayed content captured at
    /// `capture_ns`. Should packets of one segment come out of capture
    /// order, the span grows to cover both ends.
    pub fn sent(&mut self, capture_ns: i64) {
        self.current = Some(match self.current {
            Some((first, last)) => (first.min(capture_ns), last.max(capture_ns)),
            None => (capture_ns, capture_ns),
        });
    }

    /// The delayed content broke here: what follows is not continuous
    /// with what came before.
    pub fn splice(&mut self) {
        let Some((first, last)) = self.current.take() else {
            return;
        };
        let Some(span) = CaptureSpan::new(first, last.saturating_add(1)) else {
            return;
        };
        if self.spans.len() == self.capacity {
            self.spans.pop_front();
        }
        self.spans.push_back(span);
    }

    /// Whether every capture time of `span` lies in one span broadcast
    /// without a break.
    #[must_use]
    pub fn covers(&self, span: CaptureSpan) -> bool {
        self.current_span().is_some_and(|sent| sent.contains(span))
            || self.spans.iter().any(|sent| sent.contains(span))
    }

    /// Forget the spans that end at or before `oldest_ns`: the store no
    /// longer holds what they cover.
    pub fn forget_before(&mut self, oldest_ns: i64) {
        self.spans.retain(|span| span.to_ns() > oldest_ns);
    }

    /// The closed spans, oldest first, then the one still growing.
    pub fn spans(&self) -> impl Iterator<Item = CaptureSpan> + '_ {
        self.spans.iter().copied().chain(self.current_span())
    }

    fn current_span(&self) -> Option<CaptureSpan> {
        self.current
            .and_then(|(first, last)| CaptureSpan::new(first, last.saturating_add(1)))
    }
}

impl Default for BroadcastLedger {
    fn default() -> Self {
        Self::new(Self::DEFAULT_CAPACITY)
    }
}
