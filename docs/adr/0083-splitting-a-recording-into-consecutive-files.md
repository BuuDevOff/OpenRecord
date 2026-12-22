# ADR-0083: Splitting a recording into consecutive files

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-21
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 8.1f (naming, splitting, canvas and track
  selection), 8.1b (pause and resume); ADR-0010 (fragmented MP4),
  ADR-0011 (recording pipeline), ADR-0013 (durability and the recovery
  journal), ADR-0022 (multitrack audio), ADR-0051 (asynchronous
  durability), ADR-0070 (classic MP4, MOV and Matroska writers).
- **Code:** `crates/application/src/services/recording.rs`
  (`Recording::start_split`, `Recording::split_log`,
  `Recording::stop_split`),
  `crates/application/src/services/recording/split.rs`
  (`SplitPlan`, `SplitLimits`, `NextRecordingFile`, the split mux loop,
  `SplitKeyframes`).
- **Supersedes / superseded by:** none.

## Context

A long recording should not end up as one file of any size: file
systems and editors cope badly with very large files, and a user may
want one file per hour. `TASK.md` 8.1f asks for a recording to move on
to a new file once a size or a duration limit is reached, with no lost
or repeated frame or audio between files, each file playable on its own,
and working with pause and resume (8.1b).

The encoder, muxing and program ports are frozen. The naming of files
(8.1f too) is built apart and must be able to plug in later. The mux
loops (ADR-0013, ADR-0051) bind one journal and one sync handle to one
writer for the life of the loop.

## Decision

1. **A separate entry point.** `Recording::start_split` takes a
   `SplitPlan`: the limits (bytes, duration, or both; the first reached
   wins), a `NextRecordingFile` port and the muxing port as an `Arc`, so
   the mux thread can open containers. `start` and `start_with_audio`
   and every public struct keep their shape. `stop_split` returns the
   usual report plus one `RecordedFile` per file.

2. **The naming is a port.** `NextRecordingFile::open(number)` returns
   the `RecordingOutput` (sink and journal) of file `number` (2, 3, ...).
   The application layer sees no path. When it fails, or the muxer
   refuses the sink, the recording goes on in the current file and asks
   again for the same number at the next keyframe; failures are counted.
   A container that refuses the split keyframe is a failure too: the
   output it was given is dropped, and whatever the port already created
   (an empty file) stays.

3. **Files change at a video keyframe.** The keyframe and every video
   packet after it, in decoding order, go to the new file. Each file is a
   complete container opened with the recording's tracks; the writers
   already take the first packet's time as their origin.

4. **Audio goes by its time.** An audio packet presented before the
   keyframe's time `K` belongs to the old file, any other to the new one.
   Since packets of different tracks reach the mux thread in any order:
   - audio that may belong to the next file is held until the video
     catches up with it or the keyframe comes: with a size limit, any
     audio presented after the newest video (the limit may be reached at
     any packet); with a duration limit, audio presented at or after the
     file's start plus the limit. At most 4096 packets are held; past
     that bound the held audio is written into the current file and the
     files may overlap a little in audio, still without loss or
     repetition;
   - the old file stays open until every audio track has delivered a
     packet presented at or after `K`, or closed, so late audio lands in
     it; then it is finished.

5. **Files after the first declare no audio priming.** The encoder
   delay is at the start of the stream only; a later file starts
   mid-stream, and its audio is presented at its own timestamps.

6. **One durability per file.** A dedicated split mux loop gives each
   file its own `Durable`: its own syncs, its own durability thread and
   its own journal, finalized when the file is finished. A cancel or a
   failure finishes every open file on a best-effort basis without
   marking it finalized, as the other mux loops do.

7. **Keyframes on demand.** The encoder is wrapped (`SplitKeyframes`) to
   ask for a keyframe at the first frame at or after the duration limit,
   counted from the start of the current file, and right after the mux
   thread saw the size limit reached. A duration split therefore lands
   on the frame; a size split overshoots by the frames in flight.

8. **The recorded timeline.** Pauses are cut before the encoder
   (8.1b), so limits count recorded time and a pause never starts a file.

## Consequences

- No packet is lost or written twice across files; a file may run past
  the size limit by the frames between the request and the keyframe,
  and by container overhead, which the limit does not count.
- The first audio packet of a later file is decoded without its
  predecessor, as in any split at a keyframe.
- A recording on the program pipeline (`TASK.md` 9.6c) is not split
  yet; nor is the setting in the app: the naming port and the Settings
  page are the next steps.
- Tested over the fake capture, encoders and muxer only, not against
  the real fragmented MP4 and Matroska writers, NVENC or real devices.

## Alternatives considered

- **A `ContainerWriter` wrapper fed to the existing mux loops.** It
  would keep one journal and one sync handle for every file, and the
  checkpoint logic ignores a byte count that goes down: files after the
  first would be neither synced nor journaled.
- **Splitting audio at the video's last frame by time only.** Without
  holding early audio and keeping the old file open for late audio,
  audio near the boundary would be misfiled or dropped by the writers,
  which drop audio presented before the first picture.
- **Rewriting timestamps to zero in each file.** The writers already
  rebase on their first packet; doing it twice would desynchronize the
  tracks.
