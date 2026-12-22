# ADR-0084: Disk space monitor and the emergency reserve file

- **Status:** accepted (2026-12-22, by the owner)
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

- The app builds a `DiskSpaceMonitor` with `FsVolumeSpace` and
  `FsEmergencyReserve` around the Record control's recorder, polls it
  off the mux thread and stops on `StopWithReserve` (see "Wiring in the
  app" below). The levels are in the preferences since; the reserve
  size is not (see "Levels in the preferences" below).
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

## A full write before a read sees it (2026-12-22, `TASK.md` 8.5)

Another program can fill the disk faster than the 2 second reads, and
the muxer's next write then fails on a full volume while the reserve is
still held: the mux loop failed, the file was left without its last
fragment and index, and the reserve stayed held until the next stop.

`services::recorder_space::SpaceValve` closes that gap without a change
to the mux loop or to any port. The composition root gives one valve to
the launcher and the same to the recorder
(`SpaceWatchedRecorder::with_valve`). The launcher passes each
`RecordingOutput` it creates through `SpaceValve::back`, which wraps the
container's sink and the journal. A write, flush or rewrite that fails
with `StorageFull` or `QuotaExceeded` asks the monitor to give the
reserve back (`DiskSpaceMonitor::give_back`, the session keeps
running), is written again once, and wakes the watch thread, which
stops the recording as on `StopWithReserve`: the muxer finishes its last
fragment and its index in the reserve's room, the status says why it
stopped, and the user's stop gets the file. A failed `write` wrote
nothing (`std::io::Write`), so writing the same bytes again is safe.
Syncs are never retried: a failed sync may have lost what it pushed.

When no reserve is held (none taken, already given back, or it could not
be removed) or the second write fails too, the error reaches the muxer
as before: the recording ends on its own, its bytes stay as written, and
the recovery copies the complete fragments to a new file (ADR-0025);
nothing is truncated. A journal record is retried whole. The retried
record carries no checksum for the fragments the first try had already
read back, which the scan accepts; if the failed write had written part
of the record, the journal would read only up to that part, so the scan
would report the finished file as whole rather than clean, and still
never change it.

Verified by `recorder_space` and `disk_space_monitor` unit tests over
the stand-ins (the reserve given back once and the write done once, no
reserve and a second full write, the journal, the watch stopping the
recording and the next start holding a new reserve), and by
`tests/tests/low_space_reserve.rs`: the Record control's recorder over a
launcher that writes rav1e AV1 through the real mux loop and muxer, in
fragmented MP4 and Matroska, into a temporary folder that holds a
reserve file. Free space read under the stop level mid-recording, and a
volume that refuses writes while the reserve file exists, both leave no
reserve file when the pipeline is asked to stop, a muxer that finished,
a journal with its final record, a recovery scan that finds the file
clean and, for MP4, every sample read back. A journal (the recovery's
`JournalWriter`) whose record is refused on a full disk is written again
in the reserve and the file still scans clean. Without the valve the
full write ends the recording and the scan finds its complete fragments.

In the app, the composition root makes one valve and gives it to the
space watch and to both launchers: the program recorder
(`ProgramRecorder::with_valve`, NVENC on the program pipeline) and the
launcher of the pipeline of its own (`AvLauncher::with_valve`, rav1e).
Each passes every recording's file and journal through it, the later
parts of a split recording included (ADR-0176). The desktop tests
`a_full_volume_on_the_program_gives_the_reserve_back_and_the_watch_stops_it`
and `a_full_volume_gives_the_reserve_back_and_the_watch_stops_the_recording`
record the test pattern through each of them under the app's own
`watch_space`, on a volume that refuses writes while a reserve file
exists: the watch stops the recording with the full-disk reason, no
reserve is left and the file reads back whole with a final journal
record.

Not verified: a real volume filling up (the test's volume refuses
writes on a flag and writes nothing when it does, so a journal record
cut by a partial write is not tested), whether deleting the reserve
frees its blocks at once there, the later parts of a split recording
of rav1e's launcher on a full volume (they are written through the
valve; on the program, `program_record_tests::split_space` fills the
volume while a later part is written), and the launcher the app builds,
which opens the GPU at its first start: the tests build the two
launchers with a test pattern instead.
