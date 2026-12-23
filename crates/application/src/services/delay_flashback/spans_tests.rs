//! The user's exclusions and skip marks, the broadcast ledger and the
//! replay history: their commands, and that each one gives way in its
//! safe direction when full.

use super::ledger::BroadcastLedger;
use super::rng::{Rng, SECOND};
use super::select::{Flashback, ReplayHistory, ReplayMarker};
use super::spans::{CaptureSpan, Exclusions, MarkKind, SkipMarks, SpanError};
use crate::services::delay_controller::Keyframe;

fn span(from: i64, to: i64) -> CaptureSpan {
    CaptureSpan::new(from, to).unwrap()
}

#[test]
fn a_span_needs_its_end_after_its_start() {
    assert_eq!(CaptureSpan::new(5, 5), None);
    assert_eq!(CaptureSpan::new(6, 5), None);
    let held = span(5, 10);
    assert!(held.holds(5) && held.holds(9) && !held.holds(10) && !held.holds(4));
    assert!(held.overlaps(span(9, 20)) && !held.overlaps(span(10, 20)));
    assert!(held.contains(span(5, 10)) && !held.contains(span(4, 10)));
    assert_eq!(held.length_ns(), 5);
    assert!(CaptureSpan::open(3).is_open() && CaptureSpan::open(3).holds(i64::MAX - 1));
}

#[test]
fn exclusions_merge_overlapping_and_touching_spans() {
    let mut excluded = Exclusions::default();
    excluded.exclude(span(10, 20));
    excluded.exclude(span(30, 40));
    excluded.exclude(span(20, 25));
    excluded.exclude(span(35, 50));
    assert_eq!(excluded.spans(), &[span(10, 25), span(30, 50)]);
    assert!(excluded.overlaps(span(24, 26)));
    assert!(!excluded.overlaps(span(25, 30)));
    excluded.forget_before(25);
    assert_eq!(excluded.spans(), &[span(30, 50)]);
}

#[test]
fn the_latest_free_part_of_a_span_stops_at_what_is_excluded() {
    let mut excluded = Exclusions::default();
    assert_eq!(excluded.latest_free(span(5, 90)), Some(span(5, 90)));
    excluded.exclude(span(10, 20));
    excluded.exclude(span(40, 60));
    // After the last one, before it when it reaches the end, and beside
    // those that only touch the span.
    assert_eq!(excluded.latest_free(span(5, 90)), Some(span(60, 90)));
    assert_eq!(excluded.latest_free(span(5, 60)), Some(span(20, 40)));
    assert_eq!(excluded.latest_free(span(5, 50)), Some(span(20, 40)));
    assert_eq!(excluded.latest_free(span(30, 40)), Some(span(30, 40)));
    assert_eq!(excluded.latest_free(span(5, 15)), Some(span(5, 10)));
    assert_eq!(excluded.latest_free(span(45, 55)), None);
    // One still open runs to the end of time.
    excluded.begin(70).unwrap();
    assert_eq!(excluded.latest_free(span(5, 90)), Some(span(60, 70)));
    assert_eq!(excluded.latest_free(span(75, 90)), None);
}

#[test]
fn an_open_exclusion_covers_everything_after_its_start_until_it_ends() {
    let mut excluded = Exclusions::default();
    excluded.exclude(span(100, 200));
    excluded.begin(50).unwrap();
    assert_eq!(excluded.begin(60), Err(SpanError::AlreadyOpen));
    assert!(excluded.overlaps(span(1_000_000, 1_000_001)));
    assert_eq!(excluded.end(50), Err(SpanError::EndBeforeStart));
    assert_eq!(excluded.end(80), Ok(span(50, 80)));
    assert_eq!(excluded.end(90), Err(SpanError::NotOpen));
    // Ending the open span never drops a span excluded before it.
    assert_eq!(excluded.spans(), &[span(50, 80), span(100, 200)]);
    assert!(!excluded.overlaps(span(200, 300)));
}

#[test]
fn full_exclusions_merge_the_closest_spans_and_never_exclude_less() {
    for seed in 0..200 {
        let mut rng = Rng::new(seed);
        let capacity = usize::try_from(rng.below(4) + 1).unwrap();
        let mut excluded = Exclusions::new(capacity);
        let mut asked = Vec::new();
        for _ in 0..20 {
            let from = rng.between(0, 1000);
            let added = span(from, from + rng.between(1, 50));
            excluded.exclude(added);
            asked.push(added);
            assert!(excluded.spans().len() <= capacity, "seed {seed}");
        }
        for at in 0..1100 {
            if asked.iter().any(|held| held.holds(at)) {
                assert!(excluded.overlaps(span(at, at + 1)), "seed {seed}: {at}");
            }
        }
        let spans = excluded.spans();
        assert!(
            spans
                .windows(2)
                .all(|pair| pair[0].to_ns() < pair[1].from_ns()),
            "seed {seed}: sorted and apart"
        );
    }
}

