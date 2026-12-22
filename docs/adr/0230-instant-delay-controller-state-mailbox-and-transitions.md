# ADR-0230: The Instant Delay controller: its state, its mailbox and how it changes the delay

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 17.5a to 17.5e; ADR-0089 § 6 and § 7 (proposed),
  which this ADR refines; ADR-0212 (packet store), ADR-0213 (output
  timeline), ADR-0224 (leak guard, fallback order, slate), ADR-0225
  (Instant Delay settings, large drops). Specification:
  [`docs/architecture/instant-delay.md`](../architecture/instant-delay.md)
  § 6, § 7 and § 13.
- **Code:** `crates/domain/src/stream/delay/state.rs` (state types and
  transition table), `crates/application/src/services/delay_controller.rs`
  and `crates/application/src/services/delay_controller/` (controller,
  mailbox, source and lane traits, GOP-tail catch-up, store source).

## Context

ADR-0089 describes how the delay changes while live: filler while it
builds, Instant Skip or GOP-tail catch-up while it shrinks, a one-slot
mailbox, a three-part state and a leak guard that refuses anything
captured after the protection boundary `T_a` less than the delay ago.
Building the controller showed points the ADR leaves open or gets
slightly wrong.

## Decision

1. **Sans I/O.** The controller has no clock, thread or I/O: every call
   takes the media clock's `now`, and `tick` says when to call again.
   The scheduler thread (one for all cursors) and the wiring belong to
   17.4c and the composition root. Tests use a manual clock.
2. **State types in the domain.** `OutputState`, `ProtectionState`,
   `StorageHealth` and `DelayState` live in `openrecord-domain` (spec
   § 3.7). `OutputState::allows` is the transition table; live output
   (`Disabled` while live) is reached only from `Armed`,
   `ReturningToLive` or `Stopping`, and `Failed` only from
   `ProtectedFallback` and only to `Stopping`. The table allows a few
   transitions the controller does not make yet (a lost connection or a
   fault while filler plays keeps the filler).
3. **Mailbox.** One target slot (the latest wins) and one stop slot (an
   emergency stop is never replaced). An unconfirmed large drop
   (`is_large_drop`, ADR-0225) is refused at the post and leaves both
   slots as they were; the controller checks again when it applies the
   target. A target equal to the one in force changes nothing.
4. **Protection.** A raise applies at the tick that takes it: the
   boundary is that tick's time for an activation, kept for a raise. A
   lowering applies only on the user's command, at its tick; 0 turns
   protection off. `ProtectionState` is `Requested` while the first
   build runs, `Active` once delayed content plays, stays `Active`
   during a later increase (nothing captured after the command leaves
   before the new delay), and `Violated` from a refusal of the guard
   until a stop.
5. **Hold and resume.** An activation or an increase cuts to filler at
   once, not at the next keyframe: the end of the GOP being played
   would leave before the new delay. The cursor holds at the keyframe of
   that GOP and resumes there, so at most one GOP is played again and
   nothing is lost. Resuming fixes `lag = now - c_key`, never below the
   target; packets then leave at `capture + lag`.
6. **Replay Loop narrowed by the guard.** Replayed content must pass the
   same guard: captured before `T_a`, or at least the delay ago, and
   before the hold. On an increase such as 60 s to 180 s little or none
   of the held content qualifies, so the slate plays. Once the slate
   plays, it plays until the delay is built.
7. **GOP-tail catch-up.** Dropping `p` % of each GOP (1 to 50 %, 10 % by
   default; ADR-0089 open question 6) removes delay at
   `catch_up_duration = remove × (100 − p) / p`. With no next keyframe
   stored, less than one GOP is left above the target and the decrease
   ends, which keeps the effective delay between the target and one GOP
   more.
8. **Faults.** A gap, overrun, corrupt record, failed medium or epoch
   change behind the cursor leads to `ProtectedFallback`: filler until
   the first keyframe after the fault is due at the lag kept. A refusal
   of the guard resumes at the keyframe after the refused packet. With
   no filler at all, the output goes to `Failed`, the lane is suspended,
   and only a stop leaves. A failed medium does not resume by itself.
9. **Stops.** Per destination, one controller each. "Finish" plays out
   what was captured until the command, at the lag in force, with a
   countdown; cancelling it stops at once (optionally saving the rest);
   targets are not applied while it finishes. "Save remaining" and a
   skipped span are reported as events with store positions for a clip
   writer off the streaming threads.

10. **The leak guard in front of the lane.** `GuardedLane` passes every
    protection change to the guard of ADR-0224 and every packet through
    it. The protection ends with the output: ending the lane resets the
    guard. Without that, the guard (which never weakens an activation on
    its own) would keep the last stream's longer delay and earlier
    boundary and refuse everything a new stream plays at a shorter one.

## Consequences

- The leak guard (17.6a), the timeline (17.4a), the slate (17.6c) and the
  lane sit behind one `DelayLane` trait; the store behind `DelaySource`.
  The controller tells the lane every change of the protection before it
  plays under it.
- The guarantee is checked by random sessions against a model written
  from the specification, with every packet also passing the real
  guard, over a synthetic store, and over the real store with the
  memory medium.
- Not verified: real lanes and RTMP, the ring file, the scheduler
  thread, a clip writer, several destinations on one store (17.8), and
  how viewers perceive the Replay Loop, the slate or trimmed GOPs.
- Known limits: the transition table is only asserted in debug builds;
  the store reader copies each payload (one allocation per packet); a
  destination takes two store cursors; an encoder session change behind
  the cursor plays filler until a stop; a lost connection while filler
  plays is not followed; after a return to live the output stays up to
  one GOP behind and still reads the store; the boundary is the time of
  the tick that takes the command, not of the post.

## Alternatives considered

- **Switch to filler at the next keyframe** (ADR-0089 § 6 wording):
  refused, the rest of the GOP would leave before the raised delay.
- **One state per combination of output and protection:** refused by
  ADR-0089; three parts keep the table small.
- **A queue of commands:** refused; the latest target is what the user
  wants and a queue can grow.
