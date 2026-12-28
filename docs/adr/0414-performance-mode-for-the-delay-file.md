# ADR-0414: Performance mode, a choice of how the delay's file uses the system cache

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 17.3b, 17.3c and 18.7; ADR-0242 (unbuffered by
  default), ADR-0302 (the delay's policy), ADR-0398 (Linux and macOS), ADR-0404
  (clips on the disk).
- **Code:** `DelayPolicyPreferences::performance`, preferences format 36,
  `ring_io` in `apps/desktop/src/instant_delay.rs`, the switch in
  `crates/ui/src/views/settings/delay/storage.rs`.
- **Figures:** [`docs/benchmarks/delay-ring-io.md`](../benchmarks/delay-ring-io.md).

## Context

The file of the Instant Delay goes around the system cache (ADR-0242), and the
user could not choose. The owner asked for a performance mode that writes
straight to the disk, and for a normal mode that reads and writes through the
cache.

Measured on Windows, Linux and macOS, both ways have a price:

- around the cache, the cache stays free, and a block takes longer to write
  and to read back;
- through the cache, a block is written and read back sooner, and the cache
  grows by about the size of the file.

## Decision

- A switch, **Performance mode**, on the Instant Delay page beside where the
  delay waits. On, the file goes around the cache. Off, it goes through it.
- It is on by default, and for settings saved before it: that is what the app
  did.
- It covers the file of the delay and the clips kept on the disk, in every
  profile. It is hidden when the delay waits in memory only.
- It is read when a file is made. A file that is open keeps its way.
- A drive that refuses direct writes gets the cache, as before; the log says
  which one a file got.
- **Recordings are not concerned.** They are written through the cache in
  pieces of any size, and their headers are written again at the end, which
  direct writes do not allow without another writer in between.
- Linux and macOS keep direct writes from the store's own thread (17.3c). No
  `io_uring` and no I/O thread: the store's writer is already apart from the
  pipeline, and the slowest writes measured are far from the 2 seconds a block
  has at 4 Mbit/s.

## Consequences

- The app promises what was measured: the cache left free or quicker access. It
  does not promise a smoother stream or game: no frame time of either was
  measured.
- The choice shows on the page, not what a given drive accepted.

## Rejected

- **One switch for recordings too.** It needs a writer that gathers aligned
  blocks and patches them, and measurements first.
- **Off by default.** A delay of 20 minutes at 50 Mbit/s is a file of 7.5 GB in
  a cache that games use.
