//! Spans of capture time the user marked: spans a flashback must never
//! replay ([`Exclusions`]) and spans Smart Skip may jump over while
//! catching up ([`SkipMarks`]).
//!
//! Both are bounded, and each one gives way in its safe direction when
//! full: exclusions merge their two closest neighbours (more is excluded,
//! never less); skip marks forget the oldest (less is skipped, never
//! more). A span still open (the user started it and has not ended it)
//! runs to the end of time until it is closed.

use std::collections::VecDeque;

use thiserror::Error;

/// A span of capture times on the media clock, in nanoseconds: from
/// `from_ns` (included) to `to_ns` (excluded). An open span ends at
/// `i64::MAX`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CaptureSpan {
    from_ns: i64,
    to_ns: i64,
}

impl CaptureSpan {
    /// The span from `from_ns` to `to_ns`; `None` unless `from_ns <
    /// to_ns`.
    #[must_use]
    pub const fn new(from_ns: i64, to_ns: i64) -> Option<Self> {
        if from_ns < to_ns {
            Some(Self { from_ns, to_ns })
        } else {
            None
        }
    }

    /// A span from `from_ns` that has no end yet.
    #[must_use]
    pub const fn open(from_ns: i64) -> Self {
        Self {
            from_ns,
            to_ns: i64::MAX,
        }
    }

    /// Its first capture time.
    #[must_use]
    pub const fn from_ns(self) -> i64 {
        self.from_ns
    }

    /// The capture time just after it.
    #[must_use]
    pub const fn to_ns(self) -> i64 {
        self.to_ns
    }

    /// Whether it has no end yet.
    #[must_use]
    pub const fn is_open(self) -> bool {
        self.to_ns == i64::MAX
    }

    /// Whether the two spans share a capture time.
    #[must_use]
    pub const fn overlaps(self, other: Self) -> bool {
        self.from_ns < other.to_ns && other.from_ns < self.to_ns
    }

    /// Whether `other` lies wholly inside this span.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.from_ns <= other.from_ns && other.to_ns <= self.to_ns
    }

    /// Whether `capture_ns` lies inside this span.
    #[must_use]
    pub const fn holds(self, capture_ns: i64) -> bool {
        self.from_ns <= capture_ns && capture_ns < self.to_ns
    }

    /// Its length in nanoseconds, saturating.
    #[must_use]
    pub const fn length_ns(self) -> i64 {
        self.to_ns.saturating_sub(self.from_ns)
    }
}

/// What the user marked a span as (TASK.md 17.7c).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MarkKind {
    /// A game or app menu.
    Menu,
    /// Waiting for a match.
    Matchmaking,
    /// A loading screen.
    Loading,
    /// The streamer is away ("be right back").
    Brb,
}

impl MarkKind {
    /// Every kind.
    pub const ALL: [Self; 4] = [Self::Menu, Self::Matchmaking, Self::Loading, Self::Brb];
}

/// A span the user marked as one [`MarkKind`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MarkedSpan {
    /// What it was marked as.
    pub kind: MarkKind,
    /// The span.
    pub span: CaptureSpan,
}

/// Why a span command was refused; nothing changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum SpanError {
    /// A span is already open: end it first.
    #[error("a span is already open")]
    AlreadyOpen,
    /// No span is open.
    #[error("no span is open")]
    NotOpen,
    /// The end is not after the open span's start.
    #[error("the end is not after the start")]
    EndBeforeStart,
}

/// The spans the user excluded from flashbacks (TASK.md 17.7a). Kept
/// sorted, overlapping and touching spans merged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exclusions {
    spans: Vec<CaptureSpan>,
    open: Option<i64>,
    capacity: usize,
}

impl Exclusions {
    /// The closed spans kept unless set otherwise.
    pub const DEFAULT_CAPACITY: usize = 64;

