# ADR-0191: Which canvases and audio tracks a recording records

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 8.1f; builds on
  [ADR-0082](0082-recording-file-names-from-a-pattern.md) (file names),
  [ADR-0176](0176-file-splitting-in-the-app.md) (launcher wrappers and
  the Recording page), ADR-0130 (the canvas set), ADR-0075 and ADR-0090
  (the program pipeline and its audio tracks), ADR-0070 (the container
  matrix), ADR-0123 and ADR-0149 (the recording container).
- **Code:** `crates/application/src/ports/recorder/selection.rs`
  (`RecordingSelection`, `RecordedCanvases`, `RecordedTracks`,
  `recorded_canvases`, `check_tracks`),
  `crates/application/src/ports/recorder.rs`
  (`RecordingLauncher::launch_selected`, `RecordingChoice`,
  `RecordingFolder::recorded_canvases`, `RecordingFolder::recorded_tracks`,
  `SceneOnAir`),
  `crates/application/src/services/recorder.rs` and `recorder/canvases.rs`,
  `crates/application/src/services/recordings_folder.rs`,
  `crates/application/src/services/program_output.rs`
  (`ProgramOutputs::start_recording_of`, `ProgramPipeline::recorded_taps`),
  `crates/domain/src/naming.rs` (`FileNameTemplate::with_canvas`),
  `crates/storage/src/preferences.rs` (format 15),
  `crates/ui/src/views/settings/recording_selection.rs`.
- **Supersedes / superseded by:** none.

## Context

Record wrote one picture, the program's, with every audio track the
routing records. `TASK.md` 8.1f asks that a recording choose which
canvas it records (PC, Mobile, or both as two files from one start) and
which audio tracks go into the file, validated against the container,
saved in the preferences, shown in Settings > Recording, and that the
`{canvas}` and `{scene}` name parts of ADR-0082 be filled in.

The program pipeline holds one canvas and one recording at a time; a
Mobile canvas has no pipeline of its own yet. Tracks of a shared
pipeline may be streamed or kept by the replay buffer while a recording
runs, so the pipeline cannot stop encoding a track the recording leaves
out.

## Decision

1. **A choice in the preferences.** `RecordingSelection` holds the
   canvases (`Pc`, `Mobile`, `Both`) and the tracks (`All`, or `Only`
   routing track identifiers, in increasing order, at most 32, none
   meaning no sound). It is `null` in `preferences.json` (format 15)
   until the user chooses, which records the first enabled PC canvas, or
   the launcher's own picture when none is, and every track: what Record
   always did.
2. **Canvases by mode, never moved.** The recordings folder looks each
   chosen mode up among the enabled canvases of the saved set (the
   standard set when none is saved). A chosen canvas that is off fails
   the start with a sentence that names Settings > Video; another canvas
   is never recorded in its place.
3. **One file per canvas, one recording.** The recorder launches each
   canvas through `RecordingLauncher::launch_selected`, PC first, each
   with its own name and attempt numbers, and drives the files as one
   recording: the first canvas's file is the one the status shows;
   pause, resume and stop reach every file, a pause one file refuses is
   undone in the others, and a file that ends on its own ends them all.
   The first canvas must start; a later one that cannot is left out and
   the recording's note says why.
4. **Names.** `{canvas}` is each file's canvas name and `{scene}` the
   scene on air at the start, from a `SceneOnAir` given with
   `RecorderService::with_scene` (the scene service implements it with
   its active scene). When several canvases are recorded and the pattern
   does not name the canvas, each name ends with ` {canvas}`, so the two
   files differ by canvas rather than by a number.
5. **Launchers refuse what they cannot record.** By default
   `launch_selected` records the PC canvas (or no canvas named) with
   every track through `launch_split` or `launch_in`, and refuses any
   other choice by name (`ONLY_PC_CANVAS`, `EVERY_TRACK_ONLY`), so no
   file ever holds a canvas or tracks that were not chosen. A wrapper of
   a launcher forwards it.
6. **Tracks are left out at the file, not at the encoder.**
   `ProgramOutputs::start_recording_of` declares and feeds only the kept
   recorded tracks, in their order; the shared pipeline still encodes
   every track for the stream and the replay buffer. A launcher with a
   pipeline of its own filters its plan instead
   (`RecordedTracks::filter_plan`), which keeps a default playback track.
7. **The container is checked against the kept tracks.** `check_tracks`
   applies the ADR-0070 matrix to the codecs of the chosen tracks, so
   the Recording page says, for example, that WebM does not take AAC
   before a start would be refused; the start checks the video codec and
   the kept tracks again.
8. **Settings > Recording** gains a Canvases and tracks section: a
   segmented PC / Mobile / Both choice, an Every track switch and, when
   it is off, a switch per track the routing records, each change saved
   at once, with the problems above said under it. Its sentences are
   English until the interface's lane moves them onto the catalog; the
   file sits outside the folder the catalog check covers until then.

## Consequences

- A choice of Mobile or Both records the PC canvas only, with a note,
  until the program-canvas lane gives `ProgramRecorder` a pipeline per
  canvas and overrides `launch_selected`; a choice of tracks is refused
  until the launchers forward and honour it. The lines for those files
  are in the round's report.
- Two canvases from one start are two independent files with their own
  journals; they start one after the other, so their first frames may
  differ by the time the second pipeline takes to open.
- A track removed from the routing stays in a saved choice until the
  next change on the page; it is simply absent from the files.

## Not verified

- No recording of two canvases has been made: no launcher in the app
  records the Mobile canvas yet.
- The section was driven in GPUI's headless test window only, never seen
  on screen.
