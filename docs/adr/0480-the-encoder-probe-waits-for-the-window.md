# ADR-0480: The encoder probe for streams waits for the window

- **Status:** Proposed
- **Date:** 2027-01-01
- **Authors:** BuuDevOff
- **Related:** ADR-0178 (stream profiles checked against this computer's
  encoders), ADR-0391 (a start hidden in the notification area),
  ADR-0478 (a start says its times).
- **Code:** `crates/application/src/services/window_shown.rs`;
  `after_first_picture` in `crates/ui/src/app.rs`; `hand_encoders` in
  `apps/desktop/src/recording.rs`.
- **Tests:** `a_wait_ends_when_the_latch_opens`,
  `a_wait_on_a_latch_that_never_opens_ends_at_its_time`,
  `an_open_latch_holds_nobody` in `window_shown.rs`.

## Context

A start is felt until the window is there. While the interface makes its
graphics device, a thread of the program probes the video encoders for
the stream profiles: it makes a second Direct3D device on the same card
and opens the driver's encoder. Both go through the same driver. Nothing
the first picture shows needs the answer: until the probe ends, profiles
are checked against the catalog only, as ADR-0178 already says.

## Decision

1. `window_shown::WINDOW` is a latch, closed at the start, opened for good
   by the interface once the main window has drawn. A thread waits on it
   with a longest time. A start hidden in the notification area opens it
   at once, and a window that never draws holds nothing longer than that
   time.
2. The encoder probe of ADR-0178 waits on the latch, ten seconds at the
   longest, and says in the log how long it waited. Nothing else changes:
   same thread, same probe, same answer.

## Consequences

- The probe no longer shares the driver with the interface's device while
  the window is made. What that gives is measured in
  `docs/benchmarks/obs-2027-01-01-mem/`.
- A stream profile edited in the first moments of a start is checked
  against the catalog a little longer than before.
- The probe's device and the driver's encoder library are loaded after
  the window, not instead: the memory at rest is the same.

## Alternatives considered

- Probing only when a stream profile is first shown: the first opening of
  the destinations would wait or show unchecked profiles, and a Go Live
  pressed early would start with them.
- Sharing the interface's device with the probe: GPUI owns that device
  and does not lend it.
