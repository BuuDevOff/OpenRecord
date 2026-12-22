# ADR-0261: A free-space watch for each output written beside a recording

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 8.4b and the section 8 item "On low space, stop
  safely and finalize using reserve"; ADR-0084 (the disk space monitor,
  the emergency reserve and the `SpaceValve`), ADR-0063 (levels and the
  2 second reads), ADR-0121 (the replay save), ADR-0122 and ADR-0177
  (the remux, by hand and after each recording), ADR-0204 (the stem
  export).
- **Supersedes / superseded by:** none

## Context

ADR-0084 put the Record control's recordings under a disk space
monitor: a thread of its own reads free space every 2 seconds, the
256 MiB emergency reserve is held while recording and given back so
the muxer finishes the file, and a `SpaceValve` gives the reserve back
to a write that finds the volume full before a read saw it fall. Both
launchers of the app write through that valve: the program recorder
(NVENC on the program pipeline, ADR-0090) and the launcher of a
pipeline of its own (rav1e), the later parts of a split recording
included (ADR-0176).

The other files the app writes beside a recording only checked free
space before they started (their size plus the stop level, the
"headroom"): the replay save, the remux of a recording into a classic
MP4 (from the library, and on its own after each recording) and the
stem export. Another program filling the disk while one of them wrote
was not seen: the writer failed on its own, with a sentence that did
not say the disk was full (the replay said "could not be written"), and
nothing held room for it to finish.

They cannot share the Record control's monitor or valve: a full write
in a remux would give back the recording's reserve and wake its watch,
which stops the recording, the opposite of what the headroom promises.

## Decision

- **One monitor per output.** `services::recorder_space::OutputSpaceWatch`
  gives each replay save, remux and stem export a `DiskSpaceMonitor` of
  its own on the output's folder, started as the output starts and read
  every 2 seconds (`POLL_INTERVAL`) on a thread of its own, never on the
  thread that writes. The levels are read from the preferences before
  each output, as the Record control reads them before each start. An
  output has a known size, so the levels are the floors only (a rate of
  0): the time terms are for open-ended recordings. A folder whose space
  cannot be read is written without the watch, as before.
