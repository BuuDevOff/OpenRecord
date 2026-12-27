# ADR-0369: Statistics, second version

- **Status:** Proposed
- **Date:** 2026-12-27
- **Authors:** BuuDevOff
- **Related:** `TASK.md` sections 11 and 13; ADR-0219 (the consent),
  ADR-0220 (the Stats panel's figures), ADR-0367 (crash and error reports).
- **Code:** `apps/desktop/src/performance.rs` and its folder,
  `crates/application/src/ports/performance_reports.rs` and
  `usage_reports.rs`, `crates/telemetry/src/distribution.rs`, `outbox.rs`
  and `usage.rs`, `crates/platform/src/computer.rs`,
  `crates/updates/src/performance_reports.rs`,
  `crates/ui/src/views/settings/statistics_choices.rs`.
- **Supersedes / superseded by:** revises decisions 3, 4 and 8 of ADR-0368.
  The rest of it holds: a consent of its own, no identifier, no address kept.

## Context

ADR-0368 sends one short summary for each recording or stream. The owner
asked for much more: enough to see how each kind of computer runs, to catch
a version that got slower, and to choose what to optimise. The first rule of
the request is that Open Record's own speed comes first, and the second that
nothing personal is collected.

No released version ever sent the first format.

## What was there, and what was not

Every figure asked for was looked up in the code first.

| | Examples |
|---|---|
| **Counted already, now sent** | Load of the computer, of each engine of the graphics card, committed and physical memory, handles, frames repeated and late, encoder skips and overruns, time from capture to output and to preview, late audio blocks, dropped audio, queue, congestions and reconnections of each destination, scene and source counts, Instant Delay, clips, plugins |
| **Cheap to add, added** | Full statistics instead of three; bytes and keyframes made; the time between two pictures, hence the "1 % low" and the stutters; trends of memory; physical cores, power, displays, refresh rate, remote session; page faults; time to be ready to open the window; what measuring costs |
| **Two names for one thing, sent once** | Percent of one core and of all: the second, with the number of threads. "1 % low" and the 99th percentile of the frame interval. Frames asked for and made: the rate asked for is in the settings |
| **Costs too much, or needs what the app does not have** | Time on the graphics card for each stage, frozen or black pictures, memory of each buffer, time of each thread, temperatures, round trip and jitter, latency up to the viewer |

`docs/telemetry.md` lists the last group with a reason for each. Those are
not sent, not even as zero.

## Decision

1. **One public description.** `docs/telemetry.md` names every field, its
   unit, where it comes from and what reading it costs. A test fails when
   the app sends a field the page does not name.
2. **`null` is not zero.** Every field is always there. What was not
   measured is `null`, and a percentile is `null` when too few samples can
   place it.
3. **Statistics in a bounded memory.** The figures read every five seconds
   go into a histogram whose ranges grow by 4 %, so a percentile is within
   about 2 % of the sample and the memory does not grow with the session.
   Those timed for each picture keep the counters the encode loop already
   had.
4. **Three levels.** Standard sends summaries. Advanced adds the averages of
   five figures minute by minute, diagnostic every ten seconds with a reading
   each second. Diagnostic goes back to Standard after 24 hours.
5. **Written first, sent later.** A summary is written to a small file when
   the session ends, also when Open Record closes, and sent once nothing is
   recorded or streamed. No request leaves during a recording or a stream.
   At most 20 files wait, 14 days each. A failed try waits one minute, then
   twice as long each time up to six hours, more or less a random part.
6. **Counted once.** Each summary has a random number of its own, so that one
   sent twice is counted once. It is drawn for each summary: it links nothing.
7. **The usage is another question.** Starts, recordings, streams, clips and
   minutes are added up on the computer and sent once a week, under a third
   switch. A start is not a person, and nothing here can count people or tell
   whether one came back. Doing so needs an identifier that lasts, which this
   decision refuses.
8. **The user can read it.** The Privacy page shows the last summary to the
   letter. Turning a switch off deletes at once what waits, the last summary
   and the totals.
9. **An older yes does not count.** The answer is kept as `statistics-2`: the
   one given to ADR-0368's shorter list is read as no.
10. **Told at the first start.** One notification says that nothing is sent
    and where to choose. No question is asked, and nothing is on by default.

## Consequences

- Averages of percentiles are not percentiles. The website compares sessions
  with each other and says how many there are.
- More parts of the computer are known, so a rare one is easier to recognise.
  Memory stays in whole GiB, the server keeps the day only, and the website
  groups what too few sessions have.
- A yes to version 1 of the statistics has to be given again. No released
  version could take one.
- A recording shorter than five seconds may not be counted in the usage: the
  thread looks that often.
- A trend of memory can come from a heavier scene as well as from a leak.
- On Linux and macOS more fields are `null`.

## Alternatives considered

- **Send every sample:** ten times the data, and the use of a computer
  followed second by second.
- **A sum sketch library:** a histogram with growing ranges is forty lines
  and needs no dependency.
- **Send right at the exit:** the exit would wait for the network.
- **One switch for everything:** a yes to figures of the graphics card is not
  a yes to how often the app is used.
