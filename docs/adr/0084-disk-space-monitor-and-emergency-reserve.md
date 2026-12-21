# ADR-0084: Disk space monitor and the emergency reserve file

- **Status:** Proposed
- **Date:** 2026-12-21
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 8.4 and 8.5; ADR-0063 (disk space and the
  emergency reserve, which left the fate of a reserve left by a crash to
  8.4), ADR-0025 (the 256 MiB repair margin, `fs4`), ADR-0027 (the
  recordings folder and its write-check file).
- **Supersedes / superseded by:** none

## Context

ADR-0063 fixed the free-space thresholds, the 2 second polling and a
256 MiB reserve file named `.openrecord-reserve-<pid>-<n>.tmp`, and added
`VolumeSpaceProbe` and `DiskSpaceGuard`. It left open: the shape of the
`EmergencyReserve` port, how the reserve and the guard work together,
what happens when holding the reserve would itself bring space below the
critical level, and whether a reserve left by a crash is removed on its
own or offered in the recovery report.

## Decision

- **Port.** `ports::emergency_reserve::EmergencyReserve` has
  `reserve(folder, bytes) -> Box<dyn SpaceReserve>` and
  `clear_stale(folder) -> u32`; `SpaceReserve::release` deletes the file
  and dropping it does too. Its error is its own `ReserveError`
  (`Unavailable`, `Full`, `NotWritable`), not `VolumeSpaceError`: a
  reserve can fail for want of room, a read cannot.
- **Use case.** `services::disk_space_monitor::DiskSpaceMonitor` owns one
  `DiskSpaceGuard` and the reserve of one session. `start` clears stale
  reserves, asks the guard, then takes the reserve; `poll` releases the
  reserve before it returns `StopWithReserve`; `stop` releases it.
  `status()` gives the level, the last free space read, the reserve state
  (`NotHeld`, `Held`, `NoRoom`, `Failed`, `Released`) and whether a stop
  was asked for, for the UI. It has no thread: the caller polls it from
  a background thread, as ADR-0063 says. `DiskSpaceSettings` carries the
  thresholds and the reserve size (0 holds none).
- **No reserve that would itself be critical.** If the space left after
  the reserve is below the critical level, the reserve is not taken
  (`NoRoom`) and the outputs start without it; otherwise the first poll
  would release it and stop a recording that had just begun.
- **A reserve is best effort.** A refused reserve (`Failed`) never stops
  a start; the guard still stops the outputs at the critical level.
- **Ownership by lock.** The adapter, `FsEmergencyReserve` in
  `openrecord-storage`, creates the file with `create_new`, takes an
  exclusive lock on it (`File::try_lock`) for as long as it is held, then
  allocates it with `fs4`'s `allocate` (real blocks, not a sparse file),
  or writes zeros where the file system cannot preallocate. A process
  that ends, by a crash or otherwise, loses its lock.
- **Stale reserves are removed on their own** at the next start in that
  folder, not offered in the recovery report: they never hold user data.
  `clear_stale` removes only regular files whose name is exactly
  `.openrecord-reserve-<digits>-<digits>.tmp` and that it can lock
  itself, so a reserve another running process holds stays. Nothing else
  in the folder is opened; no recording is truncated or removed.
- **Free space adapter.** `FsVolumeSpace` reads `fs4::statvfs` once for
  both numbers, after checking that the folder exists (Windows reads the
  volume's space even for a missing folder); a missing folder or drive is
  `Unavailable`.

## Options considered

- **Offer stale reserves in the recovery report.** Rejected: the user
  would be asked about a file that holds nothing of theirs.
- **Decide staleness by the pid in the name.** Rejected: pids are reused,
  and checking whether a process runs needs platform code; a lock is
  released by the system when the process ends, on every platform.
- **Take the reserve even when it makes space critical.** Rejected: it
  turns a start that was allowed into a stop two seconds later.

## Consequences

- The composition root still has to build a `DiskSpaceMonitor` per
  recording with `FsVolumeSpace` and `FsEmergencyReserve`, poll it every
  2 seconds off the mux thread, stop the outputs on `StopWithReserve`,
  show `Warn` through the notifier and show `status()` in Production.
  The levels are in the preferences since; the reserve size is not (see
  "Levels in the preferences" below).
- Between `create_new` and the lock there is a short window in which a
  concurrent `clear_stale` of another process could remove a new
  reserve; the holder's release then finds it gone and succeeds.
- Whether deleting the reserve frees space at once on copy-on-write or
  compressed volumes is still not measured (ADR-0063); 8.8 does that.

## Verification

- `openrecord-application`: `disk_space_monitor` tests over
  `InMemoryVolumeSpace` and `InMemoryEmergencyReserve`: the reserve held
  from start to stop, released before `StopWithReserve`, not taken on a
  refused start or when it would be critical, a refused or failed reserve
  reported without stopping the start, configured thresholds, failed
  reads, a second start, and a `Debug` that never prints the folder.
- `openrecord-storage`: `emergency_reserve` and `volume_space` tests in a
  temporary directory: an allocated file of the asked size until
  released or dropped; stale reserves removed while a live one, look-alike
  names, a folder of that name, a recording and its journal stay byte for
  byte; and the monitor with the real reserve file and a fake free-space
  source removes the file before it asks for the stop.

## Wiring in the app (2026-12-21, `TASK.md` 8.4b)

`services::recorder_space::SpaceWatchedRecorder` wraps the Record
control's recorder, so the recorder port does not change. Before a
start it runs `DiskSpaceMonitor::start` on the recordings folder: a
refusal is a folder problem (worded since as "Too little free space to
record…", with the Settings link), a warning is the
line under Record. While the recording runs, a thread of its own polls
every 2 seconds at the rate the file grew since the last read (50 Mb/s
assumed before it grows); `Warn` sets the line under Record,
`StopWithReserve` stops the recording through the recorder, which
finishes the file and its journal, and the next status says why it
stopped. A stop ends the thread and releases the reserve. A folder
whose space cannot be read records without the watch. The app used
the default thresholds and a 256 MiB reserve; the levels are now
saved, below.

Verified by `recorder_space` tests over the stand-ins (refused start,
reserve held to the stop, warning at the start and while recording,
stop at the critical level with the file returned to the user's own
stop, unreadable space, the measured rate) and a storage test with
`FsVolumeSpace` and `FsEmergencyReserve` on a temporary folder (a start
refused under a critical level above any disk; a real 1 MiB reserve
file held from start to stop). Not verified: a real disk filling up
under a running recording in the app.

## Levels in the preferences (2026-12-21, `TASK.md` 8.4b)

The two floors are settings: `DiskSpaceLimits { warn_below_gib,
stop_below_gib }` in the preferences port, saved as `disk_space` in
`preferences.json` format 8 (format 7 files read with no levels, so the
defaults). Whole GiB, `1 <= stop < warn <= 1024`; the defaults are 4
and 1, the floors of `SpaceThresholds::DEFAULT`. A file holding levels
outside that rule is corrupt and set aside, as for any other invalid
preference. The time terms (ten minutes and one minute of writing) and
the 256 MiB reserve stay fixed, so the level a recording stops at can
be above the typed one while the file grows fast.

`SpaceWatchedRecorder::with_thresholds` reads the levels at each start,
before it locks the monitor (a preferences write may be in progress),
so a change applies to the next recording and never to the running
one; a Start refused because a recording runs leaves its levels alone.
Levels that cannot be read give the defaults. The messages no longer
say the disk is "almost full", which a high level would make untrue:
a refused start says free space is under the stop level and points at
Settings, and a stop says free space fell under it.
