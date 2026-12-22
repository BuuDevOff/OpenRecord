//! Tests of the leak guard (`TASK.md` 17.6a): its exact edges, its
//! commands, and seeded random runs in which an adversarial scheduler
//! offers packets around every edge while the protection changes. An
//! oracle written apart from the guard, in 128-bit arithmetic, checks
//! every verdict. The generator is a xorshift64* written here, so no
//! property-testing crate is needed and every failure names its seed.

use openrecord_domain::stream::delay::StreamDelay;

use super::guard::{
    ActiveProtection, GuardCounts, GuardError, LeakGuard, LoweringConfirmed, Origin, RefusalReason,
    SyntheticMark,
};

const SECOND: i64 = 1_000_000_000;

fn delay(seconds: u32) -> StreamDelay {
    StreamDelay::from_seconds(seconds).unwrap()
}

fn protection(boundary_ns: i64, seconds: u32) -> ActiveProtection {
    ActiveProtection::new(boundary_ns, delay(seconds)).unwrap()
}

fn captured(capture_ns: i64) -> Origin {
    Origin::Captured { capture_ns }
}

fn passes(guard: &mut LeakGuard, origin: Origin, now_ns: i64) -> bool {
    guard.clear((), origin, now_ns).is_ok()
}

#[test]
fn a_capture_leaves_exactly_when_the_delay_has_passed() {
    let mut guard = LeakGuard::protected(protection(0, 60));
    let capture = 5 * SECOND;
    assert!(passes(&mut guard, captured(capture), capture + 60 * SECOND));
    assert!(!passes(
        &mut guard,
        captured(capture),
        capture + 60 * SECOND - 1
    ));
    assert!(passes(&mut guard, captured(capture), capture + 61 * SECOND));
}

#[test]
fn content_captured_before_the_boundary_was_public_and_passes() {
    let boundary = 100 * SECOND;
    let mut guard = LeakGuard::protected(protection(boundary, 300));
    assert!(passes(&mut guard, captured(boundary - 1), boundary));
    assert!(!passes(&mut guard, captured(boundary), boundary));
    assert!(!passes(
        &mut guard,
        captured(boundary),
        boundary + 300 * SECOND - 1
    ));
    assert!(passes(
        &mut guard,
        captured(boundary),
        boundary + 300 * SECOND
    ));
}

#[test]
fn the_longest_delay_holds_to_the_nanosecond() {
    let mut guard = LeakGuard::protected(protection(0, 1200));
    assert!(!passes(&mut guard, captured(0), 1200 * SECOND - 1));
    assert!(passes(&mut guard, captured(0), 1200 * SECOND));
}

#[test]
fn a_refusal_names_the_capture_and_the_delay_and_keeps_the_packet() {
    let mut guard = LeakGuard::protected(protection(0, 30));
    let refused = guard
        .clear("frame 7", captured(SECOND), 2 * SECOND)
        .unwrap_err();
    assert_eq!(refused.packet, "frame 7");
    assert_eq!(
        refused.reason,
        RefusalReason::TooEarly {
            capture_ns: SECOND,
            delay: delay(30),
        }
    );
    assert_eq!(guard.last_refusal(), Some(refused.reason));
    assert_eq!(
        guard.counts(),
        GuardCounts {
            cleared: 0,
            refused: 1
        }
    );
    let cleared = guard.clear("frame 1", captured(-SECOND), 0).unwrap();
    assert_eq!(*cleared.get(), "frame 1");
    assert_eq!(cleared.into_inner(), "frame 1");
    assert_eq!(
        guard.counts(),
        GuardCounts {
            cleared: 1,
            refused: 1
        }
    );
}

#[test]
fn the_ends_of_the_clock_refuse_instead_of_overflowing() {
    let mut guard = LeakGuard::protected(protection(i64::MIN, 1));
    // `now - 1 s` leaves 64 bits: nothing can be proved.
    let refused = guard.clear((), captured(i64::MIN), i64::MIN).unwrap_err();
    assert_eq!(
        refused.reason,
        RefusalReason::ClockOutOfRange { now_ns: i64::MIN }
    );
    assert!(!passes(
        &mut guard,
        captured(i64::MIN),
        i64::MIN + SECOND - 1
    ));
    assert!(passes(&mut guard, captured(i64::MIN), i64::MIN + SECOND));
    // The newest possible capture never leaves: `capture + 1 s` is past
    // every clock reading.
    assert!(!passes(&mut guard, captured(i64::MAX), i64::MAX));
    assert!(passes(&mut guard, captured(i64::MAX - SECOND), i64::MAX));
}

#[test]
fn without_protection_everything_passes() {
    let mut guard = LeakGuard::unprotected();
    assert_eq!(guard.protection(), None);
    assert!(passes(&mut guard, captured(i64::MAX), i64::MIN));
}

#[test]
fn the_slate_passes_under_any_protection() {
    let mut guard = LeakGuard::protected(protection(0, 1200));
    let mark = SyntheticMark::new();
    assert!(passes(&mut guard, Origin::Synthetic(mark), 0));
    assert!(passes(&mut guard, Origin::Synthetic(mark), i64::MIN));
}

