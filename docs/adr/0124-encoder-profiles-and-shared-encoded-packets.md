# ADR-0124: Encoder profiles and shared encoded packets

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.6 (independent recording and stream encoder
  profiles, shared encoded packets only for compatible destinations,
  bounded packet fan-out, timestamp validation), 6.1m (encoded audio
  packets shared between compatible outputs), 9.4b (per-destination
  profiles); ADR-0022 (the shared audio encoder hub), ADR-0023 (stream
  lanes and their congestion policy), ADR-0089 (shared encoded packet
  storage), ADR-0090 (Record and Go Live on one encoder), ADR-0100 (the
  timestamp guard).
- **Code:** `crates/application/src/services/encoder_profiles.rs`
  (`VideoProfile`, `plan_encoders`, `PacketFanOut`, `VideoEncodeHub`),
  `crates/application/src/services/program_output.rs` (the timestamp
  report of a recording on the program pipeline).
- **Supersedes / superseded by:** none

## Context

The program pipeline (ADR-0072, ADR-0090) runs one video encoder for a
recording and a stream. When both run, the stream's rate wins and the
encoder switches to it; an encoder that cannot switch keeps two
pipelines in the app. Nothing in the application could yet say which
outputs may share an encode and which need their own: a recording at
constant quality and a stream at 6000 kbit/s, two destinations at
different bitrates, or a vertical canvas next to a horizontal one.

Audio already had the answer (ADR-0022): `AudioEncodeHub` runs one
encoder per `AudioStreamKey` (the source and every encoder setting) and
gives every subscriber the same packets, a reliable subscriber waiting
and a lossy one dropping at its own queue.

The timestamp guard of ADR-0100 runs in both mux loops, but its report
reached no output: `ProgramRecordingReport` did not carry it.

## Decision

1. **A profile is the pictures and every encoder setting.**
   `VideoProfile` holds a source name chosen by the caller (the canvas or
   scene the encoder reads), the backend, and every field of
   `VideoEncoderConfig`: codec, input format, size, frame rate, color
   space, rate control, GOP, preset and latency. Two outputs are
   compatible, and share one encode, exactly when their profiles are
   equal. No field is "close enough": a destination that needs another
   bitrate, GOP or size gets an encoder of its own, so outputs never
   trade settings. `plan_encoders` groups a set of outputs by profile
   without opening anything; `VideoEncodeHub` opens one encoder per
   running profile and joins later outputs to it, as `AudioEncodeHub`
   does for audio. `VideoEncoderConfig` is in the frozen encoding port
   and has no `Eq`, so the profile copies its fields instead of
   deriving on the port.
2. **Each output has its own bounded queue.** `PacketFanOut` gives every
   output a bounded channel and a delivery:
   - *Lossy* (a destination): a packet that does not fit is dropped for
     that output alone and counted. After a dropped video packet the
     output skips to the encoder's next keyframe, since the pictures in
     between may reference the one it lost; the skipped ones are
     counted apart. A drop does not ask the encoder for a keyframe: it
     would cost every output of the encode bits and lower their quality
     for one slow destination.
   - *Reliable* (a recording): every packet from its first keyframe on;
     the encode waits while its queue is full, as a recording's muxer
     always held its encoder.
   - An output that joins a running encode starts at a keyframe, and the
     hub asks the encoder for one at once; the packets before it are
     counted as skipped.
   - Audio packets carry no video codec and are taken anywhere, so the
     same fan-out serves an audio encode.
   - Every output of an encode holds the same reference-counted bytes,
     never a copy. An offer reuses one list of outputs; that it allocates
     nothing once warm is intended, not measured.
3. **An encode ends with its pictures or its last output.** When the
   input closes, every output's queue closes after its last packet. When
   no output is left, the encoder is cancelled; a later output of the
   same profile opens a new one.
