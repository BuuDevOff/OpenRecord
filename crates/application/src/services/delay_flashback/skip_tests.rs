//! Smart Skip (17.7c): jumps on small indexes, and seeded random runs
//! checked against an oracle written apart from [`next_jump`]: a jump
//! never goes below the target, never over unmarked content or a kind
//! not chosen, never across another epoch, and is found whenever one
//! exists.

use std::time::Duration;

use openrecord_domain::stream::delay::StreamDelay;

use super::rng::{index, Rng, SECOND};
use super::skip::{next_jump, plan, SkipJump, SkipKinds, SkipQuery};
use super::spans::{CaptureSpan, MarkKind, MarkedSpan};
use crate::services::delay_controller::Keyframe;

fn delay(seconds: u32) -> StreamDelay {
    StreamDelay::from_seconds(seconds).unwrap()
}

/// Keyframes every 2 s from 0, all of epoch 1, positions = seconds.
fn even_index(count: i64) -> Vec<Keyframe<u32>> {
    (0..count)
        .map(|at| Keyframe {
            position: u64::try_from(at * 2).unwrap(),
            epoch: 1,
            capture_ns: at * 2 * SECOND,
        })
        .collect()
}

fn mark(kind: MarkKind, from_s: i64, to_s: i64) -> MarkedSpan {
    MarkedSpan {
        kind,
        span: CaptureSpan::new(from_s * SECOND, to_s * SECOND).unwrap(),
    }
}

fn query<'a>(
    keys: &'a [Keyframe<u32>],
    marks: &'a [MarkedSpan],
    lag_s: i64,
    target: u32,
) -> SkipQuery<'a, u32> {
    SkipQuery {
        epoch: 1,
        keyframes: keys,
        next_position: 0,
        lag_ns: lag_s * SECOND,
        target: delay(target),
        marks,
        kinds: SkipKinds::ALL,
    }
}

fn seconds(jump: SkipJump<u32>) -> (i64, i64) {
    (
        jump.leave.capture_ns / SECOND,
        jump.resume.capture_ns / SECOND,
    )
}

#[test]
fn a_marked_loading_screen_is_skipped_within_its_keyframes() {
    let keys = even_index(60);
    // Loading from 21 to 47 s: the first keyframe in it is 22 s, the last
    // 46 s.
    let marks = [mark(MarkKind::Loading, 21, 47)];
    let jump = next_jump(&query(&keys, &marks, 180, 60)).unwrap();
    assert_eq!(seconds(jump), (22, 46));
    assert_eq!(jump.kind, MarkKind::Loading);
    assert_eq!(jump.removed_ns(), 24 * SECOND);
}

#[test]
fn a_jump_removes_at_most_the_excess_and_rounds_toward_older_content() {
    let keys = even_index(60);
    let marks = [mark(MarkKind::Brb, 10, 100)];
    // 75 s over a 60 s target: 15 s to remove, 14 s in whole GOPs.
    let jump = next_jump(&query(&keys, &marks, 75, 60)).unwrap();
    assert_eq!(seconds(jump), (10, 24));
    // At the target, or below a GOP of excess: nothing.
    assert_eq!(next_jump(&query(&keys, &marks, 60, 60)), None);
    assert_eq!(next_jump(&query(&keys, &marks, 61, 60)), None);
    assert_eq!(next_jump(&query(&keys, &marks, 30, 60)), None);
}

#[test]
fn the_plan_takes_the_marks_in_the_order_the_cursor_reaches_them() {
    let keys = even_index(100);
    let marks = [
        mark(MarkKind::Menu, 100, 110),
        mark(MarkKind::Matchmaking, 20, 30),
        mark(MarkKind::Loading, 50, 54),
    ];
    let plan = plan(&query(&keys, &marks, 120, 100));
    let jumps: Vec<_> = plan.jumps.iter().map(|&jump| seconds(jump)).collect();
    // 20 s to remove: 10 at the matchmaking, 4 at the loading screen,
    // the 6 left from the menu.
    assert_eq!(jumps, vec![(20, 30), (50, 54), (100, 106)]);
    assert_eq!(plan.removed, Duration::from_secs(20));
    assert_eq!(plan.left, Duration::ZERO);
}

