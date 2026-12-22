# ADR-0262: Record placed by the sharing check, and told which while live

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 9.6c (Record and Go Live on one capture and one
  encoder in the app), section 7 (shared encoded packets only for
  compatible destinations); ADR-0090 (Record and Go Live on one encoder),
  ADR-0124 (encoder profiles and shared packets), ADR-0246 (the sharing
  check `recording_encode`).
- **Code:** `crates/application/src/services/encoder_profiles/placement.rs`
  (`place_recording`, `RecordingPlacement`, `ON_STREAM_ENCODER`),
  `apps/desktop/src/recording/program_record/encoder_place.rs`
  (`ProgramEncode`, `ProgramRecorder::placement`, `OwnEncoderRun`),
  `apps/desktop/src/recording/program_record.rs` (the three launch
  paths, `ProgramSide::encode`).
- **Supersedes / superseded by:** none. Settles the consequence of
  ADR-0246 that "the app does not yet call `recording_encode`".

## Context

The owner chose that Record and Go Live running together share the
stream's encoder (ADR-0090). ADR-0246 added the check that says when a
recording can read the stream's packets, but the app's Record launcher
still chose by backend alone: NVENC on the program, rav1e on a pipeline
of its own. Nothing told the user, while live, whether the file holds
the streamed packets or comes from a second encode.

## Decision

### 1. Each start is placed by the check

`place_recording(stream, recording, switches_rate)` turns
`recording_encode` into what a launcher does:

- `Program`: the recording runs on the program's capture and encoder.
  Started while live, it reads the running encode's packets; started
  alone, a stream that joins later switches that encoder to its rate
  (ADR-0090 section 2). While both run the file and the wire hold the
  same packets.
- `OwnEncoder(reasons)`: the recording gets an encoder of its own, with
  every `SharingMismatch` kept for the log and the note.
- `Refused(incompatibility)`: the container refuses the stream's codec
  and the codec an encoder of its own would make
  (`RecordingVideo::own_profile`). The app's launcher then takes the
  program's way, which refuses the start by name before any file or
  pipeline opens, as it did before.

The app's `ProgramRecorder` compares, at each start, the program's
picture, the container chosen in Settings > Recording and the
recording's rate (constant quality) with the program's stream encode
(`ProgramEncode::of_path`). The app has no recording-only codec, size or
frame rate setting yet, so those follow the stream. In practice:

| Program encoder | fMP4 or MKV | WebM |
| --- | --- | --- |
| NVENC H.264 (rate switches) | on the program | refused by name |
| rav1e AV1 (rate fixed) | own encoder | own encoder |

A recording on an encoder of its own is then checked by its own
launcher as before (its sound's codec against the container, for
instance). The Mobile canvas is still refused before the check (one
program canvas, `ONLY_PC_CANVAS`).

### 2. While live, Record says which

`LaunchedRecording::note` gives, after the notes that matter more (a
black or partly drawn picture, missing sound):

- on the program: "Recording on the stream's encoder: the file gets the
  streamed packets.";
- on an encoder of its own: "Recording on an encoder of its own:" with
  each reason in a few words, for rav1e "the stream's encoder cannot
  change its rate while it runs.".

Without a stream nothing is added, so the status line keeps naming the
file. The note is read under the recorder's lock, so whether a stream
runs is read with `ProgramOutputs::stream_health`, which never waits for
a start, a stop or a rate switch holding the outputs. The sentences are
English, as the launcher's other notes are.

## Options considered

### Keep deciding by backend

Same result today, but a recording setting of its own (a codec, a size)
added later would silently take the stream's, and the user would not
know which encode the file comes from. Rejected.

### An encoder of its own for WebM on NVENC

rav1e AV1 would make WebM possible beside an NVENC stream, at the
software path's 640×360 and of the display rather than the scene.
Silently lower quality for a container choice; left to an owner
decision. Rejected for now: WebM with H.264 stays refused by name.

### A note at every start, live or not

It would replace the file's name in the status line for the whole
recording, also when nothing is shared. Rejected: the note matters only
while a stream runs.

## Consequences

- The app's Record now goes through the same check the encoder hub uses
  (ADR-0124, ADR-0246); a recording setting of its own added later is
  placed correctly without touching the launcher.
- While live the status line under Record names the encode instead of
  the file; the file's name comes back when the stream stops.
- `ProgramSide` gains `encode()`; the test program implements it.

## Verification

- `encoder_profiles::placement_tests` (4): sharing, fixed rate with its
  note, every reason named, WebM refused unless a codec it takes is
  asked for.
- `recording::program_record_tests::encoder_place` (desktop, 3): the
  app's NVENC and rav1e encodes placed in every container; a recording
  started while live joins the running encode (one program launch), says
  so, and goes on after the stream stops; on a fixed-rate encoder the
  recording gets the launcher of its own before and during a stream,
  says why while live, and stopping either leaves the other running.
- `crates/streaming/tests/one_encoder_record_live.rs` (3), over the
  in-process RTMP server with `RtmpTransport`: Record then Go Live, and
  Go Live then Record, each with one capture and one encoder, the file's
  and the wire's packets equal byte for byte while both run (every
  packet unique), stopping either one leaving the other running; and a
  fixed-rate encoder giving the recording an encoder of its own.

Not verified: the app's window (the note seen on screen), NVENC and
rav1e themselves on this path (fakes and rav1e at 160×90 only), a real
platform.
