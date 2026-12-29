# ADR-0070: Classic MP4, MOV, Matroska and WebM writers

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-14
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.5b (first part: classic MP4 and MOV; second
  part: Matroska and WebM; third part: the codec and container
  compatibility matrix, also the container side of 7.4b). Writers in `crates/muxing/src/classic.rs` and
  `sample_table.rs`, and in `crates/muxing/src/matroska.rs` and
  `ebml.rs`; port in
  `crates/application/src/ports/muxing.rs` (`SyncWrite::can_rewrite`,
  `SyncWrite::rewrite_behind`). Builds on ADR-0010 (fragmented MP4),
  ADR-0018 (H.264 and HEVC sample entries), ADR-0022 (AAC tracks, priming
  edit lists, track selection) and ADR-0053 (edit lists for the B-frame
  delay next to audio). The matrix is in
  `crates/application/src/ports/muxing/compatibility.rs`, checked by
  `Muxer::open` (`crates/muxing/src/lib.rs`) and by `Recording::start`
  (`crates/application/src/services/recording.rs`); the user-facing
  table is `docs/formats.md`.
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

The second part adds Matroska (`Container::Mkv`) and WebM
(`Container::WebM`), which the port also named and `Muxer::open` also
refused. Matroska is a common recording container because a file cut
short stays readable; WebM is the subset browsers play. Its own forces:

- **Cut files.** A file cut after any complete cluster must stay
  readable, so nothing a reader needs may wait for the end.
- **Presentation times only.** Matroska blocks carry presentation times
  in a segment timescale and no decoding times, with block times as
  signed 16-bit offsets from their cluster's time.
- **WebM's codec list.** WebM allows AV1, VP8 and VP9 video and Opus and
  Vorbis audio only. The encoders of this repository produce AV1, H.264,
  HEVC and AAC; no encoder here produces VP8, VP9, Opus or PCM packets yet.

The third part answers, in one place, whether a video codec, an audio
codec and a container go together. Until then each writer refused what it
did not write with its own message, deep in its constructor, and nothing
above the muxer could ask the question before opening an encoder. Forces:

- **Refuse before anything is written**, with a reason a user can act on
  (which format to use instead, when one takes the codec).
- **Tell apart what a format forbids** (H.264 in WebM) **from what Open
  Record does not write yet** (Opus in MP4), and both from what this
  repository cannot encode yet (Opus, FLAC, PCM, VP8, VP9).
- **One table for code and documentation**, so the documented matrix
  cannot drift from what the program does.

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
duration. (With the second part, `supported_containers()` lists `FMp4`,
`Mp4`, `Mov`, `Mkv` and `WebM`.)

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
`Recording::start` refuses a classic container before it creates
anything, with the reason (ADR-0073); the recording plan of the desktop
application asks for `FMp4`. A classic file cut before its `moov` is
reported by the recovery scan as not recoverable, with the reason.

### `MatroskaWriter` (second part)

`MatroskaWriter::new(sink, MatroskaFlavor::{Matroska, WebM}, tracks,
max_cluster_duration)` takes at most one video track, first, and up to
32 audio tracks (`MAX_TRACKS` = 33 in all, at most one default audio
track); a file of audio tracks only is allowed. `Muxer::open` maps
`Container::Mkv` and `Container::WebM` to it with the muxer's maximum
fragment duration as the cluster duration. The EBML writing is in
`ebml.rs` (IDs, sizes, elements); the reader the tests use is separate
(below).

- **Codecs.** Matroska: `V_MPEG4/ISO/AVC` with the `avcC` record,
  `V_MPEGH/ISO/HEVC` with `hvcC`, `V_AV1` with `av1C` and the sequence
  header of the first keyframe (all three through the MP4 writers'
  `CodecTrack`, so blocks hold the same bytes as MP4 samples:
  length-prefixed NAL units, AV1 OBUs without temporal delimiters),
  `V_VP8` and `V_VP9` (frames as they are, no `CodecPrivate`), `A_AAC`
  with the `AudioSpecificConfig`, `A_OPUS` with the `OpusHead` from the
  encoder and `SeekPreRoll` 80 ms. WebM: AV1, VP8, VP9 and Opus only;
  anything else is refused with "WebM holds AV1, VP8 or VP9 video, not
  H264: write Matroska (.mkv) instead" (or "Opus or Vorbis audio" for
  audio). `AudioCodec` has no Vorbis. **PCM is refused**
  (`A_PCM/INT/LIT` needs a bit depth and sample format that
  `AudioTrackConfig` does not carry, and no encoder here produces PCM
  packets); FLAC is refused too. VP8, VP9 and Opus are written from
  their mappings but no encoder in this repository produces them, so
  only the in-repo reader has seen those tracks.
