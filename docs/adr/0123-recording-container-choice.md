# ADR-0123: Recording container choice

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.5j. Type in
  `crates/application/src/ports/recorder/container.rs`
  (`RecordingContainer`, `NotCrashSafe`); port additions in
  `crates/application/src/ports/recorder.rs`
  (`RecordingFolder::recording_container`,
  `RecordingLauncher::launch_in`, `ONLY_FRAGMENTED_MP4`); the choice in
  `crates/application/src/services/recordings_folder.rs`; the naming in
  `crates/application/src/services/recorder.rs`; the launcher in
  `apps/desktop/src/recording/launch.rs` and its sentences in
  `apps/desktop/src/recording/plan.rs`. Builds on ADR-0013 (crash
  safety), ADR-0027 (the recorder), ADR-0070 (the writers and the
  codec/container matrix) and ADR-0073 (Matroska recovery).
- **Supersedes / superseded by:** none.
- **Amended by:** ADR-0149 (settles decision 5: the choice is kept in
  the preferences).

## Context

The muxer writes fragmented MP4, classic MP4, MOV, Matroska and WebM
(ADR-0070), and recovery repairs fragmented MP4, Matroska and WebM
recordings (ADR-0073). Every recording was still written in fragmented
MP4: the plan hard-coded `Container::FMp4`, the recorder named every file
`.mp4` and the launcher wrote `fmp4` into every journal header.

Forces:

- A recording must keep what it wrote before a crash (ADR-0013). Classic
  MP4 and MOV write their index (`moov`) only when the file is finished:
  a crash leaves nothing readable. `Recording::start` already refuses
  them.
- The file's extension, its bytes and its journal header must agree, or
  recovery and players read the file as something it is not.
- A container that does not take a codec of the recording (WebM takes
  neither H.264 nor AAC) must be refused before anything opens, and by
  name, not by recording without the sound.
- `PreferencesStore` and `RecordingsFolderSettings` are used by the UI
  and frozen for this change; the preferences have no field for a
  container.

## Decision

1. **A recording container is one of three.** `RecordingContainer` holds
   fragmented MP4 (the default, `.mp4`), Matroska (`.mkv`) and WebM
   (`.webm`): exactly the containers that survive a crash. Converting a
   `Container` into it refuses classic MP4 and MOV with `NotCrashSafe`,
   whose sentence is the one `Recording::start` gives: such a file is
   unreadable until it is finished, so a crash would lose all of it.
   `RecordingContainer::check` answers from the ADR-0070 matrix whether
   the container takes a video codec and a set of audio codecs, the
   video first.
2. **The recordings folder chooses it.** `RecordingFolder` gains
   `recording_container`, fragmented MP4 by default.
   `RecordingsFolderService` keeps the choice for the session
   (`choose_recording_container`, and `choose_container`, which refuses
   classic MP4 and MOV by name and leaves the choice as it was). It is
   asked once per start, like the file name pattern.
3. **The recorder names the file after it and asks the launcher for it.**
   `RecorderService` takes the extension from the chosen container and
   calls `RecordingLauncher::launch_in(path, container)`. Its default
   launches fragmented MP4 through `launch` and refuses the others with
   `ONLY_FRAGMENTED_MP4` ("This encoder records MP4 only."), so a
   launcher that writes fragmented MP4 only can never write it under a
   `.mkv` or `.webm` name. Wrappers forward `launch_in` (the tracked
   launcher of the startup recovery does).
4. **The launcher writes what it was asked.** `AvLauncher::launch_in`
   opens the video side, checks the container against the picture's
   codec and the codec of every planned audio track, then creates the
   file and its journal, whose header names the container
   (`journal_container`), and sets the plan's container. A refusal is a
   launch failure with a short sentence naming both, such as
   `WebM cannot hold AAC sound.`; nothing is created, and the launcher
   does not retry without the sound, since the user chose a container
   the sound does not fit. The full reason, with what to use instead, is
   logged. `create_output`, which the program recorder still calls,
   refuses a path that does not end in `.mp4`.
5. **The choice lives in memory until the preferences can keep it.** The
   proposal for the frozen port is two methods on `PreferencesStore`,
   `recording_container(&self) -> Result<Option<RecordingContainer>,
   ApplicationError>` and `save_recording_container(&self,
   Option<RecordingContainer>) -> Result<(), ApplicationError>`, read by
   `RecordingsFolderService` at each start like the file name pattern.

## Consequences

- With the composition root unchanged, recordings stay fragmented MP4:
  the default choice is the same, and the names are the ones recordings
  always had.
- The launcher refuses a name whose extension is not its container's
  ("The name has another file type."), so `launch`, which means
  fragmented MP4, never writes under another name either.
- The program recorder (`apps/desktop/src/recording/program_record.rs`)
  has its own `launch_in` (2026-12-22): rav1e recordings go to the app's
  own launcher with `self.own.launch_in(path, container)`; on the
  program path the container is checked against the program's video
  codec before any file or pipeline opens (H.264 with NVENC, so WebM is
  refused by name), the file is created with its journal header naming
  the container, and the recording starts with `RecordingTarget {
  container: container.container(), .. }`. The outputs check the sound's
  tracks again once the pipeline runs; a refusal there reads as the
  generic plan sentence. Tests on a paced rav1e program record and read
  back all three containers (`program_record_tests.rs`).
- Nothing in the app calls `choose_recording_container` yet: the
  composition root and the Recording page have no control for it.
- WebM with sound is refused on this build: the only audio encoder of
  the app is AAC, which WebM does not take, and there is no Opus
  encoder yet. WebM records the picture alone with rav1e AV1; with NVENC
  H.264 it is refused.
- A choice is lost when the app closes until the preferences port has
  the two methods above, and the UI offers no control for it yet.

## Alternatives considered

- **Derive the container from the file name in the launcher.** Simple,
  but a launcher that does not look (the program recorder) would write
  fragmented MP4 into `.mkv`. Asking for the container explicitly and
  refusing by default cannot go wrong that way.
- **Record without the sound when the container refuses its codec,** as
  a failed audio encoder does. Rejected: the user would lose the sound
  for a format choice without being asked; a named refusal says what to
  change.
- **Allow classic MP4 and MOV and remux at the end.** Out of scope: a
  crash would still leave nothing, and the remux is a separate output
  (an export), not a recording.
