//! What a destination's controller asks about the content it plays
//! (`TASK.md` 17.7a, 17.7c; ADR-0244, ADR-0301): which moments to replay
//! while the delayed content does not play, and which marked spans to jump
//! over while catching up.
//!
//! [`StoreDirector`] answers over the keyframe index of the shared store
//! with Smart Flashback ([`super::select`]) and Smart Skip
//! ([`super::skip`]). It keeps what its destination broadcast and how often
//! each moment was replayed; the user's marks ([`DelayMarks`]) are shared
//! by every destination.
//!
//! Asked at a splice, never per packet; pure but for the lock of the
//! marks, held for as long as they are copied.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::keyframes_of;
use super::ledger::BroadcastLedger;
use super::select::{choose, FlashbackQuery, FlashbackRules, Horizon, ReplayHistory};
use super::skip::{next_jump, SkipJump, SkipKinds, SkipQuery};
use super::spans::{CaptureSpan, Exclusions, MarkKind, SkipMarks, SpanError};
use crate::services::delay_controller::{DelayDirector, Keyframe, ReplayAsk, SkipAsk};
use crate::services::packet_store::{Epoch, KeyframeEntry, PacketStore};

/// What the user said of the content while it was captured: spans never to
/// be replayed, and spans to jump over while catching up. Clones share it.
#[derive(Debug, Clone, Default)]
pub struct DelayMarks(Arc<Mutex<Marks>>);

#[derive(Debug, Default)]
struct Marks {
    excluded: Exclusions,
    skipped: SkipMarks,
    open: Option<MarkKind>,
    private: bool,
}

impl DelayMarks {
    fn lock(&self) -> MutexGuard<'_, Marks> {
        // Every critical section leaves valid marks before anything that
        // can panic.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Begin a span of `kind` at `at_ns`, the media clock now, or end the
    /// one open. A span of another kind ends where this one begins.
    /// Returns the kind open afterwards.
    pub fn toggle_skip(&self, kind: MarkKind, at_ns: i64) -> Option<MarkKind> {
        let mut marks = self.lock();
        let open = marks.open.take();
        if open.is_some() {
            Self::ended(marks.skipped.end(at_ns).err());
        }
        if open != Some(kind) && marks.skipped.begin(kind, at_ns).is_ok() {
            marks.open = Some(kind);
        }
        marks.open
    }

    /// Begin a span never to be replayed at `at_ns`, or end the one open.
    /// Returns whether one is open afterwards.
    pub fn toggle_private(&self, at_ns: i64) -> bool {
        let mut marks = self.lock();
        if marks.private {
            Self::ended(marks.excluded.end(at_ns).err());
            marks.private = false;
        } else {
            marks.private = marks.excluded.begin(at_ns).is_ok();
        }
        marks.private
    }

    /// Never replay what was captured from `from_ns` to `to_ns`.
    pub fn exclude(&self, from_ns: i64, to_ns: i64) {
        if let Some(span) = CaptureSpan::new(from_ns, to_ns) {
            self.lock().excluded.exclude(span);
        }
    }

    /// The span of content open now, and whether what is captured now is
    /// never replayed.
    #[must_use]
    pub fn open(&self) -> (Option<MarkKind>, bool) {
        let marks = self.lock();
        (marks.open, marks.private)
    }

    /// Forget every mark: the stream ended, and its content with it.
    pub fn clear(&self) {
        *self.lock() = Marks::default();
    }

    /// Forget the spans that ended before `oldest_ns`.
    fn forget_before(&self, oldest_ns: i64) {
        let mut marks = self.lock();
        marks.excluded.forget_before(oldest_ns);
        marks.skipped.forget_before(oldest_ns);
    }

    /// A span that ended no later than it began held nothing.
    fn ended(refused: Option<SpanError>) {
        if let Some(error) = refused {
            tracing::debug!(%error, "a mark of the delayed content held nothing");
        }
    }
}

/// Answers a controller over the shared store; see the module
/// documentation.
#[derive(Debug)]
pub struct StoreDirector {
    store: PacketStore,
    marks: DelayMarks,
    /// Choose the moments replayed; `None` leaves the controller its own
    /// Replay Loop of the last ones.
    rules: Option<FlashbackRules>,
    /// Whether marked spans are jumped over.
    skips: SkipKinds,
    ledger: BroadcastLedger,
    history: ReplayHistory,
    held: Vec<KeyframeEntry>,
}

impl StoreDirector {
    /// Over `store` and the user's `marks`: replays by `rules`, and jumps
    /// over the marks of `skips`.
    #[must_use]
    pub fn new(
        store: PacketStore,
        marks: DelayMarks,
        rules: Option<FlashbackRules>,
        skips: SkipKinds,
    ) -> Self {
        Self {
            store,
            marks,
            rules,
            skips,
            ledger: BroadcastLedger::default(),
            history: ReplayHistory::default(),
            held: Vec::new(),
        }
    }

    /// The keyframes held now, and forget what is not any more.
    fn keyframes(&mut self) -> Vec<Keyframe<Epoch>> {
        let mut keyframes = Vec::new();
        keyframes_of(&self.store, &mut self.held, &mut keyframes);
        if let Some(oldest) = self.held.first() {
            self.ledger.forget_before(oldest.capture.ticks);
            self.history.forget_before(oldest.position);
            self.marks.forget_before(oldest.capture.ticks);
        }
        keyframes
    }
}

impl DelayDirector<Epoch> for StoreDirector {
    fn chooses_replays(&self) -> bool {
        self.rules.is_some()
    }

    fn replay(&mut self, ask: &ReplayAsk<Epoch>) -> Option<(Keyframe<Epoch>, Keyframe<Epoch>)> {
        let rules = self.rules?;
        let mut keyframes = self.keyframes();
        keyframes.retain(|key| key.capture_ns >= ask.public_from_ns);
        let horizon = Horizon::new(ask.hold_ns, ask.protection, ask.now_ns)?;
        let chosen = {
            let marks = self.marks.lock();
            choose(
                &rules,
                &FlashbackQuery {
                    epoch: ask.epoch,
                    keyframes: &keyframes,
                    horizon,
                    // A gap ends the span of what was broadcast, and the
                    // controller leaves a replay that meets one.
                    gaps: &[],
                    excluded: &marks.excluded,
                    ledger: &self.ledger,
                    history: &self.history,
                },
            )
        }?;
        self.history.played(&chosen, &keyframes);
        Some((chosen.start, chosen.end))
    }

    fn replayable(&self, from_ns: i64, to_ns: i64) -> Option<(i64, i64)> {
        let span = CaptureSpan::new(from_ns, to_ns)?;
        let free = self.marks.lock().excluded.latest_free(span)?;
        Some((free.from_ns(), free.to_ns()))
    }

    fn sent(&mut self, capture_ns: i64) {
        self.ledger.sent(capture_ns);
    }

    fn cut(&mut self) {
        self.ledger.splice();
    }

    fn skip(&mut self, ask: &SkipAsk<Epoch>) -> Option<SkipJump<Epoch>> {
        if self.skips == SkipKinds::NONE {
            return None;
        }
        let marks: Vec<_> = self.marks.lock().skipped.marks().collect();
        if marks.is_empty() {
            return None;
        }
        let keyframes = self.keyframes();
        next_jump(&SkipQuery {
            epoch: ask.epoch,
            keyframes: &keyframes,
            next_position: ask.next_position,
            lag_ns: ask.lag_ns,
            target: ask.target,
            marks: &marks,
            kinds: self.skips,
        })
    }
}
