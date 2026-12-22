# ADR-0226: LPC in the FLAC encoder, and FLAC and PCM tracks in recordings

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.4b and 7.5i. Builds on
  [ADR-0080](0080-flac-and-pcm-encoders.md) (the FLAC and PCM encoders),
  [ADR-0098](0098-flac-and-pcm-in-matroska.md) (Matroska writes them),
  [ADR-0070](0070-classic-mp4-and-mov-writers.md) (the container matrix),
  [ADR-0081](0081-channel-layout-per-output-track.md) (what a recorded track's
  codec accepts) and [ADR-0075](0075-sound-on-the-program-pipeline.md) (the streamed
  mix). Code in `crates/audio-codecs/src/flac.rs`,
  `crates/audio-codecs/src/flac/decode.rs`, `crates/audio-codecs/src/lib.rs`
  (`AudioCodecRegistry::lossless_backend`),
  `crates/domain/src/audio_routing/{routes,encoding}.rs`,
  `crates/storage/src/audio_routing/schema.rs` (format 9),
  `crates/application/src/services/recording_audio.rs` and
  `recording_audio/lossless.rs`, `crates/application/src/services/audio_plan/outputs.rs`,
  `crates/application/src/ports/recorder/selection.rs` and
  `apps/desktop/src/sound.rs`. Tests in
  `crates/audio-codecs/src/flac/tests.rs`,
  `crates/audio-codecs/tests/flac_pcm_ffmpeg.rs`,
  `crates/application/src/services/recording_audio/lossless.rs` and
  `tests/tests/lossless_tracks_recording.rs`.

## Context

The FLAC encoder of ADR-0080 wrote constant, verbatim and fixed-predictor
subframes only, and the unit tests read its frames back with a reader of
their own. Matroska has written FLAC and PCM tracks since ADR-0098, but a
recording could not choose them: the routing's codec of a recorded track
was AAC-LC only, the recording plan opened every track on one AAC
backend, and the saved routing knew `"aac_lc"` only.

The encoding port is frozen: `AudioEncoderConfig` names a codec but no
sample format, so the format is the backend's (ADR-0080).

## Decision

### LPC subframes

The encoder writes linear-predictor subframes by the reference encoder's
method: the block under a Tukey (0.5) window, its autocorrelation, the
Levinson-Durbin recursion up to order 12, and for two orders (the one
whose prediction error promises the fewest bits, and the highest) the
coefficients quantized to a precision that grows with the block size
(12 bits for 4096 samples), with each rounding error carried to the next
coefficient and the shift set by the largest coefficient. The real cost
of each candidate is computed as for the fixed predictors and the
cheapest subframe wins. The stream stays within the streamable subset at
48 kHz: order 12, precision 15 bits and shift 15 at most, no negative
shift, Rice partition order 8 at most, a residual outside 32 bits drops
the candidate.

### A decoder in the workspace

`flac::decode` decodes every subframe type of RFC 9639 (LPC up to order
32), both Rice parameter widths, escaped partitions, wasted bits, the
four stereo assignments and variable block sizes, checks both CRCs, and
returns an error on anything it cannot read, never a panic. The unit
tests use it, so does the recording test.

### The codec of a recorded track

`AudioCodecChoice` gains `Flac16`, `Flac24`, `Pcm16`, `Pcm24` and
`PcmF32`: the sample formats of the in-repo backends, one choice each,
since the port cannot carry the format. They take every layout, 7.1
included. A routing document requires a bitrate for every recorded track;
for these it is the PCM rate at the engine's 48 kHz in their format
(48 x bits x channels kbit/s), the one value offered: exact for PCM, an
upper bound for FLAC.

The routing file moves to format 9, which adds the names `"flac_s16"`,
`"flac_s24"`, `"pcm_s16"`, `"pcm_s24"` and `"pcm_f32"`. Earlier files read
as they are; an older build refuses a version 9 file instead of losing a
codec.

### The plan

`AudioRecordingPlan::from_routing_with` takes a resolver from codec and
sample size to backend and packet size; the composition root gives
`AudioCodecRegistry::lossless_backend`. The plan keeps the backend of
each lossless track by the tap it reads (`lossless_backends`,
`backend_of`): the routing records a track once and a stream's own
tracks are AAC, so the tap names the track. Keeping it on the plan
rather than on each track plan leaves `AudioTrackPlan`, which many
callers build field by field, unchanged. `from_routing` keeps its meaning
and refuses a lossless track, naming the codec.

A stream never carries a lossless track: a streamed mix, a destination's
mix or the VOD track that is recorded in FLAC or PCM gets an AAC track of
its own reading the same tap, and so does a lossless default track when
nothing else is streamed.

### Containers

The container check (ADR-0070) sees the tracks' FLAC and PCM codecs, so
the Recording page and the start refuse them outside Matroska with the
sentence that names the codec and the container, before a capture, an
encoder or a writer opens.

### Opus

Opus is not written. An Opus encoder needs libopus (native code, a
build and licensing decision) or a new crate; neither is taken here.
WebM recordings therefore stay without sound, and Matroska takes AAC,
FLAC or PCM.

## Consequences

- A recording in MKV can hold FLAC and PCM tracks next to AAC ones. The
  lossless encoders run on every platform, but in the app a recording
  still has sound only when the AAC encoder (Media Foundation) is there:
  the plan's backend, which streams need, is that encoder, so a routing
  of lossless tracks alone gets no sound without it.
- The app's program recorder checks the container up front against AAC
  only (`audio_codecs` in `apps/desktop/src/recording/program_record.rs`,
  outside this change): MKV with lossless tracks starts, fragmented MP4
  with them is refused by the program's outputs, naming FLAC or PCM, once
  the pipeline runs, and WebM is refused up front naming AAC. Giving that
  check the recorded tracks' own codecs (`kept_codecs`) makes all three
  name the right codec before the start.
- Verified: unit tests decode every frame with the workspace decoder (16
  and 24 bits, 1 to 8 channels, odd sizes, LPC chosen where the fixed
  predictors fail, 10 % smaller frames required there); every cut and
  every damaged byte of a frame is refused. FFmpeg 9.1 with CRC checks
  decodes the encoder's streams bit for bit, between 10 and 166 LPC
  subframes per stream. A whole recording (rav1e AV1 and five tracks:
  FLAC 16-bit stereo, FLAC 24-bit 5.1, PCM 16-bit mono, PCM 24-bit
  stereo, PCM float stereo) written to a temporary MKV holds on every
  track the test engine's signal from the video's first frame to its
  last, sample for sample, read by the in-repo Matroska reader and FLAC
  decoder and by FFmpeg. The same routing in fragmented MP4 or WebM is
  refused naming FLAC, with nothing opened.
- Not verified: the Settings page has no control for a track's codec yet
  (the routing file can carry it, the UI does not offer it); recordings
  with lossless tracks through the running app, on real devices;
  playback of these files outside FFmpeg; the remux of such an MKV to
  classic MP4 (ADR-0177), which the matrix refuses but which was not run
  with lossless tracks; the MD5 signature (still not
  computed); the channel order of 5.1 and 7.1 against FLAC's own.
- Not done: Opus (see above) and AAC off Windows.
