# ADR-0264: Classic MP4 and MOV recordings, finished in place

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.5j and 7.8b. Code:
  `crates/muxing/src/finish.rs` (`finish_in_place`, `finish_file`,
  `FinishFile`, `Finished`), `crates/muxing/src/remux.rs` (`Chunks`, the
  QuickTime track boxes), `crates/application/src/ports/recorder/container.rs`
  (`RecordingContainer::ClassicMp4`, `Mov`, `finished_as`, `journaled`,
  `choice_name`, `ending_in`), `crates/recovery/src/journal.rs`
  (`finished_in_place`), `crates/recovery/src/classify.rs`,
  `apps/desktop/src/recording/finish.rs` (`FinishingLauncher`),
  `apps/desktop/src/recording/replay.rs`. Builds on ADR-0013 (crash
  safety), ADR-0070 (the classic writer and the matrix), ADR-0122 and
  ADR-0177 (the remux to classic MP4), ADR-0123 and ADR-0149 (the
  recording container choice).
- **Supersedes / superseded by:** none. Amends ADR-0123 decision 1: a
  recording may be chosen as classic MP4 or MOV.

## Context

Editors and some players expect a classic MP4 or MOV, its sample tables
in one `moov`. The classic writer (ADR-0070) writes the `moov` when the
file is finished, so a crash leaves nothing readable, and recordings were
kept in fragmented MP4, Matroska or WebM (ADR-0123). The remux of
ADR-0122 makes a classic copy after the stop, but it copies every byte:
twice the disk space and minutes of writing for a long recording, and a
second file.

Every sample of a fragmented MP4 is already where a classic file can
point to it: a classic `moov` holds absolute chunk offsets, and an `mdat`
may hold bytes no table points to.

## Decision

1. **Two more choices.** `RecordingContainer` gains `ClassicMp4`
   (`.mp4`) and `Mov` (`.mov`). Both are written by the muxer as
   fragmented MP4 (`container()`), under a journal naming the classic
   container (`journaled()`: `mp4`, `mov`), and finished in place at their
   clean stop (`finished_as()`). The codec check applies the matrix of the
   container the recording ends in, then of the one it is written in.
   `ALL` lists the five, fragmented MP4 first (still the default); the
   preferences keep them as `classic_mp4` and `mov`; Settings > Recording
   shows `MP4`, `Classic MP4`, `MOV`, `MKV`, `WebM` (`choice_name`), while
   the status line and refusals say `MP4` for both MP4 choices
   (`short_name`). `TryFrom<Container>` still refuses classic MP4 and MOV
   as containers the muxer writes a recording in (`NotCrashSafe`).
2. **The finish, in place, without moving a sample**
   (`finish_in_place`):
   1. The classic `moov` is built from the recording's `moov` and every
      `moof`, as ADR-0122 plans it, but each chunk is a track run where
      the recording holds it (`Chunks::InPlace`). It is appended after the
      last fragment, and the file is synced.
   2. One 16-byte write puts a 64-bit `mdat` header where the old `moov`
      starts. That `mdat` runs to the new `moov`: the old `moov`, every
      `moof` and every fragment's `mdat` header become bytes no table
      points to. The file is now `ftyp`, `mdat`, `moov`.
   3. The `ftyp` is written again in its own length: `isom` with the
      fragmented brands replaced (MP4), or `qt  ` (MOV). The file is
      synced.
   Up to step 2 the file is the fragmented recording, with a `moov`
   after its fragments that players skip. A `moov` that cannot be
   written whole (a full disk) is cut away again before the error is
   returned, so the file stays the fragmented recording. A later call finishes a finish
   cut short: a `moov` after the fragments, whole or cut (or fewer bytes
   than a box header that begin it), is written again, and a file already
   classic only gets its brands written again.
3. **MOV is QuickTime's.** The finish writes what the classic writer
   writes in a MOV: `mhlr` and `dhlr` handlers with Pascal-string names,
   `nclc` colour, and the QuickTime sound description (version 1 for mono
   and stereo with a `chan` box, version 2 above), wrapping the `esds`
   the fragmented writer made.
