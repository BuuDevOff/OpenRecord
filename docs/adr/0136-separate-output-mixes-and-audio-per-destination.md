# ADR-0136: Separate output mixes and audio per destination

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.1g (gain, mute, effects and routing per output
  bus), 6.1i (separate monitoring, recording, live streaming and VOD
  routing), 6.1j (an independent mix per streaming destination);
  ADR-0021 (the routing model, solo on Monitor buses), ADR-0023 (stream
  output and its lanes), ADR-0071 (effect chains on any node), ADR-0075
  (sound on the program pipeline).
- **Code:** `crates/domain/src/audio_routing/outputs.rs` (`Output`,
  `OutputMix`, `Routes::outputs`, `Routes::destination_output`,
  `separation_issues`), `RoutingIssue::MonitorFeedsOutput` in
  `crates/domain/src/audio_routing/validate.rs`;
  `crates/application/src/services/audio_plan/outputs.rs`
  (`output_taps`, `StreamAudio`, `add_stream_outputs`,
  `StreamAudio::audio_selection`);
  `crates/application/src/services/streaming/audio.rs`
  (`AudioSelection`, the lane's renumbering),
  `StreamingService::start_routed`.
- **Supersedes / superseded by:** none.

## Context

The routing document already named a route for every output: the
Monitor bus, the recorded tracks, the streaming mix, a VOD track and one
mix per destination (`Routes`, ADR-0021). The engine already rendered a
destination node per destination mix. Three things were missing:

1. Nothing kept monitoring apart. Solo replaces what a Monitor bus hears
   (ADR-0021), and a Monitor bus's fader is a listening level; a Monitor
   bus connected into a recorded track, or chosen as the streaming mix,
   would let a solo or the listening level change what is recorded or
   streamed.
2. Nothing said which engine tap each output reads, nor planned the
   encoded tracks a stream needs for its destinations and for VOD.
   ADR-0075 left it open: "every destination gets the same track".
3. Every destination of a stream published the same layout. The lanes
   had no way to publish a different audio track per destination.

## Decision

### 1. Outputs and the mix each one reads (domain)

`Routes::outputs` lists every output with a route and the mix it reads:
monitoring (its Monitor bus), each recorded track in file order, the
streaming mix, the VOD track, then each destination with a mix of its
own. A destination's mix is either a bus or track it follows, read as
that mix itself, or a custom mix of inputs, read as its destination
node. `Routes::destination_output` gives any destination its mix: its
own, or the streaming mix.

### 2. Monitoring stays apart

`separation_issues` reports `MonitorFeedsOutput { bus, output }` for
each Monitor bus that feeds, directly or through other nodes, a recorded
track, the streaming mix, the VOD track or a destination mix. A Monitor
bus may hear anything. A custom destination mix reads inputs only, which
nothing feeds, so it can never hear a Monitor bus. With this rule, solo,
the monitor's fader, mute and effects can change nothing but monitoring.

The rule is checked apart from `validate`, as `encoding_issues` is
(ADR-0081). A routing file that fails `validate` is set aside as corrupt
when it loads, so a rule inside `validate` would discard a saved routing
that breaks it; this one is meant for the editor to refuse the edit that
would break it, while a saved routing that already does still loads and
runs.

### 3. One tap per mix, and the stream's tracks

`output_taps` gives each output its engine tap. Two outputs that read
the same mix share one tap, so one encoder serves both. A destination
that follows a bus or track reads that tap rather than its destination
node: the samples are the same, bit for bit, and a recorded track
followed by a destination is encoded once.

`add_stream_outputs` adds to a recording plan what a stream needs after
the recorded tracks: the streaming mix (as ADR-0075 chooses it), each
destination's own mix and the VOD track, each encoded once (AAC,
160 kbit/s for a mix that is not recorded). `StreamAudio` lists the plan
tracks the stream carries, the streaming mix first, and what each
destination publishes: its own mix first, then the VOD track. A mix of
more than two channels, or one with no room left in the plan, falls back
to the streaming mix.

### 4. Each destination publishes its own tracks

