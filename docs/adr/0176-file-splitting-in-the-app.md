# ADR-0176: File splitting on the program pipeline, its names and its setting

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 8.1f; builds on
  [ADR-0083](0083-splitting-a-recording-into-consecutive-files.md) (the
  split core), [ADR-0082](0082-recording-file-names-from-a-pattern.md)
  (file names),
  [ADR-0090](0090-record-and-go-live-on-one-encoder.md) and
  [ADR-0072](0072-go-live-on-the-program-shared-with-the-recording.md)
  (the program pipeline),
  ADR-0013 and ADR-0051 (journals and syncs), ADR-0100 (timestamp guard),
  ADR-0149 (the Output section of the Recording page).
- **Code:** `crates/application/src/services/program_output.rs`
  (`ProgramOutputs::start_split_recording`, `RecordingSplit`,
  `ProgramRecordingReport::split`),
  `crates/application/src/services/recording/split.rs` and
  `split/parts.rs`, `split/writer.rs` (`PartFiles`, `SplitWriter`),
  `crates/domain/src/naming.rs` (`part_file_name`),
  `crates/application/src/ports/preferences.rs` (`FileSplitting`),
  `crates/application/src/ports/recorder.rs`
  (`RecordingFolder::split_limits`, `RecordingLauncher::splits`,
  `RecordingLauncher::launch_split`),
  `crates/storage/src/preferences.rs` (format 14),
  `crates/ui/src/views/settings/recording/split.rs`.
- **Supersedes / superseded by:** none.

## Context

ADR-0083 split a recording into consecutive files, but only through
`Recording::start_split`, the pipeline of its own that Record keeps for
rav1e. Record runs on the program pipeline with NVENC (ADR-0090), whose
encoder is shared with Go Live, and nothing named the later files, kept
a setting or offered it in Settings. ADR-0083 was also tested over fake
muxers only.

## Decision

1. **A split entry on the program pipeline.**
   `ProgramOutputs::start_split_recording(target, RecordingSplit)` runs
   the split mux loop of ADR-0083 in place of the recording's mux loop,
   behind the same timestamp guard (ADR-0100), which the split loop now
   applies on both pipelines. `start_recording` and `RecordingTarget`
   keep their shape; the stop report gains `split`, every file closed.

2. **Keyframes through the shared request.** The encoder cannot be
   wrapped, since the stream uses it too. The mux thread raises the
   keyframe flag every output already raises: as soon as a file reaches
   the size limit, and at the first frame that reaches the duration
   limit. The file then ends at the keyframe after the request: a
   duration split lands a few frames after the limit, the frames in
   flight in the encoder (one with the fakes). While live, the stream
   gets that keyframe too: one more keyframe per file. When the next
   file cannot be opened, nothing more is asked: the retry waits for the
   encoder's own next keyframe, rather than asking for one at every frame
   of a stream.

3. **Names after the first file.** The first file keeps the name the
   pattern gives, so a recording that is not split is named as before.
   Part `n` (2, 3, ...) is `<first stem> part 00n.<ext>`, three digits at
   least so parts sort in order, then ` (2)` up to ` (99)` when that name
   is taken (`naming::part_file_name`). `PartFiles` tries those names
   through a creator the composition root gives, telling the
   `before_part` hook of `SplitRequest` of each name first (so the
   recovery tracking can list it as being written before it exists),
   and the creator refuses a taken
   name (the file or its journal) with `AlreadyExists`; nothing is ever
   overwritten, and a part with no free name fails like any open failure
   (ADR-0083: the recording goes on in the current file and asks again
   at the next keyframe). With a stem of 180 bytes, ` (9999)`,
   ` part 9999`, ` (99)`, `.recovered-99`, `.webm` and `.orjournal`, a
   name stays under 255 bytes.

4. **One journal per part.** Each part's output comes with its own
   journal from the creator, as ADR-0083 decided; the real-writer tests
   show each journal finalized with its part's length.

5. **The setting.** `FileSplitting { minutes, max_mib }` in the
   preferences, format 14 (`file_splitting`, `null` when off; 13 and
   older read as off): 1 to 1440 minutes (pauses not counted), 100 MiB
   to 1 TiB, either or both, the first reached wins. The size counts
   encoded audio and video, not container overhead, and a file runs over
   it by the frames until the keyframe. The recordings folder reads it at
   every start; a setting that cannot be read records one file.

6. **The launcher says whether it splits.** `RecordingLauncher::splits`
   (false by default) and `launch_split(path, container, SplitRequest)`
   (one file by default) are new provided methods. The recorder asks for a split recording only from a
   launcher that splits, and logs that one file is written otherwise, so
   a wrapper that does not forward them never fails a start.

7. **Settings > Recording > File splitting.** Two fields, minutes and
   MB, empty for no limit and both empty for off, checked as typed, with
   Save and Turn off, saved through the preferences port off the UI
   thread; the next recording reads them.

## Consequences

- Synthetic AV1 and AAC through the real fragmented MP4 and Matroska
  writers into real files split at the expected keyframes, every packet
  in exactly one part, durations adding up (video to the frame, audio
  within one AAC frame per boundary), ffprobe counting every packet of
  every part. The program pipeline's split is tested over its fakes.
- The setting does nothing in the app until the desktop launchers
  implement `splits` and `launch_split` and forward them through their
  wrappers (automatic conversion, recovery tracking); until then the
  recorder writes one file and logs it.
- The startup recovery scan lists the files being written; parts made
  during a recording must be listed too, through `before_part`, or a
  scan run during a recording could see a part as abandoned. Splitting
  must not be turned on in a launcher before its recovery wrapper lists
  the parts.
- The Recording page says that Record does not split yet; that sentence
  goes once the launchers split.
- The automatic conversion (ADR-0122), Show in folder and the library
  see the first file only until they learn of the parts. The automatic
  conversion learns of them since cross-section round 12: its launcher
  wrapper chains its own `before_part`, keeps each name no file had
  when it was told (a name found taken is another file's), and after a
  clean stop converts the first file, then each part the recording
  created, in order, as one job that the exit cancels; one notice for
  the recording (`recording::auto_remux::parts` tests in
  `openrecord-desktop`, over a fake remuxer and real files). Not run on
  real split recordings in the app.
- Not run with NVENC, a real stream or in the app.

## Alternatives considered

- **A `{part}` token in the pattern.** Every pattern would need it, or
  get it appended, and unsplit recordings would change names. A suffix
  after the first file's name keeps them as they were and groups parts
  next to the first.
- **Naming the first file `part 001`.** It is not known at the start
  whether a second file will come; renaming the first file after a
  split would race with its journal and with the recovery scan.
- **Wrapping the program's encoder, as `SplitKeyframes` does.** The
  encoder belongs to the pipeline and outlives a recording; the shared
  request flag already does what a wrapper would.
