# ADR-0021: Audio routing model and graph engine

- **Status:** accepted
- **Date:** 2026-12-12
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.1a to 6.1j, 6.1o, 6.1p, 6.1q, 6.1u, 6.1v,
  6.1x and 6.1z (model only); `docs/specs/advanced-audio-routing-engine.md`
  (owner specification, received truncated inside section 6). Domain in
  `crates/domain/src/audio_routing/`; ports in
  `crates/application/src/ports/audio_engine.rs` and
  `crates/application/src/ports/audio_routing.rs`; services in
  `crates/application/src/services/audio_plan.rs`, `audio_routing.rs`
  and `destination_audio_sync.rs`; engine in `crates/audio/src/graph/`,
  `crates/audio/src/rt/params.rs`, `crates/audio/src/rt/ramp.rs` and
  `crates/audio/src/meters.rs`; persistence in
  `crates/storage/src/audio_routing.rs`. Builds on
  [ADR-0002](0002-hexagonal-architecture.md) (layers),
  [ADR-0014](0014-destinations-platform-catalog-and-credential-storage.md)
  (JSON files, destinations),
  [ADR-0019](0019-real-time-audio-engine-and-threading.md) (engine,
  threads, real-time rules) and
  [ADR-0020](0020-audio-video-sync-and-drift-correction.md) (sources on
  the media clock). Multitrack encoding and muxing follow in ADR-0022.
- **Supersedes / superseded by:** none. Amends ADR-0019: the fixed mix
  (every source into the master, track 1 = master) is replaced by a
  graph, taps and meters exist for every bus, track and destination
  node, and taps deliver their node's channel layout.
- **Amended by:** ADR-0081 (7.1 folds to 5.1 with each back at unity,
  owner choice of 2026-12-21); ADR-0112 (a removed node fades out
  instead of stopping without a ramp); ADR-0200 (splitter, merger,
  sidechain and conditional nodes; network inputs and device outputs
  refused as not available yet; latency compensation run as delay
  lines).

## Context

ADR-0019 mixes every source into one master and calls it track 1.
Recording six tracks, a separate stream mix, a mix per streaming
destination, a monitor mix and solo all need a routing graph: inputs,
buses, processors and tracks joined by connections with their own gain,
tap point and channel map. The owner specification asks for a node
editor over that graph, a Simple mode over the same model, and "never
allow an invalid routing graph to compromise the active audio engine".

Forces:

- **The mixer is real time** (ADR-0019): no allocation, lock, blocking
  call or log on the mixer thread. A graph that changes while the
  engine runs must be built elsewhere and handed over whole.
- **Changes must not click.** Moving a source between tracks, muting a
  send or changing a fader while recording must not put a step in the
  waveform; the result must be predictable enough to test against an
  offline render.
- **The routing is a user document.** It is edited, undone, saved,
  exported as a preset and loaded on another machine where some devices
  do not exist. Its identifiers must stay stable across all of that
  (6.1p).
- **Layers** (ADR-0002): the domain has no serde and no engine types;
  the engine knows nothing of documents, presets or the editor.
- **The specification is incomplete**: it ends inside section 6, so
  Simple mode and everything after it are open (listed below).

## Decision

### Domain: the routing document

`openrecord_domain::audio_routing` holds a plain-data
`RoutingDocument`:

- **Inputs** (desktop audio, a loopback or capture endpoint, the default
  microphone; reserved kinds for an application, a scene source, a media
  file and a plugin), **tracks** (name, colour, mono, stereo, 5.1 or 7.1,
  language, metadata), **buses** (Master, Submix, Group, Aux, Monitor)
  and **processors** (gain, stereo balance, channel map). Inputs, buses
  and tracks have a strip: linear gain in `0..=15.85` (+24 dB), mute,
  solo.
- **Connections** from a node to a node, each with a gain, a mute, a tap
  point (pre- or post-fader) and an optional channel map; without one,
  the default conversion between the two layouts applies.
- **Routes**: recorded tracks with their encoding (AAC-LC, bitrate),
  the default playback track, the streaming mix, the VOD track, the
  monitoring bus and device, and per-destination mixes (follow a bus or
  track, or a custom list of inputs with gain, mute and tap point).
- **Editor layout**: node positions, visual groups, viewport.

