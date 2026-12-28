# ADR-0418: A composed picture has the time of its slot

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** ADR-0012 (frame pacing), ADR-0061 section 14 (the program
  canvas), ADR-0403 (late frames).
- **Code:** `crates/application/src/services/program_canvas.rs`.
- **Tests:** `program_canvas/tests.rs`.
- **Supersedes / superseded by:** none.

## Context

The program canvas composes a picture for every slot and stamped it with the
time its round began. Rounds begin late: Windows ends a wait on a channel on
its timer, every 15.6 ms unless a program asks for better, a round before may
have taken longer than its slot, and a busy computer runs threads late. Two
rounds close together then gave one slot two pictures: the pacer dropped one
and repeated the other in the next slot, though the computer had composed both.

Performance reports of 0.8.3-alpha.3 show such pairs: on an Intel HD 630 at 60
fps, about as many pictures replaced as repeated in every session (3,337 and
3,367 of 19,300 in one). At 180 fps on an RTX 3060, 88,816 of about 197,000
composed pictures were replaced. On a clock moved by a test, with a timer of
15.6 ms and rounds of 0.25 ms, 40 of 600 pictures were lost this way.

## Decision

- A picture is stamped with the time of its slot, not of its round. What it
  shows, transitions included, is still that of the time it is composed.
- A round that begins 50 ms late or more, and at least a slot late, takes the
  last slot begun: the canvas has repeated the missed ones.
- The end of the wait for a slot is slept, which Windows times precisely, as
  the preview does.

## Consequences

- A picture composed a little late still has its own slot.
- What it shows may be newer than its stamp, by how late its round began.
- `stop` may take up to 16 ms more to be seen.
- A computer that cannot compose every slot still misses some.