- **Layout.** EBML header (`DocType` `matroska` or `webm`,
  `DocTypeVersion` 4 for `CodecDelay` and `SeekPreRoll`,
  `DocTypeReadVersion` 2 for `SimpleBlock`), then a `Segment` holding a
  `SeekHead`, the `Info` (`TimestampScale` 1,000,000 ns, `MuxingApp` and
  `WritingApp` "Open Record"), the `Tracks`, the clusters, and at the end
  the `Cues`. The header goes out with the first packet of the first
  track, because the AV1 `CodecPrivate` needs the sequence header of the
  first keyframe; packets of other tracks wait for it, as in the MP4
  writers. Positions in the `SeekHead` and the `Cues` count from the
  first byte of the segment's data, so the sink need not be empty.
- **Cut files: unknown sizes, patched when possible.** The `Segment` and
  every cluster are written with the 8-byte "unknown" size, so the bytes
  on the sink always form a live Matroska file up to the last complete
  block. When the sink can rewrite, the size of a cluster is filled in
  (`rewrite_behind`) when the next cluster starts, and `finish` writes the
  `Cues`, then rewrites the `SeekHead` (room kept for its `Cues` entry by
  a `Void`; entries have 8-byte positions so its length depends on the
  entry count only), the `Duration` (an 11-byte `Void` inside `Info`
  until then, so a cut file claims no duration rather than 0) and the
  segment size. A sink that cannot rewrite (a pipe) keeps every size
  unknown and gets neither `Cues` nor `Duration`. `checkpoint()` moves
  forward at every complete cluster: bytes, clusters (as `fragments`),
  samples and duration up to there, and whether the next cluster starts
  with a keyframe.
- **Blocks written as packets arrive.** Each packet becomes one
  `SimpleBlock` (no lacing) written at once, in the order the packets
  come; blocks of different tracks are not reordered. A block header and
  a small payload go out in one write, a large payload from its own
  buffer; the header buffer is reused.
- **Clusters** start at every video keyframe (with a cue point). A
  cluster that has lasted the maximum cluster duration (2 s by default,
  at most 30 s) is also cut at the next video packet, without a cue
  point, so a long GOP does not hold back the checkpoint; and a block
  whose time is more than ±32.767 s from its cluster's time (the 16-bit
  offset at 1 ms) starts a new cluster. Without video, the first audio
  track cuts clusters by duration, each with a cue point.
- **Timing.** Matroska stores presentation times only. Segment time 0 is
  the first video picture's presentation time, so with B-frames the first
  picture is at 0 and no edit list is needed. Times are in milliseconds,
  each rounded from the packet's exact time (no drift); video tracks
  carry `DefaultDuration` (the frame duration in ns). An audio track's
  priming goes into `CodecDelay` (ns) and its block times are the packet
  time plus that delay, as Matroska's `CodecDelay` is subtracted from
  block times by players; so a primed packet whose first audible sample
  is at the first picture is at 0. Audio that starts earlier than that is
  dropped and counted, as the MP4 writers drop audio stamped before the
  video; a video picture presented before the first one is an error.
  `Duration` is the latest block end (presentation time plus one frame or
  one audio packet, less the priming).
- **Track entries**: `TrackNumber` and `TrackUID` are the track's
  position plus one; `FlagDefault` 1 for video and for the default audio
  track only; `FlagLacing` 0; `Language` the track's three letters
  (`und` for video); `Name` the audio track's name; `Video` with
  `PixelWidth`, `PixelHeight` and `Colour` (the H.273 codes of the colour
  space and `Range` 1 limited or 2 full); `Audio` with
  `SamplingFrequency` and `Channels`.