Identifiers come from one counter in the document and are never
reused. `validate` returns a `ValidatedRouting` or every issue found:
unique identifiers below the counter, limits (32 tracks, 64 inputs, 256
nodes, 1024 connections, 64 destination mixes, 64 presets), names,
gains, existing references, at most one connection between the same two
nodes, channel routes inside both layouts, no feedback loop (with its
path), at most one Master bus, at least one recorded track, routes that
exist. Edits are `RoutingCommand`s whose `apply` returns
the inverse command (undo and redo); removing a node also removes its
connections, routes, mixes, positions and group memberships. The
`RoutingMatrix` (inputs × tracks, direct and indirect cells) is the
Simple-mode view; `matrix_cell_command` turns a checkbox into a command.
`RoutingPreset` captures a document without its destination mixes.

The default document has six stereo tracks, all recorded (AAC-LC,
160 kbit/s), Desktop Audio into a stereo Master bus, the Master bus into
track 1 (the default playback track) and streamed. No microphone is
ever added by default.

### Signal semantics

- A node's **pre-fader** signal is the sum of its incoming connections
  (an input node: its source's block). Its **post-fader** signal is the
  pre-fader signal times its gain, then its processing (balance or
  channel matrix); silence when muted. Mute therefore only affects
  post-fader sends.
- A connection reads the pre- or post-fader signal of its source,
  converts the channels (its map, or the default conversion), applies
  its gain (zero when muted) and adds into its destination.
- Default conversions: identity; mono to stereo duplicates; stereo to
  mono at 0.5 per side; mono to 5.1 and 7.1 goes to the centre; stereo
  to 5.1 and 7.1 goes to the fronts; 5.1 and 7.1 to stereo keep the
  fronts at unity and add centre, backs and sides at −3 dB (LFE
  dropped); 5.1 and 7.1 to mono go through stereo; 5.1 to 7.1 is the
  identity on the first six channels; 7.1 to 5.1 folds back and side
  into the backs at −3 dB. *Amended by ADR-0081 (owner choice,
  2026-12-21):* 7.1 to 5.1 keeps each back at unity and adds its side at
  −3 dB, as FFmpeg does, so 5.1 through a 7.1 node comes back unchanged.
- **Solo** is after-fader listen on Monitor buses only: while anything
  is soloed, each Monitor bus hears exactly the soloed nodes, post-fader,
  at unity. Recorded, streamed and destination mixes never change.
- **The engine never clips or limits.** Levels above full scale pass
  through; meters report them.
- Inputs of a reserved kind get a node without a source: silent until
  their capture exists. An input whose device is absent stays in the
  document and is reconnected when the device returns (ADR-0019).

### Application: from document to plan

`MixPlan` gains an optional `GraphPlan`: nodes (`NodeKey` = input,
bus, track, destination or processor; kind; layout; gain; mute) and
connections (from, to, tap, gain, mute, map). `None` keeps the
ADR-0019 behaviour through `GraphPlan::default_for` (every source into
a Master bus, the Master bus into track 1). `GraphPlan::validate`
repeats the structural checks on the engine side (it is a port, other
callers exist) and returns the topological order; `AudioEnginePort::apply`
rejects an invalid plan before anything reaches the mixer.

`build_plan` turns a `ValidatedRouting` into a plan: a source per
device input (key = input identifier, trim at unity), a node per input,
bus, track and processor, a stereo destination node per destination
mix, and solo applied to the Monitor buses.

`AudioRoutingService` owns the applied document, a draft and the
undo/redo history (100 steps). A valid edit is persisted first, then
kept in memory, then sent to the engine; an invalid edit stays in the
draft with its issues and touches nothing else. It also saves, renames,
deletes, applies, exports and imports presets through the
`AudioRoutingRepository` and `AudioPresetCodec` ports; an imported
preset whose identifier is taken gets a new one. `RoutingAwareDestinations`
decorates the destination repository so that removing a destination
removes its mix, and drops mixes of destinations that no longer exist.

### Engine: compiled graph and atomic swap

On the control thread, `GraphCompiler` turns a validated plan into a
`CompiledGraph`: nodes in topological order, each with its pre- and
post-fader buffers in one preallocated arena, connections with their
channel routes, and one slot per fader, connection gain and balance in a
shared `ParamBank` of atomic `f32`s (27,648 slots, preallocated). The
mixer receives the graph through the command ring, swaps it in at a
block boundary, and sends the old one back on the garbage ring
(ADR-0019). At most one graph is swapped per block, so every graph
renders at least once; commands after a swap in the same batch still
apply.

Between two graphs:

- a node with the same key, operation and channel counts keeps its
  slots; a connection with the same endpoints, tap, channel counts and
  routes keeps its slot. Their gains ramp over one block from where
  they were to the new target: `g(n) = g0 + (g1 − g0)(n + 1)/480`;
- a new connection ramps in from 0; a new node starts at its target;
- a removed connection between two remaining nodes stays in the new
  graph for one block as a *ghost* whose target is 0, so it ramps out.
  The compiler orders the new graph with those old connections as extra
  edges; if they would make a loop, the connection is cut instead;
- a removed node stops at the block boundary, without a ramp;
- a plan that only changes gains, mutes or balances builds no graph: the
  compiler writes the targets into the parameter bank and the mixer
  ramps to them at its next block;
- a slot dropped by a graph is reused only after the mixer has applied
  that graph, so a ramp never reads another node's value.

A gain at unity that does not change is an exact copy, so the default
graph mixes bit for bit like ADR-0019.

### Meters and taps

Every input, bus, track and destination node has a meter (processors do
not): peak, RMS and samples at or above full scale per channel,
measured on its post-fader signal and read lock-free as before
(ADR-0019). Meter slots follow nodes between graphs like parameter
slots; a slot given to another node starts over for every reader. The
energy counters may wrap after hours at high level; readers take the
wrapping difference.

`TapId` gains `Bus` and `Destination`. A tap delivers its node's
post-fader signal in the node's own layout (fixed when the tap opens),
and silence on its timeline if the node disappears.

### Persistence

`JsonAudioRoutingRepository` stores the document and the presets in
`audio-routing.json` in the configuration directory (format
`openrecord.audio-routing`, version 1; version 2 adds effect chains,
ADR-0071; version 3 adds the pan of every strip, ADR-0074), with the
rules of ADR-0014:
atomic writes, nothing created on open, a corrupt file (including one
whose routing does not validate) set aside and the default used, a newer
version neither read nor written, one instance per path. A state that
would not read back identical (an invalid document, a number that is
not finite) is refused before anything is written. Devices are stored
by endpoint identifier and friendly name, so an absent device loads as
an offline input. `JsonAudioPresetCodec` exports one preset per file
(format `openrecord.audio-routing-preset`, version 1, then 2 with the
routing document's effect chains, then 3 with its pans).

The desktop composition root opens the routing file when the
destination list is the saved one, and wraps the destination port in
`RoutingAwareDestinations`. No audio engine runs in the desktop
application yet, so the routing is not sent anywhere.

## Options considered

### Recompute the whole mix from the plan on the mixer thread

Have the mixer walk the plan directly and allocate what it needs.

- Pros: no compiler, no slots.
- Cons: allocates and sorts on the real-time thread; an invalid plan
  could reach it. Rejected by ADR-0019's rules.

### Lock-protected graph shared with the control thread

- Pros: simple to write.
- Cons: the mixer could wait on the control thread (priority
  inversion). Rejected.

### Swap without ramps

Swap graphs at block boundaries and accept steps.

- Pros: simpler compiler.
- Cons: moving a −6 dBFS tone between tracks leaves a step of up to
  half full scale on both tracks; muting a send clicks. Rejected; the
  test below measures the ramped version.

### Cross-fade the whole old graph into the new one

Render both graphs for one block and fade between their outputs.

- Pros: covers every change, including removed nodes and channel-map
  coefficients.
- Cons: doubles the cost of every change block and keeps two arenas;
  feedback-free node identity gives the same result for the common
  edits (gains, connections, tap points). Not now; removed nodes and
  channel-map coefficients are the remaining steps (see Consequences).

### Store the routing in the settings file

- Pros: one file.
- Cons: the settings file does not exist yet; routing has presets,
  exports and its own size. A file of its own follows the ADR-0014
  pattern.

## Consequences

- Six tracks, a stream mix, destination mixes and a monitor mix can be
  routed today; the engine renders them without allocation and checks
  every plan before it reaches the mixer.
- Contract changes, recorded here for other tracks:
  - additions to the engine port: `GraphPlan`, `NodeKey`, `NodeKind`,
    `NodePlan`, `ConnectionPlan`, `GraphMetrics`, `TapId::Bus`,
    `TapId::Destination`, `MeterTarget::Bus`, `MeterTarget::Track`,
    `MeterTarget::Destination` (both enums are `#[non_exhaustive]`);
  - new public fields, which break struct literals and exhaustive
    destructuring outside the defining crate: `MixPlan.graph` (literals
    add `graph: None`), `AudioEngineMetrics.graph` and
    `AudioEngineMetrics.preallocated_bytes`;
  - signature changes inside `openrecord-audio`: `TapReader::new` takes
    the tap's layout, `MeterBank` is addressed per slot (`activate`,
    `deactivate`, `write`), `ManualDriver::master` returns a planar view.
    No crate outside `crates/audio` uses them (checked by search; the
    other crates that use the engine port, `openrecord-tests` among
    them, were linted with all targets).
- Known limits:
  - parameter writes are atomic per slot, not per plan: when one plan
    changes several gains, a block may start with some of the new
    targets and not yet the others; all are reached by the end of the
    next block;
  - a removed node stops at the block boundary; mute it first (a ramp)
    to remove it silently;
  - a change of a channel-map processor's coefficients takes effect at
    the block boundary without a ramp (a connection's own map change is
    a new connection, so it cross-fades);
  - the peak of a meter is reset by whichever reader reads it, as in
    ADR-0019: one reader per meter source is expected;
  - track bitrates are not checked against an encoder (ADR-0022);
  - there is no test-tone input: the specification's input list has
    none, and the simulated devices of the tests play that role;
  - inputs of the reserved kinds are silent; there is no physical or
    virtual output node, no effect beyond gain, balance and channel
    map, and no sidechain or conditional node;
  - the routing is not yet driven by the desktop application (no engine
    runs there) and has no editor (6.1y) or matrix UI (6.1a).
- Follow-up: ADR-0022 (multitrack encoding and muxing from the track
  taps), the editor and Simple mode once the specification is complete.

### Open questions (the specification stops inside section 6)

1. **Simple mode**: which controls (the text ends at "checkboxes,
   dropdowns"); how edits that the matrix cannot show (processors,
   buses between tracks, pre-fader sends, channel maps) appear there;
   whether switching modes is free in both directions; whether undo
   spans both modes.
2. **Everything after section 6** is pending: acceptance criteria,
   limits, platform scope, performance targets, persistence
   expectations.
3. **Processing nodes**: which of equalizer, compressor, limiter, noise
   gate, expander, noise suppression, reverb and delay come first; their
   algorithms; latency compensation between paths with different
   processing; where "pre-effects and post-effects routing" taps sit
   once effects exist.
4. **Sidechain inputs and conditional routing nodes**: semantics (key
   input only, or audio too; conditions on what: scene, recording state,
   level?).
5. **Replay buffer audio tracks**: same tracks as the recording, or a
   separate route.
6. **Physical, virtual and headphone outputs**: rendering to devices,
   and feedback prevention when the monitored output is also captured
   by a loopback input.
7. **Application, game, browser and communication audio**: per-process
   loopback capture and its platform support.
8. **VST3 and CLAP**: hosting, sandboxing and licensing (the VST3 SDK's
   terms in particular).
9. **Groups**: the editor's node groups are visual only; the Group bus
   kind is a mixing bus. Whether a visual group should also mix.
10. **Track count**: the model allows 32 tracks; the real limit per
    container and codec (MP4, MKV, MOV, WebM) is ADR-0022's to set.
11. **Network audio sources, capture cards and virtual devices**:
    whether they are device inputs or kinds of their own.
12. **Per-destination mixes**: whether a destination may carry more
    than one audio track (multitrack streaming), and the limit on mixes.

## Compliance and license notes

No new crate: `Cargo.lock` and every `Cargo.toml` are unchanged since
the start of this work (`serde` and `serde_json` were already
dependencies of `openrecord-storage`). Nothing was downloaded. No unsafe
code was added to library crates; the two counting allocators are in
test files (`no_alloc.rs`, `bench_mix.rs`), each unsafe block with a
`SAFETY` comment.

## Verification

Windows 11 Pro 10.0.26300, rustc 1.100.1, AMD Ryzen 7 7800X3D.

- `cargo test -p openrecord-domain`: 46 passed (24 routing tests:
  validation issues including a feedback loop with its path, commands
  and their inverses, matrix, presets, defaults).
- `cargo test -p openrecord-application`: 78 passed (plan builder, solo,
  destination mixes; service: persist-then-apply, invalid drafts,
  undo/redo, presets, destination removal and reconciliation).
- `cargo test -p openrecord-storage`: 52 passed (format round trip of
  every item kind, corrupt and newer files, refused non-finite states,
  path claim, preset export and import through the service with an
  identifier collision, an absent device kept).
- `cargo test -p openrecord-audio`: lib 62 passed; `graph_swap` 5,
  `routing_scenarios` 5, `clipping_meters` 2, `hotplug` 1, `no_alloc` 1,
  `drift_sim` 24, `engine_fake` 8 passed. As printed:
  - `graph_swap` compares every node of every block with an offline
    renderer written separately (f64, recursive, dense matrices)
    through gain-only updates, a track move, new mono and 5.1 tracks,
    balance and channel-map processors, a removed bus and a pre/post
    tap change: "compared 283 node blocks; largest difference
    9.867366712601466e-8" (bound 1e-6). Moving a −6 dBFS 1 kHz tone
    from track 1 to track 2: "largest step: track 1 0.0654, track 2
    0.0654" (the tone's own largest step is 0.0656; bound 0.07). The
    default graph equals the sum of the sources bit for bit. A feedback
    loop is refused and the running graph keeps playing unchanged. Two
    structural plans sent before a block are swapped one block apart
    ("back-to-back swaps, largest step: track 1 0.0654, track 2
    0.0654").
  - `clipping_meters`: an input at +6 dB on a full-scale sine reads
    "peak_dbfs: [6.0206, 6.0206 …], rms_dbfs: [3.0103, 3.0103 …],
    clipped_samples: 6800, blocks: 10"; the track carries 2.0 unchanged;
    a full-scale sine reads 0.0 dB peak and −3.0103 dB RMS.
  - `hotplug`: a removed endpoint plays out what it had buffered
    ("blocks of B played after the loss: 3"), then its input is silent
    while the other input continues bit-exact, without a graph rebuild;
    it returns when the endpoint comes back; the track tap delivered
    302 consecutive blocks.
  - `no_alloc`: 10,000 blocks with a routing change every 10 blocks and
    meter reads: "armed blocks: 10000, allocations: 0, deallocations:
    0 …", "routing changes: 1000, graph swaps: 752, parameter updates:
    251, graph bytes: 31116, preallocated bytes: 507904".
- Mix cost per 10 ms block (`bench_mix`, release, 60,000 blocks, three
  runs): median 74.9 to 76.4 µs with 1 track, 97.6 to 99.0 µs with 16;
  p95 125 to 162 µs; no allocation in the timed blocks. Full table in
  [benchmarks](../benchmarks.md).
- `cargo run -p xtask -- check-architecture`: passed.

### Not verified

- Routing on real devices (all tests use the fake backend and simulated
  devices), the mixer thread at its real priority, Linux and macOS.
- Routing changes racing the threaded mixer: every routing test drives
  the engine block by block through `ManualDriver`; `apply` concurrent
  with the `openrecord-audio-mixer` thread is not exercised.
- The desktop wiring was compiled and linted, not run.
- The editor and the matrix UI do not exist yet. Multitrack recording
  came later, with ADR-0022.

## References

- Owner specification: `docs/specs/advanced-audio-routing-engine.md`.
- [ADR-0014](0014-destinations-platform-catalog-and-credential-storage.md)
  for the file rules, [ADR-0019](0019-real-time-audio-engine-and-threading.md)
  for the real-time rules.

## Revisions

- 2026-12-23: a valid edit that cannot be written, as on a full disk,
  now reaches the engine all the same. The mixer kept the edit in its
  draft and showed it: a microphone muted while live looked muted and was
  still heard. The service keeps why the write failed, the views say that
  the change is not saved, and the next edit writes everything. The
  presets, the editor's view and the removal of a destination's mix are
  still refused when they cannot be written.
