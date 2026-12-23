# ADR-0242: Delay ring I/O on Windows, chosen by benchmark, and the ring's folder

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 17.3b (Windows I/O chosen by benchmark) and
  17.3e (folder choice, free space, removal of a crashed ring at start);
  ADR-0089 § 3 and open question 3 (cached or unbuffered I/O), ADR-0212
  (the packet store, its writer thread and hand-off), ADR-0223 (the ring
  file), ADR-0221 (benchmark conventions), ADR-0027 (folder check),
  ADR-0063 and ADR-0084 (free space). Figures:
  [`docs/benchmarks/delay-ring-io.md`](../benchmarks/delay-ring-io.md).
- **Code:** `tests/examples/delay_ring_io/` (the benchmark);
  `crates/storage/src/delay_ring.rs` (`RingIo`, `FsDelayRing::new`,
  `clear_stale_at_start`, `ring_folders`) and
  `crates/storage/src/delay_ring/aligned.rs`;
  `crates/application/src/ports/delay_folder.rs`,
  `crates/application/src/services/delay_folder.rs`;
  `PreferencesStore::delay_folder` and preferences format 19.

## Context

ADR-0223 left the ring file on the standard library's positioned calls
through the system cache, and the choice of unbuffered or direct I/O, an
I/O thread or overlapped I/O, and a low I/O priority to a benchmark
measuring frame times and the system file cache. It also left the
folder as a preference, a free-space line in Settings and the start-up
removal of a ring a crash left to be done.

`openrecord-storage` forbids `unsafe` code and may not take a new
dependency, so only what the standard library offers safely can ship
there: `FILE_FLAG_NO_BUFFERING` through `OpenOptionsExt::custom_flags`
and threads. Overlapped I/O and the I/O priority hint need FFI.

## Decision

### 1. The benchmark

`delay_ring_io`, an example of `openrecord-tests` (which already holds
the `windows` crate and the resource monitor; two features are added),
repeats the ring's I/O pattern on a real file (whole 1 MiB blocks from
sector-aligned buffers, one positioned write per block, a cursor reading
whole blocks a fixed delay later), with an idle 60 Hz loop as the
frame-time proxy, an optional competing reader on the same disk, the
system file cache from `GetPerformanceInfo`, each trial in its own
process and in a folder it deletes. The figures are in the benchmark
document, with the machine, the load and the raw results.

### 2. Unbuffered by default on Windows

`RingIo::Unbuffered` is the default: the file is opened with
`FILE_FLAG_NO_BUFFERING`. Measured with an 8 GiB ring, the system cache
grew by about the ring's size through the cache and stayed at the
machine's noise around it; a 20-minute delay at 50 Mbit/s is a 7.5 GB
ring that would otherwise compete with a game's cached files for the
whole session. The price is slower block writes (NVMe p50 1.9 to 3.7 ms,
p99 9 to 16 ms; hard disk p50 6.6 ms, p99 38 ms) and slower reads of
older blocks, paid by the store's writer thread and the cursors, not by
the program pipeline: the hand-off of ADR-0212 never waits.

Block buffers start on a sector boundary in memory as well as in the
file: `AlignedBlock` holds one sector more than a block and starts the
block at the first boundary in it, without `unsafe`. A first zeroed
block probes the volume; when it refuses (`InvalidInput`, a sector
larger than the blocks), the file is closed and opened again through the
cache. `RingIo::Cached` stays available. `RingFile::unbuffered` and
`ActiveRing::unbuffered` say which one a ring got. Linux and macOS stay
cached until 17.3c.

### 3. No extra I/O thread, no overlapped I/O, no low priority

- The store's writer is already the ring's I/O thread, fed without
  waiting by the fan-out. A further I/O thread behind it would shorten
  the time the writer holds the store's lock (and a cursor's wait at a
  seek), not the pipeline's: measured, the writer's frame p99 fell from
  6.8 ms to 0.08 ms. It is the first change if the controller's
  measurements (17.5) show cursors waiting on block writes.
- Overlapped writes were measured after the rest (run F of the benchmark)
  and change nothing here: on the ring's first lap, the whole time a
  delay is being built, the system does the write inside the call that starts it, so
  the writer's frame p99 stayed at a blocking write's (10.9 ms against
  9.4 ms) where the I/O thread's was 1.0 ms. They also need FFI the storage
  crate forbids.
- A low I/O priority hint on the handle starved the ring behind a
  competing reader (block writes p99 0.59 to 0.81 s, the cursor ahead of
  the writer in two trials) and gave that reader nothing measurable.

### 4. The folder

The folder is a preference (`delay_folder`, preferences format 19, an
absolute path, `null` for the default). `DelayFolderService` implements
the Instant Delay page's `DelayFolderSettings`: the folder chosen, else
the default the composition root names (`delay_ring::default_folder`,
the per-user cache), with the free space on its volume, read on the
nearest folder that exists while the folder is not made yet. A folder
the user picks is checked (made, a file written and deleted) before it
is saved; choosing the default keeps no path. A running delay keeps its
file; the next activation uses the new folder. The Instant Delay page of
Settings has a section for it (`UiServices::delay_folder`): the path,
where it comes from, the free space on its drive in whole gigabytes,
Choose folder and Use default, in English and French.

At start-up, before any delay starts, the composition root calls
`FsDelayRing::clear_stale_at_start(&ring_folders(chosen))`: the chosen
folder and the default one, so a ring a crash left is removed even after
the folder was changed back to the default. Missing or unreadable
folders are skipped with a warning that names no path.

## Consequences

- The ring's memory stays independent of the delay in the system cache
  as well as in the process.
- On a slow disk at a high bitrate, the slowest block writes can outlast
  the hand-off's 2 MiB (about 80 Mbit/s on the NVMe disk measured with a
  competing reader, about 35 Mbit/s on the hard disk) and cost the
  delayed stream a gap, which the store records as such.
- A cursor further back than the RAM window reads blocks from the disk:
  p99 about 6 to 13 ms on NVMe, 88 ms on the hard disk.
- The composition root has three things to wire: `FsDelayRing::default()`
  for activation, the start-up sweep above, and a `DelayFolderService`
  for the Settings page.

## Verification

Storage tests on real files in temporary folders: unbuffered and cached
rings read back what a memory medium reads over more than 50 laps (the
unbuffered one on Windows with `FILE_FLAG_NO_BUFFERING`); a volume that
refuses the probe gets a cached ring that works and is deleted at stop,
any other refusal leaves nothing; aligned blocks stay aligned when
swapped and moved; the start-up sweep removes crashed rings in every
folder given, skips a missing one and keeps a live one; the existing
ring, store and no-allocation tests pass on the unbuffered default.
Preferences: a version 18 file reads without a folder and keeps the
rest, the folder round-trips, a relative one is refused or makes the
file corrupt; the upgrade test reads every version. Application: the
service's default, choice, refused folder, default chosen by hand, free
space read above a folder not made yet, and no cache folder. UI: the
section's state (one call at a time, which buttons can be pressed, a
refused folder said while the shown one stays), its sentences in English
and French, and the page reading the port once and going back to the
default in GPUI's test window.

Not verified: the real `RingFile` and packet store under the benchmark
(the harness repeats their I/O); frame times of the app or a game; an
idle machine (other builds shared it); overlapped I/O on a hard disk or
beside a competing reader; a low priority on
a cached handle or without competition; a volume that actually refuses
unbuffered writes (simulated through the probe); the section on a real
screen and through the real folder dialog; the composition root's
wiring; a folder changed while a ring is live
followed by a crash (the old folder is then not swept unless it is the
default).