#[test]
fn a_kind_not_chosen_and_marks_behind_the_cursor_are_left_alone() {
    let keys = even_index(100);
    let marks = [mark(MarkKind::Menu, 10, 20), mark(MarkKind::Brb, 40, 60)];
    let mut asked = query(&keys, &marks, 200, 60);
    asked.kinds = SkipKinds::ALL.with(MarkKind::Brb, false);
    assert_eq!(seconds(next_jump(&asked).unwrap()), (10, 20));
    asked.next_position = 12;
    // Inside the menu: it leaves at the next keyframe.
    assert_eq!(seconds(next_jump(&asked).unwrap()), (12, 20));
    asked.next_position = 21;
    assert_eq!(next_jump(&asked), None);
    asked.kinds = SkipKinds::NONE;
    asked.next_position = 0;
    assert_eq!(next_jump(&asked), None);
    let plan = plan(&asked);
    assert_eq!(plan.jumps.len(), 0);
    assert_eq!(plan.left, Duration::from_secs(140));
}

#[test]
fn a_jump_never_crosses_another_epoch() {
    let mut keys = even_index(60);
    for key in &mut keys[15..] {
        key.epoch = 2; // from 30 s
    }
    let marks = [mark(MarkKind::Loading, 20, 50)];
    let jump = next_jump(&query(&keys, &marks, 300, 60)).unwrap();
    assert_eq!(seconds(jump), (20, 28));
    let mut later = query(&keys, &marks, 300, 60);
    later.epoch = 2;
    later.next_position = 30;
    assert_eq!(seconds(next_jump(&later).unwrap()), (30, 50));
}

#[test]
fn an_open_mark_runs_to_the_newest_keyframe() {
    let keys = even_index(60);
    let marks = [MarkedSpan {
        kind: MarkKind::Brb,
        span: CaptureSpan::open(100 * SECOND),
    }];
    let jump = next_jump(&query(&keys, &marks, 1000, 60)).unwrap();
    assert_eq!(seconds(jump), (100, 118));
}

#[test]
fn a_short_gop_further_in_still_gives_a_jump() {
    // Keyframes at 0, 6, 10, 11, 30 s: with 2 s to remove, nothing is
    // reachable from 6 s, but 11 s is from 10 s.
    let keys: Vec<_> = [0, 6, 10, 11, 30]
        .iter()
        .zip(0..)
        .map(|(&at, position)| Keyframe {
            position,
            epoch: 1,
            capture_ns: at * SECOND,
        })
        .collect();
    let marks = [mark(MarkKind::Menu, 5, 40)];
    let jump = next_jump(&query(&keys, &marks, 62, 60)).unwrap();
    assert_eq!(seconds(jump), (10, 11));
    // With 1.5 s to remove, 10 to 11 s still fits.
    let mut tight = query(&keys, &marks, 0, 60);
    tight.lag_ns = 61 * SECOND + SECOND / 2;
    assert_eq!(seconds(next_jump(&tight).unwrap()), (10, 11));
}

// Seeded random runs against an oracle.

const SEEDS: u64 = 400;

/// The oracle's view of the keyframes a jump may use: those from the
/// cursor on, until the first of another epoch.
fn ahead(keys: &[Keyframe<u32>], next_position: u64) -> Vec<Keyframe<u32>> {
    let mut out = Vec::new();
    for key in keys.iter().filter(|key| key.position >= next_position) {
        if key.epoch != 1 {
            break;
        }
        out.push(*key);
    }
    out
}

/// Whether some jump exists from `ahead` inside an enabled mark, and the
/// earliest keyframe it can leave at.
fn earliest_leave(
    ahead: &[Keyframe<u32>],
    marks: &[MarkedSpan],
    kinds: SkipKinds,
    excess: i128,
) -> Option<u64> {
    let mut best: Option<u64> = None;
    for mark in marks.iter().filter(|mark| kinds.has(mark.kind)) {
        for (at, leave) in ahead.iter().enumerate() {
            for resume in &ahead[at + 1..] {
                let removed = i128::from(resume.capture_ns) - i128::from(leave.capture_ns);
                if mark.span.holds(leave.capture_ns)
                    && resume.capture_ns <= mark.span.to_ns()
                    && removed > 0
                    && removed <= excess
                {
                    best = Some(best.map_or(leave.position, |best| best.min(leave.position)));
                }
            }
        }
    }
    best
}