#[test]
fn skip_marks_keep_the_users_spans_and_drop_the_oldest_when_full() {
    let mut marks = SkipMarks::new(2);
    marks.begin(MarkKind::Loading, 10).unwrap();
    assert_eq!(marks.begin(MarkKind::Menu, 11), Err(SpanError::AlreadyOpen));
    let open: Vec<_> = marks.marks().collect();
    assert_eq!(open.len(), 1);
    assert!(open[0].span.is_open() && open[0].kind == MarkKind::Loading);
    assert_eq!(marks.end(10), Err(SpanError::EndBeforeStart));
    marks.end(20).unwrap();
    assert_eq!(marks.end(30), Err(SpanError::NotOpen));
    marks.mark(MarkKind::Brb, span(40, 50));
    marks.mark(MarkKind::Menu, span(5, 8));
    let kept: Vec<_> = marks.marks().map(|mark| mark.span).collect();
    // The mark at 5 was the oldest once sorted: it left first.
    assert_eq!(kept, vec![span(10, 20), span(40, 50)]);
    marks.forget_before(20);
    let kept: Vec<_> = marks.marks().map(|mark| mark.kind).collect();
    assert_eq!(kept, vec![MarkKind::Brb]);
}

#[test]
fn the_ledger_keeps_what_was_sent_without_a_break() {
    let mut ledger = BroadcastLedger::default();
    for capture in (0..=10).map(|at| at * SECOND) {
        ledger.sent(capture);
    }
    ledger.splice();
    // An Instant Skip: 10 to 30 s were never sent.
    for capture in (30..=40).map(|at| at * SECOND) {
        ledger.sent(capture);
    }
    assert!(ledger.covers(span(0, 10 * SECOND)));
    assert!(ledger.covers(span(30 * SECOND, 40 * SECOND)));
    assert!(!ledger.covers(span(9 * SECOND, 31 * SECOND)));
    assert!(!ledger.covers(span(20 * SECOND, 21 * SECOND)));
    assert!(!ledger.covers(span(39 * SECOND, 41 * SECOND)));
    ledger.forget_before(10 * SECOND + 1);
    assert_eq!(ledger.spans().count(), 1);
    // A splice with nothing sent since changes nothing.
    ledger.splice();
    ledger.splice();
    assert_eq!(ledger.spans().count(), 1);
}

#[test]
fn a_full_ledger_forgets_its_oldest_span() {
    let mut ledger = BroadcastLedger::new(2);
    for start in [0, 100, 200] {
        ledger.sent(start);
        ledger.sent(start + 50);
        ledger.splice();
    }
    assert!(!ledger.covers(span(0, 50)));
    assert!(ledger.covers(span(100, 150)) && ledger.covers(span(200, 250)));
}

fn flashback(start: u64, end: u64) -> Flashback<u32> {
    let key = |position: u64| Keyframe {
        position,
        epoch: 1,
        capture_ns: i64::try_from(position).unwrap() * SECOND,
    };
    Flashback {
        start: key(start),
        end: key(end),
        gops: 1,
        marker: ReplayMarker::NotDrawn,
    }
}

fn keys(positions: &[u64]) -> Vec<Keyframe<u32>> {
    positions
        .iter()
        .map(|&position| Keyframe {
            position,
            epoch: 1,
            capture_ns: i64::try_from(position).unwrap() * SECOND,
        })
        .collect()
}

#[test]
fn the_history_counts_each_gop_of_a_flashback() {
    let index = keys(&[0, 2, 4, 6, 8]);
    let mut history = ReplayHistory::default();
    history.played(&flashback(2, 6), &index);
    history.played(&flashback(4, 8), &index);
    assert_eq!(
        [0, 2, 4, 6, 8].map(|position| history.plays(position)),
        [0, 1, 2, 1, 0]
    );
    history.forget_before(4);
    assert_eq!(history.plays(2), 0);
    assert_eq!(history.plays(4), 2);
}

#[test]
fn a_full_history_counts_a_dropped_gop_as_played_to_the_limit() {
    let index = keys(&[0, 2, 4, 6, 8]);
    let mut history = ReplayHistory::new(2);
    history.played(&flashback(0, 4), &index);
    history.played(&flashback(4, 6), &index);
    assert_eq!(history.plays(0), u8::MAX);
    assert_eq!(history.plays(2), 1);
    assert_eq!(history.plays(4), 1);
    // Counting it again does not bring it back.
    history.played(&flashback(0, 2), &index);
    assert_eq!(history.plays(0), u8::MAX);
}