4. **Recovery.** A recording interrupted before its finish is the
   fragmented MP4 it was: its journal (`mp4` or `mov`) reads the fragments
   back for their checksums as an `fmp4` journal does, the scan finds it
   recoverable, and the repair copies it to `<stem>.recovered.mp4` or
   `.mov`. A classic file whose journal names `mp4` or `mov` and whose
   final record counts fewer bytes than the file holds (the appended
   `moov`) is whole. A finish cut after its `moov` was appended and before
   the head was written scans as recoverable with every fragment kept.
   The recording library names a complete recording without fragments
   to describe classic MP4 rather than fragmented MP4; its duration and
   tracks, in a classic `moov` the scan does not read, stay unknown.
5. **The app.** `FinishingLauncher` wraps the app's launcher at the
   composition root, inside the automatic remux: a classic recording that
   stops cleanly is finished before the Stop returns, every part of a
   split recording too (a part only when the journal next to it names the
   same classic container and holds its final record, since a name tried
   and found taken is told too). A recording that did not stop cleanly is
   left to the recovery. A finish that fails is logged and leaves the
   recording fragmented, which players read too. The automatic remux skips
   classic recordings. A replay saved while classic MP4 or MOV is chosen
   is finished the same way, under a journal of its own that names the
   classic container, so that the library lists it. The launchers name the classic container in
   the journals of the file and of each part.

## Consequences

- A classic MP4 or MOV recording costs one `moov` more than the
  fragmented one (its sample tables, as in ADR-0122) and never a copy;
  the old `moov` and the `moof` boxes stay in the file as unused bytes.
- The Stop of a classic recording reads every `moof` once: a few
  thousand small reads for an hour. Not measured on a long recording.
- Tests: the finished tracks equal the classic writer's (sample
  descriptions, handlers, every sample's bytes, durations, offsets, sync
  flags, edits) for AV1 with two AAC tracks, H.264 with B-frames and the
  single-track writer, in MP4 and MOV; cuts at every step of a finish
  finish again into the same bytes; files it cannot finish are refused
  before anything is written. ffprobe and ffmpeg 9.1 (Windows) read
  rav1e AV1 with ffmpeg's and Media Foundation's AAC finished as MP4 and
  MOV: metadata, seeks to the latest keyframe, decodes after a seek equal
  to decodes from the start, A/V start within a frame with the priming
  not played, full decodes, `ftyp`/`mdat`/`moov`, the brand, the creation
  time, and no ffmpeg warning the classic writer's file does not get.
  Recovery tests cut MP4 and MOV recordings in a fragment, repair,
  validate and finish the copy (ffprobe counts every kept packet), scan
  finished ones clean, and pin the state of a finish cut before its head.
  The app's wrapper is tested on real files with a fake launcher, and
  on the app's own launcher: rav1e AV1 with six routed tracks in Media
  Foundation AAC from the synthetic devices, recorded as classic MP4 and
  as MOV paused and resumed, finished at the stop (`ftyp`/`mdat`/`moov`,
  the brand, a final journal record, a clean scan), then read by
  ffprobe (every picture, AAC packets on every track, a duration within
  the time recorded) and decoded by ffmpeg without an error. A MOV
  recording of that launcher cut in its last fragment is repaired,
  validated, its copy finished and decoded with every kept packet. A
  replay saved as classic MP4 or MOV through the real muxer is finished.

## Not verified

- No recording was finished through the running app: the composition
  root's wiring is compiled and the wrapper is tested around the app's
  own launcher with synthetic picture and devices, but no window was
  opened. NVENC H.264 and HEVC recordings
  were not finished (the H.264 tests use synthetic NAL units).
- QuickTime Player, VLC and editors did not open the files; only ffprobe
  and ffmpeg on Windows. Not run on the Linux CI runner.
- Files past 4 GiB (64-bit chunk offsets come from the sample table of
  ADR-0070, not exercised here), and the time of a finish on a long
  recording.
- The recovery of a repaired copy stays fragmented until something
  finishes it: the app's recovery flow does not finish copies yet, since
  a finished copy no longer matches the validation that allows the
  removal of the original.
- A finish that was cut short or failed is not tried again by the app:
  the next Stop or the recovery does not call it. The parts of a split
  recording are finished at the final Stop, not as each part closes.
- A build older than this one finds `classic_mp4` or `mov` as the stored
  recording container unknown and sets the preferences file aside.
