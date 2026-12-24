# ADR-0356: The performance panel says which memory and which engine

- **Status:** Proposed
- **Date:** 2026-12-24
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 13; ADR-0015 (resource monitoring).
- **Code:** `crates/application/src/ports/resources.rs`,
  `crates/platform/src/resources/`,
  `crates/ui/src/views/production/readout.rs`.
- **Tests:** the unit tests of `gpu_engines.rs` and `readout.rs`.
- **Supersedes / superseded by:** adds to ADR-0015, whose counters stay.

## Context

The panel showed one memory figure, what the process has reserved, and one
GPU figure, its busiest engine, without saying so. On a computer that was
recording it read 1.1 GiB and 24 %. The process held about 541 MiB of
physical memory, and the busy engine was the video encoder: drawing took
3 % of the 3D engine.

## Decision

1. The panel shows two lines: **Memory in use**, the physical memory the
   process holds (its working set, `VmRSS` on Linux), and **Memory
   reserved**, the figure of ADR-0015.
2. The GPU line names the engine: drawing, copies, video encoder or video
   decoder. It says "busiest engine" when the system does not tell, and
   for the whole computer.
3. The bar at the bottom keeps the reserved figure, which is the one that
   shows a leak.

## Options considered

- **Only the physical memory.** The smaller figure, but memory that is
  reserved and paged out would no longer show.
- **The sum of the engines.** They work side by side: a sum passes 100 %.

## Consequences

- Nothing uses less memory because of this. It says what the figures are.
- The working set counts pages shared with other processes, and Windows
  can shrink it at any time.

## Not done

- macOS reports no physical memory figure: the line shows a dash.
- The load of an engine is a share of its time at its present clock. The
  panel does not say that a card saving power looks busier.
