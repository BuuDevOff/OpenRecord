# ADR-0070: Classic MP4 and MOV writers

- **Status:** Proposed
- **Date:** 2026-12-14
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.5b (first part: classic MP4 and MOV). Writer in
  `crates/muxing/src/classic.rs` and `sample_table.rs`; port in
  `crates/application/src/ports/muxing.rs` (`SyncWrite::can_rewrite`,
  `SyncWrite::rewrite_behind`). Builds on ADR-0010 (fragmented MP4),
  ADR-0018 (H.264 and HEVC sample entries), ADR-0022 (AAC tracks, priming
  edit lists, track selection) and ADR-0053 (edit lists for the B-frame
  delay next to audio).
- **Supersedes / superseded by:** none.

## Context

The muxer writes fragmented MP4 only. Editors and players that want a
plain file, and outputs that are written in one go (exports, remuxes),
need classic MP4 (ISO base media file format with one `moov`) and
QuickTime MOV. `Container::Mp4` and `Container::Mov` existed in the port
but `Muxer::open` refused them.

Forces:

- **The sink cannot seek.** `MuxSink` is a `Write` with a durability
  hook. With the `moov` at the end and one `mdat`, the size of the `mdat`
  is only known at the end; buffering the samples in memory is not an
  option for a recording.
- **Same codecs and timing as the fragmented writers**: AV1, H.264 and
  HEVC through the same sample entries and packet handling, AAC with its
  priming hidden, B-frame delay handled as ADR-0053 does, so a file
  presents the same samples whichever container holds them.
- **Crash safety.** A classic file is readable only once its `moov` is
  written. Recordings rely on ADR-0013's journal and on fragments that
  survive a crash.

## Decision

### Sinks that can rewrite

`SyncWrite` gains two defaulted methods: `can_rewrite()` (false) and
`rewrite_behind(distance, bytes)` (`ErrorKind::Unsupported`), which
overwrites bytes that start `distance` bytes before the end of what was
written and leaves the sink at the end. Counting from the end keeps it
independent of where the sink started. `File`, `Vec<u8>` and the
recovery crate's `RecordingFile` implement it (a seek and a write, then a
seek back to the end); `&mut T` and `Box<T>` forward both methods. A file
opened for appending writes at its end whatever its position; the
platform does not say so up front, so the rewrite checks where its write
ended and fails rather than append. No persisted format changes.

### `ClassicMp4Writer`

`ClassicMp4Writer::new(sink, ClassicFlavor::{Mp4, QuickTime}, tracks,
max_chunk_duration)` takes one video track, first (AV1, H.264 or HEVC),
and 0 to 32 AAC tracks (at most `MAX_TRACKS` = 33 in all, at most one
default audio track). It refuses a sink that cannot rewrite.
`Muxer::open` maps `Container::Mp4` and `Container::Mov` to it, with the
muxer's maximum fragment duration (2 s by default) as the chunk
duration, and `supported_containers()` lists `FMp4`, `Mp4` and `Mov`.
Matroska and WebM are still refused.

- **Layout.** `ftyp`, one `mdat`, `moov`. The `mdat` header goes out with
  the first video packet in its 64-bit form (size 1, then a 64-bit size)
  and its size is filled in by `rewrite_behind` at `finish`, so no header
  width has to be guessed. Chunk offsets are absolute, so the sink must be
  empty when the writer starts (a new file).
- **Chunks.** Video packets wait until a chunk lasts the chunk duration;
  then the video chunk and, per audio track in track order, the audio
  samples that start before the next video packet are written, as one
  chunk each. Packets are kept by reference (`Bytes`) until their chunk
  is written, never copied; small samples are joined into one write as
  in the fragmented writers.
- **Sample tables.** `stts`, `ctts` (only when an offset is not 0;
  version 1 only when one is negative), `stss` (only when not every
  sample is a sync sample, so video only in practice), `stsc`, `stsz`
  (a constant size without a table when all samples share it) and
  `stco`, or `co64` once a chunk offset does not fit in 32 bits. The
  choice is a pure function of the largest offset, unit-tested without
  writing 4 GiB. Durations, offsets and samples per chunk are kept as
  runs; sizes cannot be: a track's tables grow by 4 bytes per sample plus
  8 per chunk while the file is written.