### Codec and container compatibility matrix (third part)

The application layer owns the matrix, next to the muxing port
(`ports::muxing`, file `ports/muxing/compatibility.rs`), because the
recording service needs it before it opens an encoder and the port
already names the containers and codecs:

- `fit(container, codec) -> Fit`, with `video_fit` and `audio_fit`, a
  `const fn` table over every `Container` and every `VideoCodec` and
  `AudioCodec`. `Fit::Written`: the muxer writes it. `Fit::NotWritten`:
  Open Record does not write it there (whatever the format allows), with
  the reason and, when another container takes the codec, which one to
  use instead (none takes FLAC or PCM yet). `Fit::Incompatible`: the format
  does not hold it; only WebM's codec list is marked so.
- `check_codecs(container, codecs)`, `check_combination(container,
  video, audio)` and `check_tracks(container, &[TrackConfig])` return the
  first codec the container does not take as an `Incompatibility`
  (container, codec, fit), shown as "H.264 in WebM: WebM holds AV1, VP8 or
  VP9 video, not H.264: write Matroska (.mkv) instead". It converts into
  `MuxError::Unsupported` with that sentence, so callers that match on
  `Unsupported` keep working. The matrix checks codecs only; the track
  layout (a video track first, at most 33 tracks, audio alone refused in
  MP4 and MOV) stays with each writer.
- `Codec::encoded_by()` names the encoder of this repository that makes a
  codec today, or `None`: kept by hand next to the table, separate from
  the verdict, because the muxer writes packets encoded elsewhere too
  (VP8, VP9 and Opus in Matroska). What a machine offers at run time
  stays in each backend's `BackendDescriptor`.
- `Container::ALL`, `Container::name()`, `Container::extension()`,
  `Codec::ALL` and `Codec::name()` give the table its order and words.
