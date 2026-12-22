# ADR-0177: Remuxing Matroska and WebM recordings, and the remux at exit

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.5j and 8.7. Code:
  `crates/muxing/src/matroska_scan.rs` (`scan_matroska_reader`),
  `crates/muxing/src/remux_matroska.rs` (`plan_matroska_remux`),
  `crates/muxing/src/remux_file.rs` (`FileRemuxer`),
  `apps/desktop/src/recording/auto_remux.rs` (`RemuxJobs`),
  `apps/desktop/src/recording/plan.rs` (`refuse_by_name`,
  `check_codecs`). Extends ADR-0122 (remux to classic MP4) for the
  containers of ADR-0123 (recording container choice); reads what the
  Matroska writer of ADR-0070 and ADR-0098 writes.

## Context

ADR-0122's `FileRemuxer` read fragmented MP4 only. Since ADR-0123 a
recording can also be Matroska or WebM, and the automatic remux silently
did nothing for those. The remux thread also had no owner: a remux still
copying at exit was cut off with the process, and its placeholder and
`.partial` file stayed next to the recording. Finally, the program
recorder checked only the picture's codec against the container before it
started, so a container that refused the sound failed later, after the
pipeline had started, with the generic "The settings are not valid."

Matroska differs from MP4 in timing. It keeps presentation times only,
in ticks of its `TimestampScale` (milliseconds in Open Record's files).
It has no decoding times, and audio priming is a `CodecDelay` in
nanoseconds rather than an edit list.

## Decision

1. **The format is read from the first bytes.** A file that starts with
   the EBML magic `1A 45 DF A3` is planned as Matroska or WebM. Anything
   else is planned as fragmented MP4. The extension is not consulted.
2. **The file is never loaded whole.** `scan_matroska_reader` reads the
   header elements (`EBML`, `Info`, `Tracks`) whole, under a 256 MiB
   limit. Of each cluster it reads only the element headers, the
   `Timestamp` and the first 11 bytes of each block (track number, time
   offset, flags), whether the cluster's size is known or not. Block
   payloads are kept as file ranges and never read, and `Cues`, `Tags`
   and other elements are skipped. A test counts the bytes read: under
   8 KiB for a 4 MB file of 60 pictures, with sizes filled in and with
   sizes left unknown. The in-memory `scan_matroska` is unchanged, and
   both find the same tracks and blocks (tested).
3. **One plan for both sources.** Each Matroska track becomes the
   `TrackConfig` the MP4 writers take: the `CodecPrivate` is the `avcC`,
   `hvcC` or `av1C` record, or the AAC `AudioSpecificConfig`. The video
   size and colour are read from the track entry. The sample descriptions
   come from the fragmented MP4 writer's init segment, so a remuxed MKV
   describes its tracks as a remuxed fMP4 does. The result is ADR-0122's
   `Defragmented` plan: `moov` first, exact length, one chunk per block,
   and payloads copied as they are. The naming, `.partial` file, rename,
   free-space check and `Changed` check are ADR-0122's.
4. **Classic MP4 holds what the codec matrix lets it hold.** That is AV1,
   H.264, HEVC and AAC. A recording with VP8, VP9, Opus, FLAC or PCM is
   refused as "This recording's format cannot be converted." HE-AAC is
   refused too, because its frames last twice as long at the rate
   Matroska gives. A file cut short is refused as not complete. No
   `RemuxError` variant is added.
5. **Timing.**
   - **Video.** Times are snapped to whole frames of the track's
     `DefaultDuration` when every block lies within half a tick of one,
     which gives back the encoder's exact times. Otherwise they are kept
     to the tick, at a 90 kHz timescale. Decoding times are the
     presentation times in order. With B-frames they are moved earlier by
     the largest reorder, and an edit starts the presentation at the
     first picture. The last picture lasts the `DefaultDuration`.
   - **Audio.** Each AAC sample lasts one frame (1024, or 960 when the
     config says so) from the first block's time. The `CodecDelay` is the
     priming the edit skips, as in the MP4 writers.
   - **Gaps.** A block more than one tick from its expected place leaves
     time out, which a classic MP4 cannot express without edits. It is
     refused as a gap, as a fragmented recording with a gap is.
   - **Precision.** Tests remux the same packets written as fMP4 and as
     MKV or WebM. Every sample is presented within 1 ms of the fMP4
     remux, with the same bytes, sync flags and video sample entry.
6. **The automatic remux is cancelled at exit.** `RemuxJobs` lists each
   running remux with its canceller. `cancel_on_exit(wait)` starts no
   remux after it is called, cancels the running ones, and waits up to
   `wait` for their threads. The remuxer removes its placeholder and
   `.partial` file on a cancellation before its thread ends, so the wait
   is what keeps the folder clean. A remux that does not end in time is
   logged, and its files may stay.
7. **Sound codecs are refused by name up front.** `refuse_by_name`
   checks the picture and every sound track against the chosen container
   before anything starts, video first. It gives ADR-0123's sentence,
   such as "WebM cannot hold AAC sound."

## Consequences

- An MKV or WebM recording with AV1, H.264 or HEVC video and AAC sound
  is remuxed after its stop when the automatic remux is on, and from the
  library.
- A remuxed MKV can be up to half a millisecond off the encoder's times
  where the video is not at a constant frame rate. Constant-rate video
  gets its exact times back.
- One chunk per sample makes the `stco` table 4 bytes per sample, about
  1 MB for an hour of 30 fps video with one AAC track.

## Not verified

- ffprobe 9.1 (Windows) reads a remuxed MKV with the same streams and
  packet counts as the remuxed fMP4 of the same packets, durations
  within 1 ms, and its MP4 demuxer reports nothing. The samples are
  synthetic, so nothing was decoded. No real recording was remuxed, and
  no player or editor opened the result.
- The app makes the exit call (`apps/desktop/src/lifecycle.rs`) and
  checks the sound up front (`ProgramSide::audio_codecs`, from the
  routing's recorded tracks); neither was run in the app's window.
- A real recording of several gigabytes has not been remuxed. The plan
  reads two small pieces per block (about 550,000 reads for an hour of
  30 fps video with one AAC track). Its time was not measured, and the
  plan does not look at the cancellation, so an exit during a plan waits
  for it or gives up at its limit.
- The audio gap check measures each block from the first one. It was
  tested with exact synthetic times only. AAC times that drift slowly
  would be refused as a gap.
- A remuxed MKV's AAC sample entry carries a bitrate of 0, because
  Matroska does not keep one. Only video sample entries are compared
  with the fMP4 remux.