#[test]
fn a_protection_of_zero_is_refused() {
    assert_eq!(
        ActiveProtection::new(0, StreamDelay::OFF),
        Err(GuardError::ZeroDelay)
    );
}

#[test]
fn turning_protection_on_again_never_weakens_it() {
    let mut guard = LeakGuard::protected(protection(10 * SECOND, 120));
    guard.activate(protection(50 * SECOND, 60));
    assert_eq!(guard.protection(), Some(protection(10 * SECOND, 120)));
    guard.activate(protection(5 * SECOND, 300));
    assert_eq!(guard.protection(), Some(protection(5 * SECOND, 300)));
    let mut off = LeakGuard::unprotected();
    off.activate(protection(7, 15));
    assert_eq!(off.protection(), Some(protection(7, 15)));
}

#[test]
fn a_raise_applies_at_once_and_keeps_the_boundary() {
    let mut guard = LeakGuard::protected(protection(0, 60));
    let capture = 10 * SECOND;
    assert!(passes(&mut guard, captured(capture), capture + 60 * SECOND));
    guard.raise(delay(300)).unwrap();
    assert_eq!(guard.protection(), Some(protection(0, 300)));
    assert!(!passes(
        &mut guard,
        captured(capture),
        capture + 60 * SECOND
    ));
    assert!(passes(
        &mut guard,
        captured(capture),
        capture + 300 * SECOND
    ));
    guard.raise(delay(300)).unwrap();
    assert_eq!(
        guard.raise(delay(299)),
        Err(GuardError::NotARaise {
            current: delay(300),
            asked: delay(299),
        })
    );
    assert_eq!(guard.protection(), Some(protection(0, 300)));
    assert_eq!(
        LeakGuard::unprotected().raise(delay(60)),
        Err(GuardError::NotProtected)
    );
}

#[test]
fn lowering_takes_the_users_confirmation_and_zero_returns_to_live() {
    let confirmed = LoweringConfirmed::by_user();
    let mut guard = LeakGuard::protected(protection(3, 180));
    assert_eq!(
        guard.lower(delay(181), confirmed),
        Err(GuardError::NotALowering {
            current: delay(180),
            asked: delay(181),
        })
    );
    guard.lower(delay(60), confirmed).unwrap();
    assert_eq!(guard.protection(), Some(protection(3, 60)));
    guard.lower(StreamDelay::OFF, confirmed).unwrap();
    assert_eq!(guard.protection(), None);
    assert_eq!(
        guard.lower(StreamDelay::OFF, confirmed),
        Err(GuardError::NotProtected)
    );
}

/// A scheduler that releases every frame up to `early` before its time:
/// the lane sees only what the guard cleared, and no time mark newer than
/// `now - delay` reaches it.
#[test]
fn a_scheduler_that_runs_early_never_gets_a_frame_past_the_guard() {
    const FRAME: i64 = 33_333_333;
    let boundary = 2 * SECOND;
    let held = delay(45);
    let mut guard = LeakGuard::protected(ActiveProtection::new(boundary, held).unwrap());
    let mut lane: Vec<(i64, i64)> = Vec::new();
    let mut refused = 0_u32;
    for (index, early) in (0..20_000_i64).zip([0, 1, FRAME, SECOND, 45 * SECOND].iter().cycle()) {
        let mark = index * FRAME;
        let now = mark + 45 * SECOND - early;
        match guard.clear(mark, captured(mark), now) {
            Ok(cleared) => lane.push((cleared.into_inner(), now)),
            Err(_) => refused += 1,
        }
    }
    assert!(lane
        .iter()
        .all(|&(mark, now)| mark < boundary || mark + 45 * SECOND <= now));
    // Every frame on time got through (one in five), and of the early
    // ones only the 48 captured before the boundary (frames 0 to 60).
    assert_eq!(lane.len(), 4_000 + 48);
    assert_eq!(refused, 20_000 - 4_048);
}

// ------------------------------------------------------------- random runs

const SEEDS: u64 = 200;
const STEPS: usize = 3_000;

/// xorshift64* (Vigna, 2016).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    /// A value in `-spread..=spread`.
    #[allow(clippy::cast_possible_wrap)] // below 2^63
    fn around(&mut self, spread: u64) -> i64 {
        self.below(2 * spread + 1) as i64 - spread as i64
    }

    fn delay(&mut self) -> StreamDelay {
        #[allow(clippy::cast_possible_truncation)] // at most 1200
        let seconds = match self.below(4) {
            0 => 1,
            1 => 1_200,
            _ => self.below(1_200) as u32 + 1,
        };
        delay(seconds)
    }
}

/// The protection as the oracle keeps it: boundary and delay in
/// nanoseconds, in 128 bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Model {
    boundary: i128,
    delay: i128,
}

impl Model {
    fn of(protection: ActiveProtection) -> Self {
        Self {
            boundary: i128::from(protection.boundary_ns()),
            delay: i128::from(protection.delay().seconds()) * i128::from(SECOND),
        }
    }
}