- `Muxer::open` calls `check_tracks` first and refuses any codec that is
  not `Written` before it makes a writer. The writers keep their own
  checks (records, sizes, layouts) as before, so a writer made directly
  (`MatroskaWriter::new`) still refuses with its own message ("WebM holds
  AV1, VP8 or VP9 video, not H264: ..."); through `Muxer::open` the
  matrix's sentence comes first.
- `Recording::start` (and `start_with_audio`) checks the plan's container
  against the encoder's codec and every audio track's codec right after
  the plan's own checks, and fails with `RecordingError::InvalidPlan`
  before the session, the encoder, the muxer or the capture is opened.
  No other code chooses a container: the desktop plan always asks for
  fragmented MP4, and streaming outputs do not use `Container`.

The matrix (a unit test renders it from the code and requires this exact
table in this ADR and in `docs/formats.md`):

| Codec | Encoder in Open Record | MP4 | fragmented MP4 | QuickTime (MOV) | Matroska (MKV) | WebM |
| --- | --- | :---: | :---: | :---: | :---: | :---: |
| AV1 | NVENC (Windows, GeForce RTX 40 and later), rav1e (software, every platform) | yes | yes | yes | yes | yes |
| H.264 | NVENC (Windows, Linux, NVIDIA), Media Foundation (Windows), VA-API (Linux), VideoToolbox (macOS) | yes | yes | yes | yes | no (format) |
| HEVC | NVENC (Windows, Linux, NVIDIA), Media Foundation (Windows), VA-API (Linux), VideoToolbox (macOS) | yes | yes | yes | yes | no (format) |
| VP8 | Media Foundation (Windows) | not written | not written | not written | yes | yes |
| VP9 | Media Foundation (Windows) | not written | not written | not written | yes | yes |
| AAC | Media Foundation (Windows), AudioToolbox (macOS), the FFmpeg installed on the computer (Linux, mono and stereo) | yes | yes | yes | yes | no (format) |
| Opus | libopus (software, every platform) | yes | yes | not written | yes | yes |
| FLAC | Open Record (software, every platform) | not written | not written | not written | yes | no (format) |
| PCM | Open Record (software, every platform) | not written | not written | not written | yes | no (format) |

"yes" is `Fit::Written`, "not written" `Fit::NotWritten`, "no (format)"
`Fit::Incompatible`. The reasons for "not written": the MP4 and QuickTime
writers write AV1, H.264 and HEVC video and AAC audio only. FLAC and PCM
go into Matroska since ADR-0098 (proposed), a PCM track carrying its
sample format in a `WAVEFORMATEX` record. Opus is encoded here and goes
into MP4 since [ADR-0310](0310-opus-encoder-and-opus-tracks.md)
(proposed), not into MOV. AV1 in MOV is written with the
MP4 `av01` sample entry (decoded by Media Foundation, first part); whether
Apple's players take it was not checked.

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

### Matroska: buffer each cluster and write it with its size

Every cluster would have a known size on any sink, with no rewrite. But
blocks would wait in memory for their cluster (up to the cluster
duration), what was received but not yet written would be lost in a
crash, and the task asked for blocks written as packets arrive. Not
adopted; unknown sizes keep the written bytes readable at every block.

### Matroska: unknown sizes only, never patched

Valid live Matroska, and simpler. But some readers seek better with known
cluster sizes, and the `Cues`, `Duration` and segment size can only be
filled in afterwards anyway. Kept as what a sink that cannot rewrite gets.

### Matroska: a second `SeekHead` at the end

Writers such as mkvmerge can point the first `SeekHead` at a second one
written at the end. Rewriting the first one in its reserved room needs
one rewrite and keeps a single `SeekHead`. Not adopted.

### Matroska: a timestamp scale finer than 1 ms

Block times are 16-bit offsets from their cluster: at 1 µs a cluster
could last 32 ms. 1 ms is what FFmpeg and OBS write; the rounding is per
block, so it never drifts (picture times within 0.5 ms of the exact
time, as measured below). Not adopted.

### Matrix: in the muxing adapter

`Muxer` could have exposed the table. The recording service cannot call
an adapter's own functions (ADR-0002), only the port, and it must refuse a
plan before it opens an encoder; a `MuxingPort::check` method would make
every test double implement it. A table in the port module answers both.

### Matrix: format rules only

Marking only what the formats forbid would leave Opus in MP4 "allowed"
while `Muxer::open` refuses it. The table says what Open Record writes, and
keeps the format's own rules apart (`Fit::Incompatible`), so the
documented matrix is the behaviour.

### Matrix: a new `MuxError` variant

A typed `MuxError::Incompatible` would let callers tell a codec refusal
from a layout refusal. The integration tests and callers match
`MuxError::Unsupported` for refusals today, and the `Incompatibility` value
is available to any caller through `check_tracks` before it opens; the
conversion keeps one variant. The owner may prefer the typed variant.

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
- `Muxer::open` writes Matroska and WebM. Matroska survives a crash up
  to its last complete cluster, like fragmented MP4 up to its last
  fragment, and Media Foundation placed the first picture of NVENC H.264
  and HEVC with 2 B-frames at 0 there (the presentation times carry the
  delay), unlike the classic MP4 and MOV files above.
- **Recovery and recordings.** `crates/recovery` classifies and repairs
  Matroska and WebM files too (ADR-0073): a complete cluster is the
  checkpoint, and the repaired copy ends at the last one with its sizes,
  `Duration`, `SeekHead` and `Cues`. `Recording::start` accepts `Mkv`
  and `WebM` and refuses `Mp4` and `Mov`; the desktop recording plan
  asks for `FMp4`.
- A file opened for appending says it can rewrite but cannot (first
  part): the Matroska writer then fails when it closes the first cluster,
  and the 8 bytes of that failed rewrite end up at the end of the file,
  where a reader stops (tested: 15 blocks read back, then a truncated
  end).
- `Language` holds the track's three letters as given (ISO 639-2/T by
  the port's contract); Matroska's `Language` uses the bibliographic
  codes, which differ for about twenty languages (`deu`/`ger`,
  `fra`/`fre`). `LanguageBCP47` is not written.
- Memory: the cue points grow with the file (one per keyframe cluster,
  16 bytes each); nothing else does.
- Every combination of codec and container is refused or written by
  `Muxer::open` exactly as the matrix says, with the matrix's sentence,
  and a recording plan whose container does not take its codecs fails
  before anything opens. A new writer or codec mapping must update the
  table (`fit`), its expected rows in the unit test, this ADR and
  `docs/formats.md`; the tests fail until all four agree.
- `Codec::encoded_by` is kept by hand: a new encoder adapter must update
  it, and nothing checks it against the adapters.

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

Matroska and WebM (second part). Windows 11 Media Foundation has a
Matroska and WebM byte stream handler on this machine (registered for
`.mkv`, `.webm`, `video/x-matroska` and `video/webm`) and it opened every
file below:

- `cargo test -p openrecord-muxing`: the EBML sizes around the reserved
  all-ones values (126 in 1 byte, 127 in 2, 16,382 in 2, 16,383 in 3),
  IDs, shortest integers, `Void` elements of exact lengths, the refused
  layouts and codecs, nothing written before the first keyframe, times
  that must go forward, and the `SeekHead` and `Duration` keeping their
  room.
- `tests/src/mkv.rs`, a reader written apart from the writer (its own
  IDs and number decoding): element tree, track entries, every block with
  its time, cue points, unknown sizes and cut files.
- `tests/tests/matroska.rs`: rav1e AV1 (60 frames, 160×90, keyframes at
  0 and 30) next to AAC-shaped packets with 1024 samples of priming, at
  500 ms clusters: `SeekHead`, `Info`, `Tracks`, four clusters at 0, 500,
  1000 and 1500 ms (cue points at 0 and 1000 only), `Cues`; the `SeekHead`
  entries point at the elements; `V_AV1` with the same `av1C` as the MP4
  writers, `A_AAC` with `CodecDelay` 21,333,333 ns; every block at its
  rounded time with the fragmented MP4's sample bytes; duration
  2005.333 ms. Cut at each of the three checkpoints before `finish`, the
  file reads back with exactly that many clusters and blocks and no
  segment size; cut every 97 bytes (63 cuts), the complete clusters equal
  the full file's and the last one is a prefix. A sink that cannot rewrite
  gives four clusters of unknown size and the same blocks. WebM with AV1
  and Opus-shaped packets (`CodecDelay` 6,500,000 ns, `SeekPreRoll`
  80 ms), VP9 blocks, and the WebM refusals of H.264, HEVC and AAC.
  Audio alone: clusters at 0, 1003 and 2005 ms with a cue each. An audio
  block 33 s ahead starts a cluster of its own; the video keeps its times
  through offsets below -30,000 ms.
- On Windows, Media Foundation decoded the AV1 MKV and an AV1 WebM: 60
  pictures equal in luma to the fragmented control, first at 0, within
  3334 × 100 ns of the control's times (the 1 ms rounding), and the AAC
  tone from the MKV (96,256 frames from 0, 0.250 of full scale). It also
  decoded the bytes on the sink when the second of the 500 ms clusters
  closed (unknown segment size, 2336 bytes): 30 pictures, equal to the
  control's first 30; and those bytes cut 5 bytes short of the end of
  picture 40's block, inside a cluster of unknown size (3825 bytes): 40
  pictures, equal to the control's, where the reader keeps 40 whole
  blocks.
- `nvenc_video_and_aac_in_matroska`: NVENC H.264 and HEVC at 640×360, 0
  and 2 B-frames, next to Media Foundation AAC in MKV: the blocks read
  back at the frames' times from 0, a cue point per keyframe (0 and
  1000 ms), and Media Foundation decoded 60 pictures with the bar within
  0 px, the first at 0 × 100 ns in all four cases, and the tone (96,256
  frames from 0, 0.250).