#[test]
fn random_catch_ups_never_go_below_the_target_or_over_unmarked_content() {
    let mut jumps_total = 0;
    for seed in 0..SEEDS {
        let mut rng = Rng::new(seed);
        let count = usize::try_from(rng.between(2, 150)).unwrap();
        let start_ns = rng.between(-50 * SECOND, 50 * SECOND);
        let keys = index(&mut rng, start_ns, count);
        let first = keys[0].capture_ns;
        let last = keys[count - 1].capture_ns;
        let mut marks = Vec::new();
        for _ in 0..rng.below(8) {
            let kind = MarkKind::ALL[usize::try_from(rng.below(4)).unwrap()];
            let from = rng.between(first - SECOND, last);
            let span = if rng.chance(10) {
                CaptureSpan::open(from)
            } else {
                CaptureSpan::new(from, from + rng.between(1, 60 * SECOND)).unwrap()
            };
            marks.push(MarkedSpan { kind, span });
        }
        let mut kinds = SkipKinds::ALL;
        for kind in MarkKind::ALL {
            if rng.chance(25) {
                kinds = kinds.with(kind, false);
            }
        }
        let target = delay(u32::try_from(rng.between(0, 300)).unwrap());
        let target_ns = i64::from(target.seconds()) * SECOND;
        let lag_ns = target_ns + rng.between(-5 * SECOND, 200 * SECOND);
        let start =
            keys[usize::try_from(rng.below(u64::try_from(count).unwrap())).unwrap()].position;
        let query = SkipQuery {
            epoch: 1,
            keyframes: &keys,
            next_position: start,
            lag_ns,
            target,
            marks: &marks,
            kinds,
        };
        let plan = plan(&query);
        let mut lag = i128::from(lag_ns);
        let mut position = start;
        for jump in &plan.jumps {
            jumps_total += 1;
            let reachable = ahead(&keys, position);
            let excess = lag - i128::from(target_ns);
            // The oracle finds the same leaving point.
            assert_eq!(
                earliest_leave(&reachable, &marks, kinds, excess),
                Some(jump.leave.position),
                "seed {seed}"
            );
            assert!(reachable.contains(&jump.leave), "seed {seed}");
            assert!(reachable.contains(&jump.resume), "seed {seed}");
            assert!(jump.resume.position > jump.leave.position, "seed {seed}");
            // Only marked content of a chosen kind is jumped over.
            let skipped = CaptureSpan::new(jump.leave.capture_ns, jump.resume.capture_ns).unwrap();
            assert!(
                marks.iter().any(|mark| mark.kind == jump.kind
                    && kinds.has(mark.kind)
                    && mark.span.contains(skipped)),
                "seed {seed}: {jump:?}"
            );
            lag -= i128::from(jump.removed_ns());
            assert!(
                lag >= i128::from(target_ns),
                "seed {seed}: below the target"
            );
            position = jump.resume.position;
        }
        // When the plan ends, no jump is left.
        let reachable = ahead(&keys, position);
        let excess = lag - i128::from(target_ns);
        if excess > 0 {
            assert_eq!(
                earliest_leave(&reachable, &marks, kinds, excess),
                None,
                "seed {seed}"
            );
        }
        let removed = i128::from(lag_ns) - lag;
        assert_eq!(
            i128::try_from(plan.removed.as_nanos()).unwrap(),
            removed,
            "seed {seed}"
        );
        assert_eq!(
            i128::try_from(plan.left.as_nanos()).unwrap(),
            excess.max(0),
            "seed {seed}"
        );
    }
    assert!(jumps_total > 100, "the runs must jump often: {jumps_total}");
}