`StreamingService::start_routed` takes an `AudioSelection`: for each
destination, the stream layout's audio tracks it publishes, in order. A
destination's connection, the transport's checks and the platform gate
see a layout of the video and those tracks only, numbered from 0. Its
lane renumbers each packet of a selected track and leaves out the other
tracks before they reach its queue; this costs no allocation and no wait
on the producer. `start` and `start_gated` keep the whole layout for
every destination. A selection of a track the layout lacks, or of one
track twice, is refused before anything starts.

### 5. VOD where the platform supports it

The VOD track is the destination's second track. A transport carries as
many of a destination's tracks as it can, from the first, so a
destination whose transport carries one audio track publishes its own
mix alone. The RTMP transport carries one track today, so no platform
receives the VOD track yet; it needs a transport that carries a second
audio track.

## Consequences

- A routing that sends a Monitor bus into anything that leaves the
  program can be refused with the bus and the output named; a saved
  routing that does so still loads.
- Each destination can stream a mix of its own with the VOD track
  beside it, through any transport that carries two audio tracks.
- Each extra mix costs an engine tap and an AAC encoder while the
  pipeline runs. `add_stream_outputs` keeps a plan within the 32 tracks
  of ADR-0022, but the engine opens 16 taps by default
  (`AudioEngineConfig::max_taps`): a plan past that fails to open its
  taps and the pipeline starts without sound, as ADR-0075 does for any
  audio that does not open.

### Not done yet

- `AudioRoutingService` does not yet refuse an edit that
  `separation_issues` reports, and no screen shows it.
- The program pipeline (`ProgramAudio`, the fan-out) still streams one
  track: it does not yet encode the tracks of `StreamAudio` nor push
  them under their stream indices, and Go Live does not yet call
  `start_routed` with the pipeline's selection. `AppAudio` still builds
  the program's audio with `add_stream`.
- The engine has no playback output: the Monitor bus is rendered and
  tapped but not played on a device (ADR-0113).
- No transport carries a second audio track, so the VOD track reaches
  no platform.

## Verification

- `crates/domain/src/audio_routing/outputs.rs`: the outputs of a routing
  with every kind; a Monitor bus feeding a recorded and VOD track and a
  destination through an Aux bus is reported for each, and as the
  streaming mix, while the routing still validates; a custom destination
  mix never hears one.
- `crates/application/src/services/audio_plan/outputs.rs`: the tap of
  every output; five destinations over a stream of five tracks (the
  Master bus, a custom mix, an Aux bus, two recorded tracks), each mix
  encoded once and each destination publishing its mix then the VOD
  track; a VOD track published once by the destination that streams it;
  a 5.1 destination mix falling back to the streaming mix.
- `crates/application/src/services/streaming/tests.rs`: two destinations
  over a transport that carries two tracks publish their own layouts
  (bitrates 96 and 128, and 160 and 128 kbit/s) and receive their own
  mix as track 0 and the VOD track as track 1; over a transport that
  carries one track each receives its own mix alone; a selection of a
  missing track is refused before any connection; from a routing
  document through `add_stream_outputs` and `audio_selection` to the
  lanes, a destination with its own mix, one following a track and one
  with none each receive their own mix as track 0 and the VOD track as
  track 1.
- `crates/audio/tests/output_mixes.rs`, through the offline engine over
  simulated devices: one routing with monitoring, six recorded tracks,
  the streaming mix, a VOD track and two destination mixes. Each of the
  12 output taps is bit-identical, over 100 blocks, to the plan reduced
  to what that output hears rendered by a second engine, and every
  output is within 3.7e-8 of the `f64` reference render of the whole
  plan. The Aux bus at half gain, muted, or behind a 10 ms delay changes
  its two outputs as set (half within 1e-7, exact silence, the plain
  signal 480 samples late bit for bit) and leaves the 10 others
  bit-identical; the Monitor bus's fader, delay and mute leave the 11
  others bit-identical.
- Not verified: a stream with several audio tracks to a real platform or
  server; the app's Go Live with per-destination mixes (not wired).