Compatibility matrix (third part):

- `cargo test -p openrecord-application --lib`: 343 passed. The matrix
  tests check every cell against an expected row per codec, that only
  WebM cells are `Incompatible`, that every reason names its codec (22
  refused cells of 45), that fragmented and classic MP4 take the same
  codecs, every combination of {no video, 5 video codecs} x {no audio, 4
  audio codecs} x 5 containers against the per-codec verdicts (50
  written, the video checked first), the AV1/H.264/HEVC x AAC/Opus/FLAC/PCM
  x 5 containers cases by name, track order, the encoders marked, and
  that `docs/formats.md` and this ADR hold the table the code renders.
  The recording service refuses H.264 in WebM with "H.264 in WebM: WebM
  holds AV1, VP8 or VP9 video, not H.264: write Matroska (.mkv) instead"
  with neither the encoder, the capture nor the muxer opened (asked with
  converter and encoder storages that do not match either, so the
  container check is the one that answers), records H.264 in MKV, and
  checks every audio track (FLAC next to AAC in MKV refused, Opus in MP4
  refused, Opus with AV1 in WebM taken). Through `start_with_audio`, FLAC
  next to AAC in MKV is refused with the matrix's sentence before the
  encoder, the capture or the muxer opens, and AAC next to Opus passes
  the check.
