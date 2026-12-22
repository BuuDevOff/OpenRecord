# ADR-0027: Record control from the app

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-13
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 8.1a (one-source recording, ADR-0011), 8.1b
  (pause, splitting, canvas and track selection), 8.1c (this ADR), 8.6d
  (recovery at startup); ADR-0008 (Windows display capture), ADR-0011
  (recording pipeline), ADR-0012 and ADR-0013 (fragments, checkpoints and
  the journal), ADR-0015 (operating-system calls in the platform crate),
  ADR-0017 (GPU texture interop), ADR-0018 (NVENC), ADR-0025 (recovery
  scanner), ADR-0028 (program preview).
- **Supersedes / superseded by:** none

## Context

The recording pipeline records one source into a fragmented MP4 with a
durable journal (ADR-0011, ADR-0013), and the application layer has a
recorder service behind a port (`RecorderService`, `RecordingLauncher`,
`RecordingFolder`) that names files, refuses a second start and keeps the
last file and the last failure. Nothing in the app used either: the
Production tab's Record button was disabled with "Recording is not
available yet." The pipeline had only run from ignored live tests that
assemble it by hand.

Making the button record needs decisions the tests could skip: what is
recorded, which encoder, where the file goes and what it is called, what
stop means, what the user sees, and what happens when something fails.
The launcher assembles capture, conversion, encoding and muxing, which
live in different adapter crates; adapters may not depend on each other,
so the assembly belongs to the composition root (`apps/desktop`).

## Decision

**What is recorded.** The primary display, video only, at 30 fps. No
microphone, camera or system audio is opened. The display comes from
`WindowsCapturePort::enumerate`, which lists the primary display first.
The scene being shown in the program preview (ADR-0028) is not what is
recorded yet; the status line says what is ("Primary display, …") before
the first recording.

**The encoder.** The launcher probes once, on the first status read, and
every recording uses the result:

| Condition | Capture and composition | Encoder | Size |
| --- | --- | --- | --- |
| An NVIDIA adapter, an NVENC runtime that opens, and H.264 among its codecs | Direct3D 11 on that adapter (`WindowsCapturePort::with_gpu`, `D3d11Compositor`, NV12) | NVENC H.264, constant quality 23, no B-frames | 1920×1080 |
| Anything else with Windows Graphics Capture | captured frames copied to the CPU (`CpuConverter`, I420) | rav1e AV1, constant quality 40, fastest preset | 640×360 |

Both use a 2 s keyframe interval (60 frames), the low-latency tuning and
the BT.709 SDR colour of the canvas. The software path is small on
purpose: rav1e encodes 1080p60 at under 4 fps in release
(`docs/benchmarks.md`), and 640×360 at 30 fps kept up with no lost frame
in 8.1a. The setup sentence names the path ("…, H.264 (NVENC)." or
"…, AV1 (software).").

**The folder.** On Windows, `Open Record` inside the user's Videos
folder, found with the known-folder API (`SHGetKnownFolderPath`,
`FOLDERID_Videos`, through `dirs::video_dir`, already a dependency of
`openrecord-storage`). The folder is created on the first start, not
before. On macOS the same code names `~/Movies/Open Record` and on Linux
`$XDG_VIDEOS_DIR/Open Record`; neither has been run, and neither
platform has a launcher yet (below). Debug builds read
`OPENRECORD_RECORDINGS_DIR` instead, for tests and live checks that must
not write into the user's Videos folder; release builds ignore it.

**Naming and the journal.** `Open Record YYYY-MM-DD HH-MM-SS.mp4` in
local time (`GetLocalTime` on Windows, in the platform crate's FFI; the
other systems read UTC until a time-zone source is chosen). A name that is
taken becomes `… (2).mp4` up to `(99)`; the file is opened with
`create_new`, so an existing file is never overwritten. The journal is
created next to it as `<name>.mp4.orjournal` (ADR-0013), synced at every
checkpoint, and records the file's name only. If anything fails before
the recording runs, the file and journal just created are removed.

**Stop and drain.** Stop closes capture and waits up to 30 s for the
canvas, encoder and muxer to drain; the file then ends on a complete
fragment and the journal's final record is durable. If the drain takes
longer, the pipeline is cancelled: what the muxer committed stays
readable and the journal tells the recovery scanner (ADR-0025) how far.
Closing the window while recording stops the recording the same way
before the process exits (waiting up to 60 s for a start or stop in
flight).

**What the UI shows.** The Record button reads "Record", "Starting…",
"Stop · m:ss" (h:mm:ss past an hour) with a square mark, or
"Stopping…"; it is disabled while starting or stopping. Start and stop
run on the background executor. Without the pointer over a control, the
status line says what a recording captures, then "Recording to <file>",
"Saving <file>…", "Saved <file>", or why the last start or stop failed.
Only the file's name is shown, never its folder. The status is read with
the resource sample, about once a second, and only while the Production
tab is shown in a window that is not minimised (`sampling.rs`). Every
text fits the status line's 58-character budget: unit tests check the
control's texts with the longest file name the recorder can give, and
every failure as the recorder shows it.

