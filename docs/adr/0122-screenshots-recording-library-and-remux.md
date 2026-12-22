# ADR-0122: Screenshots, the recording library and remuxing to classic MP4

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 8.7 (replay save, screenshot, recording library
  and optional automatic remux with free-space checks). Code:
  `crates/application/src/ports/screenshot.rs` (`ScreenshotWriter`),
  `crates/application/src/services/screenshot.rs` (`ScreenshotService`),
  `crates/storage/src/png.rs` and `crates/storage/src/screenshot.rs`
  (`FsScreenshotWriter`),
  `crates/application/src/services/recording_library.rs`
  (`RecordingLibraryService`), `crates/application/src/ports/remux.rs`
  (`Remuxer`), `crates/application/src/services/remux.rs`
  (`RemuxService`, `AutoRemux`), `crates/muxing/src/remux.rs` and
  `crates/muxing/src/remux_file.rs` (`FileRemuxer`). Builds on ADR-0025
  (recovery scanner), ADR-0063 (storage layout, library index, free-space
  thresholds) and ADR-0070 (classic MP4 writer). The replay save is
  ADR-0121's.
- **Amended by:** ADR-0177 (the remux extended to Matroska and WebM
  recordings, and the remux at exit).

## Context

Section 8.7 asks for four outputs next to recording: the replay save
(ADR-0121), a screenshot of the program, a library of the recordings
folder, and an optional remux of a finished recording, each checking
free space first. The workspace has no PNG encoder of its own and adds
no crates; recordings are fragmented MP4 (ADR-0010, ADR-0013), which some
editors read less well than a classic MP4 with its `moov` first.

## Decision

1. **Screenshots** are the program preview's latest frame
   (`ProgramPreview::latest`, BGRA), written as PNG by an in-house encoder
   in `openrecord-storage`: 8-bit RGB, or RGBA when a pixel is not
   opaque, filter type 0, a zlib stream of stored deflate blocks, CRC-32
   and Adler-32 computed in the crate. Files are about the size of the
   pixels (a 1920 x 1080 opaque frame is about 6.2 MB). They go to the
   recordings folder as `Screenshot <date> <time>.png`, then `-2` up to
   `-99`, created with `create_new`, synced, and removed again when a
   write fails.
2. **Free space**: a screenshot and a remux are refused when the file,
   at its largest for a screenshot and exactly for a remux, would leave
   less than a headroom free. The headroom defaults to the critical floor
   of ADR-0063 (1 GiB), so neither brings a running recording to its
   low-space stop; the composition root may pass the thresholds in use.
3. **The library** lists a folder through the recovery scanner
   (`RecoveryPort::scan`), which reads every recording's structure
   without decoding and never writes: container (extension, and for MP4
   whether it holds fragments), length, modification time, duration,
   tracks, codecs, and a state (complete, interrupted, unreadable, being
   recorded, newer version, repaired copy). Files the scanner does not
   take for recordings and journals without their file are left out.
   Nothing is cached: the `library.json` index of ADR-0063 is left for
   when large libraries need it.
4. **Remux** copies a finished fragmented MP4 into a classic MP4 with the
   `moov` first, without decoding. It plans first (reads the `moov` and
   every `moof`, never the samples, and gives the exact output length),
   then the use case checks free space, then the adapter writes
   `<stem>.remuxed.mp4` (then `-2` up to `-99`): the name is taken with
   an empty `create_new` file, the data written to `<name>.partial`, also
   `create_new`, synced and renamed over it; both are removed on an error
   or a cancellation. One chunk per track run; edit lists and durations
   follow the classic writer, so the same packets give the same tables
   through either path. Refused: files without fragments, cut inside a
   box, with several sample descriptions or edits, or whose fragments
   leave time out (salvaged copies, ADR-0073). Only `Container::Mp4` is a
   target.
5. **Automatic remux** is `AutoRemux`, off by default; `To(container)`
   remuxes each finished recording with the same checks. The recording
   is never changed or removed.

## Consequences

- No new dependency. The `image` crate, already in the build, is a
  dev-dependency of `openrecord-storage` to decode the screenshots in
  tests.
- Stored PNG files are large; compression can replace the stored blocks
  later without changing the port.
- A remuxed classic MP4 has no journal and no fragments: the recovery
  scanner, and so the library, does not list it.
- Not done here: the wiring in the desktop app (the Screenshot button,
  a library view, the automatic remux setting in the preferences and its
  call when a recording ends), the library index, thumbnails, remuxing
  Matroska or to MOV.

## Options considered

- **Compressed PNG through `png`/`flate2`** (already in the build through
  GPUI): smaller files, but a new direct dependency of a crate that does
  not have it, against the task's rule.
- **Remux through the classic writer** (rebuild `EncodedPacket`s and
  track configs from the `stsd`): reuses more code but needs every codec
  configuration parsed back; copying the boxes keeps the sample entries
  byte for byte.
- **`moov` at the end**, as the classic writer: simpler offsets, but the
  file cannot start playing before it has fully arrived; the length is
  known before writing, so the `moov` goes first.