- `cargo test -p openrecord-muxing --lib`: 87 passed. Through
  `Muxer::open`, each of the 145 track sets (5 containers x 29 non-empty
  sets of one optional video and one optional audio track, with valid
  records) on a sink that can rewrite: 43 opened, 100 refused with
  `MuxError::Unsupported` holding exactly the matrix's sentence, 2 (audio
  alone in MP4 and MOV) refused by the writer's layout rule; the sink
  held 0 bytes after every one. H.264 with AAC, Opus and FLAC tracks in
  MKV is refused on the FLAC track with the matrix's sentence and 0
  bytes; without FLAC it opens.
- `tests/tests/matroska.rs` (8 passed) now prints the matrix's refusals:
  "unsupported: H.264 in WebM: WebM holds AV1, VP8 or VP9 video, not
  H.264: write Matroska (.mkv) instead", the same for HEVC, and "AAC in
  WebM: WebM holds Opus or Vorbis audio, not AAC: write Matroska (.mkv)
  instead"; `tests/tests/classic_mp4.rs` (2 passed) is unchanged.

### Not verified

- QuickTime Player, Apple platforms, VLC, FFmpeg/ffprobe/mkvalidator
  (not installed here), DaVinci Resolve, Adobe Premiere Pro, browsers
  playing the WebM files.
- A file past 4 GiB: the `co64` switch is unit-tested on the table, not
  on a written file.
- Linux and macOS: the portable tests were run on Windows only.
- A recording through `Recording::start` into MP4, MOV or MKV (the
  container check runs there, tested with stand-in ports only).
- Whether the formats marked "not written" could hold those codecs
  (Opus, FLAC or PCM in MP4 and MOV, VP8 and VP9 in MP4 and MOV, FLAC and
  PCM in Matroska): the table does not claim it either way.
- Other GPUs and NVENC generations.
- Real VP8, VP9 and Opus streams (no encoder here), and an Opus or VP9
  WebM through any decoder; Matroska `CodecDelay` through Media Foundation
  (its AAC encoder primes 0).
- Seeking with the `Cues` in a player.
- The elements Media Foundation may not need to decode (`Cues`,
  `SeekHead`, `CodecDelay`, `SeekPreRoll`, `Colour`, `DefaultDuration`,
  `Language`, `Duration`) were written and read back with IDs from the
  same recollection; no independent source checked them.

## References

- ISO/IEC 14496-12 (ISO base media file format: `stts`, `ctts`, `stss`,
  `stsc`, `stsz`, `stco`, `co64`, `elst`), not read during this work; the
  layouts follow their widely published structure.
- Apple, QuickTime File Format (`hdlr`, sound sample description version
  1, `wave`, `nclc`): not read during this work, as said above.
- RFC 8794 (EBML) and RFC 9559 (Matroska), the Matroska codec mappings
  (`V_AV1`, `A_OPUS`, `V_MPEG4/ISO/AVC`, `V_MPEGH/ISO/HEVC`) and the WebM
  container guidelines: not read during this work, and no copy of the
  Matroska element table was found on this machine. The element IDs,
  the size rules and the `CodecDelay` semantics are written from
  recollection; the checks are Media Foundation's decode (which needs the
  IDs of the header, tracks, clusters and blocks to be right) and the
  reader, which was written separately but by the same hand.
