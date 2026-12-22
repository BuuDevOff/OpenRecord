# ADR-0152: Destination mixes on the program pipeline

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.1j (an independent mix per streaming
  destination), 6.1m (encoded audio packets shared between compatible
  outputs), the section 6 item "separate mixes per destination, VOD
  track where supported, track labels and multitrack export";
  ADR-0022 (the shared audio encoder hub), ADR-0072 and ADR-0090 (the
  program pipeline), ADR-0075 (sound on the program pipeline), ADR-0100
  (the timestamp guard), ADR-0124 (shared encoded packets), ADR-0136
  (output mixes and audio per destination).
- **Code:** `ProgramAudio::routed`, `ProgramSound::stream` and
  `ProgramSound::selection`, `AudioRoutes` and `fan_audio`,
  `ProgramOutputs::start_stream_routed` in
  `crates/application/src/services/program_output.rs`;
  `StreamBranch::offer_audio` in `program_output/stream_branch.rs`;
  `StreamAudio::streaming` in `services/audio_plan/outputs.rs`;
  `LiveService::go_live` in `services/live.rs`; `AppAudio::audio` and
  `AppAudio::program_audio` in `apps/desktop/src/sound.rs`;
  `write_handler` in `crates/muxing/src/classic.rs`.
- **Supersedes / superseded by:** none.

## Context

ADR-0136 planned the tracks a stream needs for its destinations
(`add_stream_outputs`, `StreamAudio`) and let each destination's lane
publish its own selection of a stream's audio tracks
(`StreamingService::start_routed`). Its "Not done yet" list left the
program pipeline out: `ProgramAudio` streamed one track, the fan-out
offered it as stream track 0, Go Live called `start_gated` with the
whole layout, and the app built its program audio with `add_stream`.
Every destination therefore still received the streaming mix.

## Decision

1. **The program audio says what the stream carries.**
   `ProgramAudio::routed: Option<StreamAudio>` lists the plan tracks a
   stream carries, in stream order, and what each destination publishes.
   `None` keeps ADR-0075's single streamed track. When both are set, the
   streaming mix (`streamed`) must be the stream's first track; the
   pipeline refuses, before anything opens, a routed stream that names a
   track the plan lacks, names one twice, or selects a track the stream
   does not carry. `StreamAudio::streaming` records which plan track
   `add_stream` chose, so a caller need not guess it from the selection.
2. **The pipeline declares every stream track.** `ProgramSound::stream`
   is the stream's audio tracks in order and `ProgramSound::selection`
   what each destination publishes; `ProgramPipeline::stream_layout`
   declares all of them. `ProgramSound::streamed` is still the
   streaming mix, so callers that read it keep working.
3. **One encode per mix, offered under its stream index.** Each plan
   track is encoded once by the hub, as before. The fan-out holds a
   table from plan track to stream index, built when the pipeline
   starts, and offers each packet of a streamed track once, under its
   index. The stream's timestamp guard judges each stream track on its
   own (guard track `1 + index`). Each destination's lane then keeps the
   tracks it publishes, renumbered (ADR-0136), and drops the others.
   Every lane, and a recording of the same track, holds the same
   reference-counted bytes: a mix that several destinations publish is
   encoded once and never copied.
4. **Go Live hands the selection over.**
   `ProgramOutputs::start_stream_routed` gives its start closure the
   layout and the selection; `start_stream` stays for callers that want
   every destination to receive every track. `LiveService::go_live`
   calls `StreamingService::start_routed` with the pipeline's selection.
5. **The app plans destination mixes within the engine's taps.**
   `AppAudio` builds the program plan with `add_stream_outputs` when the
   plan, recorded tracks included, fits the engine's taps
   (`AudioEngineConfig::max_taps`, 16 by default); otherwise it logs a
   warning and falls back to `add_stream`, so every destination streams
   the streaming mix rather than the pipeline starting without sound
   (ADR-0136, Consequences). `program_audio` (Go Live alone) keeps the
   stream's tracks only, the streaming mix first and the only default.
6. **Track labels.** The muxers already write each track's name: the
   Matroska and WebM `Name`, the MP4 and fragmented MP4 handler name,
   and QuickTime's Pascal-string handler name (checked by ffprobe in
   `crates/muxing/tests/multitrack_layouts.rs`). QuickTime cut a name
   longer than 255 bytes at byte 255, which could split a UTF-8
   character; it is now cut at the last character boundary.

## Consequences

- With a destination mix in the routing, each destination publishes
  its own mix as its first track, through every transport, and the VOD
  track as its second through a transport that carries two.
- A routing with more mixes than the engine has taps streams the
  streaming mix to every destination, with a warning in the log; the
  user is not told on screen yet.
- Each extra mix costs one engine tap and one AAC encoder while the
  program runs, whatever the number of destinations that publish it.
- A routing edited while live does not change the running stream's
  tracks: the plan is fixed when the pipeline starts.

## Options considered

- **A stream session per mix.** Each mix would get its own
  `StreamingService` session; simpler routing, but several sessions
  cannot share the program's one video encode through one sink, and the
  service allows one stream at a time.
- **Encode per destination.** Each destination would open its own
  encoder for its mix. Simple, but two destinations of one mix would pay
  two encodes for identical packets, which 6.1m rules out.
- **Refuse a plan past the taps.** Go Live would fail instead of falling
  back. Safer to notice, but a routing that streamed before an extra
  destination mix was added would stop streaming at all.

## Verification

- `crates/application/src/services/program_output/destination_mix_tests.rs`:
  a routing with a custom mix, two destinations on one Aux bus, one on
  recorded Track 1, one without a mix, and the VOD track on Track 4,
  through `add_stream_outputs` and the program pipeline to five fake
  destinations. Each fake tap tags its samples and each fake packet
  carries the tag. Over a transport of two tracks each destination's
  track 0 holds its own mix's packets only and track 1 the VOD track's;
  nine encoders open for six recorded tracks and three stream-only
  mixes; the two destinations of the Aux bus, and the five of the VOD
  track, hold the same bytes (same pointers). Over a transport of one
  track each destination receives its own mix alone. A recording joining
  the stream writes the six recorded tracks, and every packet of its
  Track 1 is a packet the destination following Track 1 received (same
  bytes), with no encoder opened for it. The fan-out's table and the
  plan checks are unit tested.
- `apps/desktop/src/sound.rs` tests, on a fake device backend: the
  shared program plans the six recorded tracks, then the Master bus,
  the custom mix and the Aux bus, with each destination's selection;
  Go Live alone keeps the five streamed tracks, the streaming mix first
  and the only default; with 8 taps the plan falls back to the streaming
  mix.
- `crates/muxing/src/classic.rs`: a 261-byte name is cut to 254 valid
  bytes in QuickTime and kept whole in MP4.
- Not verified: a real server or platform receiving several mixes; the
  VOD track on any platform (the RTMP transport carries one audio track,
  ADR-0136); the app's Go Live with real devices; a routing edited while
  live.