4. **The timestamp report reaches the recording.** A recording on the
   program pipeline runs its mux loop with a `TimestampGuard` and keeps
   the guard's handle: `RecordingClock::timestamps` reads the report
   while the recording runs, without any lock the pipeline waits on, and
   `ProgramRecordingReport::timestamps` keeps the final one. A packet the
   guard left out still does not fail the recording (ADR-0100).

The stream lanes of ADR-0023 keep their own congestion policy (queued
duration and bytes, disposable frames first); a lane is one lossy
output of an encode from the fan-out's point of view.

## Consequences

- Outputs with equal profiles cost one encode; outputs with different
  profiles cost one encode each, and none of them changes another's
  settings.
- A slow destination loses its own packets and pictures up to the next
  scheduled keyframe, never the recording's or another destination's.
  With a 2 s GOP it may show up to 2 s of frozen picture after a drop.
- A recording still holds its encode when its disk stalls; a lossy
  recording would trade a corrupt file for that, which ADR-0013's crash
  safety does not allow.
- The hub is not used by `ProgramOutputs` yet: the program pipeline
  keeps one encoder with the rate switch of ADR-0090. Moving the app to
  one encoder per profile means feeding each encoder from the same
  canvas, which changes `program_output.rs`; that is left for a later
  change.
- `RecordingReport` (the app's own recording path) does not show the
  timestamp counts yet; ADR-0100's note on `MuxLoopReport` stands.

## Options considered

- **Share whenever the codec and size match**, switching the rate as
  ADR-0090 does. One encoder, but the recording's quality follows the
  stream's bitrate, and two destinations with different bitrates cannot
  both get theirs.
- **Ask for a keyframe after every drop.** A slow destination would
  resume sooner, but every other output of the encode would pay for the
  extra keyframes, and a destination that drops often would make the
  encode spend most of its bits on them.
- **One unbounded queue per output.** Never drops, but a stalled
  destination would hold memory without limit, which TASK.md 7.6 rules
  out.
- **Generalize `AudioEncodeHub` into one hub for both kinds.** The audio
  hub is used by every recording; changing it for video gating would
  touch the recording path for no gain to audio. The fan-out is written
  so that it can replace the audio hub's later.

## Verification

Unit tests over fake encoders (`encoder_profiles/tests.rs`):

- Planning: a recording at constant quality, two destinations at the
  same bitrate and one reading another source make three encoders; a GOP
  of its own makes a profile of its own.
- Two outputs of one profile open one encoder and receive the same 30
  packets, the same bytes (same pointers), with no keyframe asked for.
- A recording at constant quality and a stream at constant bitrate open
  two encoders with their own rate; the recording's encode ends and the
  stream's goes on alone.
- One encode with a reliable recording (queue 4, read), a fast lossy
  output (queue 128) and a slow lossy output (queue 2, never read): of
  100 packets the recording and the fast output get all 100, the slow
  one keeps 2, drops 10 (one picture and the nine later scheduled
  keyframes) and skips 88, and the recording's keyframes stay at the
  GOP's 10, none asked for.
- A lossy output that dropped resumes at the next keyframe; audio
  packets need none; a late output, reliable or lossy, starts at a
  keyframe, the hub's encoder making frame 3 one on request.
- The encoder stops when every output has gone, and a closed fan-out
  takes no more outputs.

Program pipeline (`program_output/timestamps_tests.rs`): a fake encoder
repeats one packet's time; the recording reads one rejected packet and
nine awaiting a keyframe while it runs, stops healthy with the same
report, and its file holds frames 0 to 4 and 15 to 29, resuming at a
keyframe.

Audio (6.1m, `program_output/shared_audio_tests.rs`): a recording that
joins a stream carrying the same track of the program pipeline opens no
second audio encoder (one opened in all), and every packet of its file,
shifted back by its keyframe, is one the stream received.

Not verified: the hub with a real encoder, with a real canvas feeding
two encoders at once, or under load; the app does not use it.
