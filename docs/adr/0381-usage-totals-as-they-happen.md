# ADR-0381: Usage totals are sent as things happen

- **Status:** Proposed
- **Date:** 2026-12-27
- **Authors:** BuuDevOff
- **Related:** ADR-0369 (telemetry version 2), ADR-0377 (telemetry only after
  a yes), ADR-0380 (an alpha needs its reports).
- **Code:** `crates/telemetry/src/usage.rs`, `crates/telemetry/src/outbox.rs`,
  `crates/telemetry/src/state_files.rs`, `apps/desktop/src/performance.rs`.
- **Supersedes / superseded by:** amends points 5 and 7 of ADR-0369, for the
  usage totals only. Its summaries of recordings and streams do not change.

## Context

Usage totals left the computer once a week. During an alpha, a problem or a
drop in use was seen a week late, and nothing showed that the sending worked.
The owner asked for real time.

## Decision

1. **Sent when something was done**: a start, a recording, a stream, a clip.
   Once a minute at most, what happens meanwhile going together. Time alone is
   told once an hour. Seconds over a whole minute stay for the next time.
2. **Also during a recording or a stream.** The body is a few hundred bytes,
   sent from the thread that measures. A performance summary, up to 64 KiB,
   still waits for the end.
3. **One waits at a time.** While a report is not received the totals go on
   adding up, so that a computer without a connection does not fill the 20
   places that performance summaries need.
4. **The same content.** No field is added, and still no identifier.
5. **An older yes does not count.** The answer is kept as `usage-2`; `usage`,
   the yes to one report a week, is read as no and the question is asked again.
   What was counted under it is deleted.

## Consequences

- The server receives a report near the moment something was done. It keeps
  totals of the day and of the hour, not reports, and no address.
- A reading of the performance figures can come late while a report is sent. It
  is counted in `samples_missed`.

## Alternatives considered

- **Once a day:** simpler, and still a day late. Refused by the owner.
- **A connection kept open:** tells the server who is there at each moment.

## Verification

- Tests of the totals: nothing before a minute, nothing without something done,
  time alone after an hour, no second lost.
- A test of the thread: totals leave during a recording, a summary does not.
- A test of the consent: the older yes is asked again.