**Failures.** Each is one sentence, kept until the next start. A failed
start reads "Could not start recording: " and the reason, so each reason
is at most 31 characters:

- no display, every name for that second taken;
- the recordings folder (`FolderProblem`): no Videos folder, an
  unreadable folder setting, a folder that is not available (an
  unplugged drive), a file with the folder's name, no permission, a
  read-only folder, a full disk, a folder that cannot be made or
  written. Such a start writes nothing anywhere, and the status area
  offers a link to the Recording page of Settings;
- a stage that fails to start (capture, canvas, encoder, muxer, threads);
- a stop that fails ("Could not stop recording: A recording thread
  failed."), or a recording that stopped with an error or did not drain
  ("The recording ended with an error; the file was kept.").

The recorder's logs carry outcomes and counts (frames captured, dropped,
repeated, encoded, bytes), never a file name, a folder or a display's
label. A frame counts as lost when capture dropped it, when it arrived
after its canvas slot, when the encoder skipped it busy, or when a canvas
slot stayed empty because the encoder was behind (the file then holds a
picture longer than one frame). A frame superseded by a newer one in the
same slot is not lost.

The software path keeps up only in optimised builds. In a debug build
rav1e falls behind even at 640×360: in the live check it wrote 15 frames
for 5 s, 113 counted lost, did not drain within 30 s and was cancelled.
The file kept its committed fragment (read back by the fragment scanner)
and was reported incomplete, which the status shows as "The recording
ended with an error; the file was kept." The NVENC path keeps up in both
builds.

**Other systems.** On macOS and Linux the launcher says "Recording is
not available on this system yet." and the Record button stays disabled
with that reason. The code compiles there (CI builds both) but no
recording path exists.

## Options considered

### What is recorded

#### Option A — The primary display (chosen)

- Pros: works with the capture, conversion and encoding paths verified
  live (8.1a, the NVENC path in `gpu_recording_live.rs`); no
  dependency on the scene compositor's output size or timing.
- Cons: not the program. A user who arranged a scene sees a different
  picture in the file.

#### Option B — The program (the active scene)

- Pros: what users expect from a recording app.
- Cons: ADR-0028 composes the scene at the preview's size for the UI; a
  program output at the canvas size, shared with the encoder without a
  copy, is a larger change (scene compositing into the encode path,
  ownership of the capture sessions by two consumers). Left to its own
  task.

### The encoder

#### Option A — NVENC when it opens, rav1e otherwise (chosen)

- Pros: full size on the hardware that has it; every Windows machine with
  capture can still record.
- Cons: two assemblies to keep working; the software file is small and
  AV1, which some players do not read.

#### Option B — rav1e only

- Pros: one path.
- Cons: 640×360 for everyone.

#### Option C — Media Foundation H.264 (AMD, Intel, software)

- Pros: H.264 everywhere on Windows.
- Cons: no Media Foundation encoder exists in the code yet; a separate
  task.

### The folder

#### Option A — The Videos known folder (chosen)

- Pros: where users and other recorders put videos; follows a moved or
  redirected Videos folder.
- Cons: none found for a default.

#### Option B — The configuration folder or the working directory

- Pros: none for users.
- Cons: hidden or arbitrary.

A folder chosen on the Recording page of Settings replaces the default
behind the same `RecordingFolder` port (`TASK.md` 8.1d): the
application's `RecordingsFolderService` takes the debug override, else
the chosen folder (kept in the preferences, format 6), else this
default, checks it at every start through the `FolderCheck` port
(made if missing, a uniquely named probe file created and deleted) and
never falls back to another folder. Logs name the rule, never the path.
After a recording, Show in folder opens the file manager with the file
selected (8.1e).

## Consequences

- The Record button records on Windows. The pipeline that ran only from
  tests now runs from the app.
- The desktop crate depends on `openrecord-gpu`, `openrecord-nvenc` and
  `futures` (Windows only); all are workspace crates or a workspace
  dependency. No third-party crate was added.
- `openrecord-platform` gains `clock::local_time`, with one unsafe call
  (`GetLocalTime`) in its own FFI module, as ADR-0015 requires.
- The live check runs from `apps/desktop` (ignored tests in
  `src/recording/live.rs`) rather than `tests/`, because the launcher
  lives in the bin-only composition root and the integration-test crate
  may not depend on it.
- Not done: pause and resume, splitting, canvas and track selection
  (8.1b), recording the program (scene compositing into the encode
  path), audio, recovery at startup (8.6d),
  a launcher for macOS and Linux, and a Media Foundation encoder.

## Compliance and license notes

No new dependency. `dirs` 6.0.0 (MIT or Apache-2.0) was already used by
`openrecord-storage`. NVENC is loaded from the NVIDIA driver at run time
as ADR-0018 describes; nothing of it is redistributed. Nothing is written
to the registry and nothing is registered system-wide.

## References

- `apps/desktop/src/recording/` (launcher, plan, live tests),
  `crates/application/src/services/recorder.rs`,
  `crates/ui/src/views/production/{controls,record,transport}.rs`.
- Known folders: `SHGetKnownFolderPath`, `FOLDERID_Videos` (Windows SDK
  documentation).