- **Timing.** As in the multitrack fragmented writer (ADR-0022,
  ADR-0053): the origin is the first video decoding time, audio media
  time is shifted by its priming, audio stamped before the video is
  dropped and counted, audio before the first video packet waits for it.
  A classic track is stored from its first sample, so the edit list says
  where presentation starts relative to it: a media edit starting at the
  B-frame delay (video) or at the priming (audio), or, for audio that
  starts later than the first picture, an empty edit (media time -1)
  until it starts. Edits carry real durations in the movie timescale
  (1000 per second, as FFmpeg's muxers use), because the length is known
  when the `moov` is written. An entry that rounds to 0 ms is left out,
  as a duration of 0 has no agreed meaning in a file without fragments,
  and a list left with one edit that presents the media from its first
  sample is not written; `mvhd`, `tkhd` and `mdhd` carry real
  durations too, in 64-bit fields when they do not fit in 32.
- **Track boxes** are the fragmented writers': the same visual and `mp4a`
  sample entries, the same `tkhd` flags and alternate group for audio,
  the same language packing.
- **QuickTime differences.** `ftyp` brand `qt  `; the media `hdlr` names
  its component type `mhlr` and a `dhlr` data handler (`url `,
  "DataHandler") sits in `minf`, both named with Pascal strings; the
  colour box is `nclc` (no range flag); the AAC sound description is
  version 1 (samples per packet, compression ID -2) with a `wave` box
  holding `frma`, an empty `mp4a`, the `esds` and a terminator, as
  FFmpeg's MOV muxer writes AAC as far as we know. These layouts follow
  the published QuickTime File Format as we recall it; the document was
  not read during this work, and Media Foundation's decode is the check.

### Not crash-safe

A classic MP4 or MOV file whose writing stops before `finish` has no
`moov` and no player can read it. The writer's `checkpoint()` therefore
reports nothing committed until `finish` (a journal must not promise
bytes a recovery cannot read), and `MuxSummary::fragments` is 0.
**Recordings keep fragmented MP4 as their default.** This is said on
`Container::Mp4` and `Container::Mov`, on `Muxer` and on the writer.
`Recording::start` has no check that refuses a classic container; the
recording plan of the desktop application always asks for `FMp4`.

## Options considered

### One `mdat` per chunk, no port change

Each chunk could be its own `mdat` box, whose size is known when it is
written; no seek would be needed. It is valid ISO BMFF, but the task asked
for one `mdat`, and some tools expect one. A sink that can rewrite is
needed by any "header last" format anyway.

### Buffer the payload, write it at the end

Rejected: memory grows with the recording.

### `segment_duration` 0 in the video edit

Measured below: Media Foundation applied the video edit of a classic
file only when its duration was 0. In a file without fragments, an edit
of duration 0 contradicts the real track duration and a strict reader
can take it as an edit that presents nothing. Not adopted.

### Negative composition offsets instead of a video edit

`ctts` version 1 with every offset lowered by the B-frame delay presents
the first picture at 0 with no edit; Media Foundation placed it at 0
(below). It is the only form measured here that survives a reader
ignoring edit lists, but `ctts` version 1 is newer than version 0 and
was not checked against QuickTime-class readers or editors. Left to the
owner (see Consequences).

## Consequences

- `Muxer::open` writes classic MP4 and MOV for one video track and 0 to
  32 AAC tracks, with the codecs of the fragmented writers.
- **B-frames and Media Foundation.** In the classic MP4 and MOV files
  with NVENC H.264 and HEVC at 2 B-frames, Media Foundation put the first
  picture at 666,666 × 100 ns (66.7 ms, the delay) while it decoded the
  audio from 0: the video edit (2000 ms from media time 2) was not
  applied, so the video plays 66.7 ms late against the audio there. In
  the fragmented files of the same packets (`segment_duration` 0) it put
  the first picture at 0. The fragmented audio carries the delay in its
  own edit as well, as its audio starts at that media time; a classic
  audio track is stored from its first sample, so the delay lives only in
  the video edit. Probing one of these H.264 files with a single-entry
  `elst` gave: durations 1, 100, 1933, 1934, 1999, 2000, 2001, 2005, 2067,
  3000 and 100,000 ms all left the first picture at 666,666; duration 0
  put it at 0; media time 0 or 4 with the real duration left it at
  666,666; `ctts` version 1 with offsets lowered by 2 put it at 0. This
  was observed on these clips only. Whether to keep the standard edit
  list, or move to negative offsets, is an open decision.
- AAC priming edits in classic files were not seen through Media
  Foundation: its AAC encoder primes 0 samples (ADR-0022), so the files it
  decoded have no audio edit. The priming edit is checked by the in-repo
  reader only.
- Memory: the sample tables of a classic file grow with its length
  (about 4 bytes per sample; an hour of 60 fps video next to 32 AAC
  tracks at 46.9 packets per second is about 5.6 million samples, 22 MB),
  a second reason besides crash safety for recordings to stay on
  fragmented MP4.
- Every implementer of `SyncWrite` outside this repository keeps
  compiling (both methods have defaults) and cannot write classic files
  until it implements them.

## Verification

Windows 11 Pro 10.0.26300, NVIDIA GeForce RTX 3090 Ti. Outputs are in the
work notes of this change; the main results:

- `cargo test -p openrecord-muxing`: 76 tests, among them the classic
  writer against a small in-crate sample-table reader: AV1 with two
  audio tracks (one `mdat` whose size equals the sum of the samples,
  three chunks per track interleaved video then audio, priming edit
  (2987 ms, 1024), tkhd flags 0x7 and 0x6), H.264 with two B-frames
  (offsets 2 4 1 1 4 1 1, one sync sample, video edit (233 ms, 2), audio
  edit at priming plus 3200), audio starting 500 ms late (empty edit
  500 ms, then 213 ms), dropped early audio, primed audio whose start was
  dropped (media edit inside the priming), late primed audio, an audio
  track without samples, edits that round to 0 ms left out, the QuickTime
  boxes, the refused layouts and sinks, `stco`/`co64` and 64-bit edit
  fields.
- `cargo test -p openrecord-application` and `-p openrecord-recovery`:
  rewrites of memory buffers, boxed sinks, files and recording files,
  and a file opened for appending that refuses the rewrite.
- `tests/tests/classic_mp4.rs`: rav1e AV1 (60 frames, 160×90) next to an
  audio track as fragmented MP4, MP4 and MOV; the classic files hold the
  same samples (decoding time, duration, offset, sync flag, bytes) and the
  same first edit as the fragments, in four 500 ms chunks per track. On
  Windows, with Media Foundation's AAC: Media Foundation decoded 60 AV1
  pictures from the MP4 and from the MOV, equal in time and luma to those
  of the fragmented control, and 96,256 audio frames from each of the
  three files, the 440 Hz tone at 0.250 of full scale.
- `tests/tests/nvenc_clips_live.rs`,
  `nvenc_video_and_aac_in_classic_mp4_and_mov`: NVENC H.264 and HEVC at
  640×360, 0 and 2 B-frames, next to Media Foundation AAC in MP4 and
  MOV: 60 pictures each decoded by Media Foundation with the bar within
  0 px of where it was drawn, 96,256 audio frames, the tone at 0.250; the
  first picture times are those given under Consequences.

### Not verified

- QuickTime Player, Apple platforms, VLC, FFmpeg/ffprobe (not installed
  here), DaVinci Resolve, Adobe Premiere Pro.
- A file past 4 GiB: the `co64` switch is unit-tested on the table, not
  on a written file.
- Linux and macOS: the portable test was run on Windows only.
- A recording through `Recording::start` into MP4 or MOV.
- Other GPUs and NVENC generations.

## References

- ISO/IEC 14496-12 (ISO base media file format: `stts`, `ctts`, `stss`,
  `stsc`, `stsz`, `stco`, `co64`, `elst`), not read during this work; the
  layouts follow their widely published structure.
- Apple, QuickTime File Format (`hdlr`, sound sample description version
  1, `wave`, `nclc`): not read during this work, as said above.