- **What a read under the stop level does depends on the output**
  (`OnLowSpace`):
  - `Finish`, the replay save. Its clip is in memory and cannot be made
    again once the buffer moves on, and its size is known. The save
    holds a reserve of its own (256 MiB) while it writes, only when the
    output, the reserve and the stop level fit in the free space, so the
    reserve never brings a running recording to its stop. A read under
    the stop level gives the reserve back and the save goes on in its
    room; a write that finds the volume full gets it back through the
    output's own `SpaceValve` and is written again once. A save that
    still finds the disk full removes its file and says so
    (`ReplaySaveError::Full`: "The disk filled up while the replay was
    saved, so it was not kept: free some space and save again.").
  - `Abandon`, the remux and the stem export. The output is a copy of a
    recording that stays as it was and can be made again, so no reserve
    is taken for it: the room left goes to the recording being written.
    Under the stop level the watch cancels the copy through the
    `CancellationToken` its writer already takes; the writer removes
    what it began (the `Remuxer` and `StemExporter` contracts: on a
    cancellation nothing new is left behind). The failure says why
    (`RemuxFailure::SpaceRanOut`, `StemFailure::SpaceRanOut`: "Free space
    fell under the stop level, so the conversion (the export) stopped and
    its unfinished copy (files) was removed; the recording is
    unchanged."), and the library shows it with its notification
    (ADR-0206) as for any failed conversion. A cancellation by the user
    stays a cancellation. A full write found by the copy's own writer
    while the watch saw the level fall is told the same way.
- **The token the writer sees** is the watch's: the thread forwards the
  user's cancellation to it, and cancels it itself under the stop level,
  so no port changes.
- **The composition root** builds one `OutputSpaceWatch` over
  `FsVolumeSpace` and `FsEmergencyReserve` with the preferences' levels
  (`media::output_space_watch`), and gives it to the replay saver
  (`ReplaySaver::with_space_watch`), the library's remux
  (`RemuxService::with_space_watch`), the stem export
  (`StemExportService::with_space_watch`) and the automatic remux after
  each recording (`recording::with_auto_remux`, which until now kept
  the default 1 GiB free whatever stop level the settings held; it now
  keeps the saved stop level free as the library's remux does). Building it reads nothing.
- **The user is told of the Record control's low-space stop outside the
  status line too.** The composition root hands the views a
  `NotificationInbox` and gives the Record control's space watch a hook
  (`SpaceWatchedRecorder::with_space_stop_hook`, through
  `recording::watch_space`) that posts `BackgroundEvent::LowSpaceStop`
  to it: the notification centre says it, and the system is told while
  the window is away (ADR-0247).

## Options considered

- **The Record control's valve for every output.** Rejected: a full
  write of a copy would give back the recording's reserve and stop the
  recording.
- **Finish a copy in a reserve too.** Rejected for now: the remuxer
  writes its own file and gives no progress, so the watch cannot tell
  whether what is left fits in the reserve; a copy that cannot finish
  would have eaten the room the recording needs. The copy can be made
  again once space is freed.
- **A rate-based level for outputs.** Rejected: a copy writes hundreds of
  MB/s for a few seconds, and a minute of that is tens of GB, which
  would stop every copy at once.

## Consequences

- Each output starts a thread for its length and, for a replay save,
  allocates a 256 MiB reserve file next to it and removes it after. Two
  reserves can be held in one folder at once (a recording's and a
  save's); `clear_stale` removes neither, as each is locked by its holder
  (tested in `openrecord-storage`, `stale_reserves_go_and_everything_else_stays`).
- A remux stopped for space leaves the recording and no copy; the user
  converts it again after freeing space.
- Every replay save, remux and stem export now starts with
  `clear_stale` in the recordings folder, as a recording does. The short
  window ADR-0084 names between a reserve's `create_new` and its lock can
  therefore be met inside one process, when a Record start and an output
  start race: the reserve just made could be removed, and its holder's
  release then finds it gone and succeeds, so the cost is a recording or
  a save that runs without its reserve.

## Verification

- `openrecord-application`: `recorder_space::outputs` tests over the
  stand-ins (a reserve held from start to end and read off the writer's
  thread, given back on a read under the stop level without a cancel, a
  full write retried once in its room, no reserve when it would reach the
  stop level, a copy cancelled under the stop level and before it writes,
  the user's cancel forwarded, unreadable space unwatched, the levels read
  before each output); `remux` and `remux::stems` tests with a slow
  writer cancelled by the watch (`SpaceRanOut`) or by the user
  (`Cancelled`).
- `openrecord-desktop`: `recording::replay` tests with a real reserve
  file (`FsEmergencyReserve`, 64 KiB) in a temporary folder: the save
  holds it while it writes and leaves none; on a volume that refuses
  writes while the reserve file exists the reserve is given back and the
  replay is whole; a volume still full says `Full` and leaves nothing. In
  `media` the app's watch reads the saved levels, and the app's stem
  export (the real exporter on a PCM Matroska file) under a watch that
  reads less than the stop level stops with `SpaceRanOut` and leaves no
  folder behind.
- `openrecord-desktop`, the gap ADR-0084 left: a split recording on the
  program (the launcher of the NVENC path, run with a rav1e test pattern,
  never NVENC) under the app's `watch_space`, its parts every 400 ms, on
  a volume that refuses writes while the reserve file exists once a
  second part is written (`program_record_tests::split_space`). The
  part's write gets the reserve back through the shared valve, the watch
  stops the recording and calls its stop hook once, no reserve is left,
  and every part reads back whole with a final journal record whose
  length is the file's.

Not verified: a real disk filling up under any of these outputs, and
whether deleting the reserve frees its blocks at once there (ADR-0084,
`TASK.md` 8.8); the automatic remux under its watch (its service is
the one tested above, built by `with_auto_remux` with no test of its
own); the notification on screen or as a Windows toast (the test calls
a counting hook through `watch_space`, not the app's
`low_space_notice`; `NotificationInbox` and its toasts are ADR-0247's
tests); the real `FileRemuxer` and stem exporter cancelled while they
write (fakes were cancelled mid-write, the real exporter before it
wrote); and a later split part on a full volume through the launcher of
a pipeline of its own (rav1e), whose test volume wraps the first file
only, though its parts go through the same valve.
