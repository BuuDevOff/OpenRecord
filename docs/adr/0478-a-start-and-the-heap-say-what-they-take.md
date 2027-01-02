# ADR-0478: A start says its times, and a build to measure with says what holds the heap

- **Status:** Proposed
- **Date:** 2027-01-01
- **Authors:** BuuDevOff
- **Related:** ADR-0015 (resource monitoring with the system's own
  counters), ADR-0430 (the memory of stored packets follows its use).
- **Code:** `crates/application/src/services/startup_trace.rs`;
  `trace_startup` and the marks of `main` in `apps/desktop/src/main.rs`;
  the marks of `run` in `crates/ui/src/app.rs`;
  `crates/telemetry/src/heap_sites.rs`; `tools/memory/`.
- **Tests:** the tests of `startup_trace.rs` and of `heap_sites.rs`.

## Context

Where a start spends its time, and what holds the memory of the process,
were not written anywhere: each measurement began with guesses. The
counters of the system give one figure for the whole process; they do not
say which step of the start is slow, nor whether the private bytes are the
program's heap, its stacks, its libraries or what the graphics driver
commits.

## Decision

1. `OPENRECORD_STARTUP_TRACE` makes a start say its times once, on the
   standard error, after its third picture: each step of `main`, the
   interface, the window and the first pictures, in milliseconds since the
   process was asked for when the variable holds that time (microseconds
   of the Unix epoch), since `main` otherwise. Unset, a mark is one load
   of an atomic.
2. A build made with `--features heap-sites` counts every block of the
   heap under the code that asked for it, and writes the list, with what
   the system says of the process heap, each time a file asks for one
   (`OPENRECORD_HEAP_SITES`). It is a build to measure with: each block is
   16 bytes larger and each allocation walks the stack. No released file
   is built with it.
3. `tools/memory/` reads a running process from outside: its committed
   regions by kind (heap, stacks by thread, libraries, mapped files, the
   rest) and what of each is in RAM (`regions.py`); it takes that reading
   at rest, while recording and after the stop, and starts the program
   with its trace (`inside.py`); it names the code of the heap-sites lists
   from the symbols (`heap_sites.py`). It launches the program through
   the harness of `tools/bench/compare`, with its gate: never beside
   another Open Record or OBS. Whether the memory grows over many
   recordings or a long one stays the `cycles` and `soak` steps of that
   harness.

## Consequences

- A slow start or a heavy heap is read, not guessed; the first readings
  are in `docs/benchmarks/obs-2027-01-01-mem/`.
- The feature adds `unsafe` to `openrecord-telemetry`, in one module that
  is compiled only with the feature.
- The marks add a line each to `main`.

## Alternatives considered

- An external profiler for the heap: it names the driver's and the
  system's frames, not the Rust call sites, and is not in the repository
  for the next measurement.
- Spans of `tracing` for the start: the log opens after the first steps,
  and the table is wanted once, in order, not among the lines of the log.