/// The invariant, from the specification (§ 8.1) and nothing else.
fn may_leave(model: Option<Model>, origin: Origin, now: i64) -> bool {
    match (model, origin) {
        (None, _) | (_, Origin::Synthetic(_)) => true,
        (Some(model), Origin::Captured { capture_ns }) => {
            let capture = i128::from(capture_ns);
            capture < model.boundary || capture + model.delay <= i128::from(now)
        }
    }
}

fn run(seed: u64) -> GuardCounts {
    let mut rng = Rng::new(seed);
    let mut now: i64 = rng.around(1_000 * SECOND.unsigned_abs());
    let mut guard = LeakGuard::unprotected();
    let mut model: Option<Model> = None;
    let mut counts = GuardCounts::default();
    for step in 0..STEPS {
        match rng.below(20) {
            // The clock moves: not at all, by a tick, by a frame, by
            // seconds or minutes, or back a little (a caller's bug).
            0..=3 => {
                let by = match rng.below(6) {
                    0 => 0,
                    1 => 1,
                    2 => 16_666_667,
                    3 => rng.around(5 * SECOND.unsigned_abs()).abs(),
                    4 => rng.around(400 * SECOND.unsigned_abs()).abs(),
                    _ => -rng.around(SECOND.unsigned_abs()).abs(),
                };
                now = now.saturating_add(by);
            }
            // Protection asked, with a boundary near now.
            4 => {
                let asked = ActiveProtection::new(
                    now.saturating_add(rng.around(10 * SECOND.unsigned_abs())),
                    rng.delay(),
                )
                .unwrap();
                guard.activate(asked);
                let asked = Model::of(asked);
                model = Some(model.map_or(asked, |current| Model {
                    boundary: current.boundary.min(asked.boundary),
                    delay: current.delay.max(asked.delay),
                }));
            }
            5 => {
                let asked = rng.delay();
                let result = guard.raise(asked);
                let wanted = i128::from(asked.seconds()) * i128::from(SECOND);
                match model {
                    Some(current) if wanted >= current.delay => {
                        assert_eq!(result, Ok(()), "seed {seed} step {step}");
                        model = Some(Model {
                            delay: wanted,
                            ..current
                        });
                    }
                    _ => assert!(result.is_err(), "seed {seed} step {step}"),
                }
            }
            6 => {
                let asked = if rng.below(4) == 0 {
                    StreamDelay::OFF
                } else {
                    rng.delay()
                };
                let result = guard.lower(asked, LoweringConfirmed::by_user());
                let wanted = i128::from(asked.seconds()) * i128::from(SECOND);
                match model {
                    Some(current) if wanted <= current.delay => {
                        assert_eq!(result, Ok(()), "seed {seed} step {step}");
                        model = (wanted > 0).then_some(Model {
                            delay: wanted,
                            ..current
                        });
                    }
                    _ => assert!(result.is_err(), "seed {seed} step {step}"),
                }
            }
            // The scheduler offers a packet, aimed at an edge.
            _ => {
                let origin = offer(&mut rng, model, now);
                let expected = may_leave(model, origin, now);
                let got = guard.clear(step, origin, now);
                assert_eq!(
                    got.is_ok(),
                    expected,
                    "seed {seed} step {step}: {origin:?} at {now} under {model:?}"
                );
                if expected {
                    counts.cleared += 1;
                } else {
                    counts.refused += 1;
                }
            }
        }
        assert_eq!(
            guard.protection().map(Model::of),
            model,
            "seed {seed} step {step}"
        );
    }
    assert_eq!(guard.counts(), counts, "seed {seed}");
    counts
}

/// A packet whose capture time lies on, just before or just after an edge
/// of the protection, or anywhere in the last 20 minutes, or the slate.
fn offer(rng: &mut Rng, model: Option<Model>, now: i64) -> Origin {
    let to_i64 =
        |value: i128| i64::try_from(value).unwrap_or(if value < 0 { i64::MIN } else { i64::MAX });
    let capture = match (rng.below(6), model) {
        (0, _) => return Origin::Synthetic(SyntheticMark::new()),
        (1, Some(model)) => to_i64(model.boundary).saturating_add(rng.around(2)),
        (2 | 3, Some(model)) => to_i64(i128::from(now) - model.delay).saturating_add(rng.around(3)),
        (4, _) => now.saturating_add(rng.around(SECOND.unsigned_abs())),
        _ => now.saturating_sub(rng.around(1_300 * SECOND.unsigned_abs()).abs()),
    };
    captured(capture)
}

#[test]
fn random_runs_agree_with_the_invariant_at_every_edge() {
    let mut total = GuardCounts::default();
    for seed in 0..SEEDS {
        let counts = run(seed);
        total.cleared += counts.cleared;
        total.refused += counts.refused;
    }
    // Both verdicts are exercised often, not by chance once.
    assert!(total.cleared > 50_000, "{total:?}");
    assert!(total.refused > 50_000, "{total:?}");
}