    /// No exclusion, at most `capacity` closed spans (at least one).
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            spans: Vec::with_capacity(capacity + 1),
            open: None,
            capacity,
        }
    }

    /// Exclude `span`. When more spans than the capacity are held, the two
    /// closest neighbours merge into one span covering both and what lies
    /// between them: more is excluded, never less.
    pub fn exclude(&mut self, span: CaptureSpan) {
        let at = self
            .spans
            .partition_point(|held| held.from_ns < span.from_ns);
        self.spans.insert(at, span);
        self.merge_touching();
        while self.spans.len() > self.capacity {
            self.merge_closest();
        }
    }

    /// Start excluding from `at_ns`, until [`Self::end`].
    ///
    /// # Errors
    ///
    /// [`SpanError::AlreadyOpen`].
    pub fn begin(&mut self, at_ns: i64) -> Result<(), SpanError> {
        if self.open.is_some() {
            return Err(SpanError::AlreadyOpen);
        }
        self.open = Some(at_ns);
        Ok(())
    }

    /// End the open exclusion at `at_ns` (excluded), and keep it.
    ///
    /// # Errors
    ///
    /// [`SpanError::NotOpen`], or [`SpanError::EndBeforeStart`] when
    /// `at_ns` is not after its start (it stays open).
    pub fn end(&mut self, at_ns: i64) -> Result<CaptureSpan, SpanError> {
        let from = self.open.ok_or(SpanError::NotOpen)?;
        let span = CaptureSpan::new(from, at_ns).ok_or(SpanError::EndBeforeStart)?;
        self.open = None;
        self.exclude(span);
        Ok(span)
    }

    /// Forget the spans that end at or before `oldest_ns`: the store no
    /// longer holds what they cover.
    pub fn forget_before(&mut self, oldest_ns: i64) {
        self.spans.retain(|span| span.to_ns > oldest_ns);
    }

    /// The closed spans, oldest first.
    #[must_use]
    pub fn spans(&self) -> &[CaptureSpan] {
        &self.spans
    }

    /// The open exclusion, if one is open.
    #[must_use]
    pub fn open(&self) -> Option<CaptureSpan> {
        self.open.map(CaptureSpan::open)
    }

    /// Whether `span` shares a capture time with an exclusion, open or
    /// closed.
    #[must_use]
    pub fn overlaps(&self, span: CaptureSpan) -> bool {
        self.open().is_some_and(|open| open.overlaps(span))
            || self.spans.iter().any(|held| held.overlaps(span))
    }

    /// The latest part of `span` that shares no capture time with an
    /// exclusion; `None` when all of it is excluded.
    #[must_use]
    pub fn latest_free(&self, span: CaptureSpan) -> Option<CaptureSpan> {
        let mut to_ns = self
            .open
            .map_or(span.to_ns, |open_ns| open_ns.min(span.to_ns));
        // Sorted, and none overlaps another.
        for held in self.spans.iter().rev() {
            if held.from_ns >= to_ns {
                continue;
            }
            if held.to_ns < to_ns {
                return CaptureSpan::new(span.from_ns.max(held.to_ns), to_ns);
            }
            to_ns = held.from_ns;
        }
        CaptureSpan::new(span.from_ns, to_ns)
    }

    fn merge_touching(&mut self) {
        let mut merged: usize = 0;
        for index in 1..self.spans.len() {
            let next = self.spans[index];
            let last = &mut self.spans[merged];
            if next.from_ns <= last.to_ns {
                last.to_ns = last.to_ns.max(next.to_ns);
            } else {
                merged += 1;
                self.spans[merged] = next;
            }
        }
        self.spans.truncate(merged + 1);
    }

    fn merge_closest(&mut self) {
        let Some(at) = (1..self.spans.len()).min_by_key(|&index| {
            self.spans[index]
                .from_ns
                .saturating_sub(self.spans[index - 1].to_ns)
        }) else {
            return;
        };
        let next = self.spans.remove(at);
        let last = &mut self.spans[at - 1];
        last.to_ns = last.to_ns.max(next.to_ns);
    }
}

impl Default for Exclusions {
    fn default() -> Self {
        Self::new(Self::DEFAULT_CAPACITY)
    }
}

/// The spans the user marked for Smart Skip (TASK.md 17.7c), oldest
/// first. Marks may overlap; each is kept as the user made it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkipMarks {
    marks: VecDeque<MarkedSpan>,
    open: Option<(MarkKind, i64)>,
    capacity: usize,
}

impl SkipMarks {
    /// The closed marks kept unless set otherwise.
    pub const DEFAULT_CAPACITY: usize = 64;

    /// No mark, at most `capacity` closed marks (at least one).
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            marks: VecDeque::with_capacity(capacity + 1),
            open: None,
            capacity,
        }
    }

    /// Keep `span` marked as `kind`. When full, the oldest mark is
    /// forgotten: less is skipped, never more.
    pub fn mark(&mut self, kind: MarkKind, span: CaptureSpan) {
        let at = self
            .marks
            .partition_point(|held| held.span.from_ns <= span.from_ns);
        self.marks.insert(at, MarkedSpan { kind, span });
        while self.marks.len() > self.capacity {
            self.marks.pop_front();
        }
    }

    /// Start a mark of `kind` at `at_ns`, until [`Self::end`].
    ///
    /// # Errors
    ///
    /// [`SpanError::AlreadyOpen`].
    pub fn begin(&mut self, kind: MarkKind, at_ns: i64) -> Result<(), SpanError> {
        if self.open.is_some() {
            return Err(SpanError::AlreadyOpen);
        }
        self.open = Some((kind, at_ns));
        Ok(())
    }

    /// End the open mark at `at_ns` (excluded), and keep it.
    ///
    /// # Errors
    ///
    /// [`SpanError::NotOpen`], or [`SpanError::EndBeforeStart`] when
    /// `at_ns` is not after its start (it stays open).
    pub fn end(&mut self, at_ns: i64) -> Result<MarkedSpan, SpanError> {
        let (kind, from) = self.open.ok_or(SpanError::NotOpen)?;
        let span = CaptureSpan::new(from, at_ns).ok_or(SpanError::EndBeforeStart)?;
        self.open = None;
        self.mark(kind, span);
        Ok(MarkedSpan { kind, span })
    }

    /// Forget the marks that end at or before `oldest_ns`.
    pub fn forget_before(&mut self, oldest_ns: i64) {
        self.marks.retain(|mark| mark.span.to_ns > oldest_ns);
    }

    /// Every mark, the open one last (as a span with no end).
    pub fn marks(&self) -> impl Iterator<Item = MarkedSpan> + '_ {
        self.marks
            .iter()
            .copied()
            .chain(self.open.map(|(kind, from)| MarkedSpan {
                kind,
                span: CaptureSpan::open(from),
            }))
    }
}

impl Default for SkipMarks {
    fn default() -> Self {
        Self::new(Self::DEFAULT_CAPACITY)
    }
}
