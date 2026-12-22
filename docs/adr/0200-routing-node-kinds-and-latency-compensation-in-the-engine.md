# ADR-0200: Routing node kinds, and latency compensation run by the engine

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.1x (real-time routing graph engine, the node
  kinds of `docs/specs/advanced-audio-routing-engine.md` section 3);
  ADR-0021 (the routing model and graph engine, whose open question 4
  asked for sidechain and conditional nodes), ADR-0071 (effect chains
  and their latency), ADR-0112 (graphs checked before the mixer, fades
  of dropped nodes), ADR-0156 (the latency compensation planner).
- **Code:** `crates/application/src/ports/audio_engine.rs` (`NodeKind`,
  `AudioEnginePort::set_condition`),
  `crates/application/src/ports/audio_engine/node_kinds.rs`
  (`RoutingCondition`, the rules of the new kinds);
  `crates/audio/src/control/latency.rs` (`compensate`),
  `crates/audio/src/graph/compile.rs` (`Delays`, conditional gates),
  `crates/audio/src/graph/compiled.rs` (`DelayLine`, `adopt_lines`,
  sidechain keys), `crates/audio/src/effects/compressor.rs`
  (`Compressor::set_key`); tests in
  `crates/audio/tests/node_kinds_latency.rs`,
  `crates/audio/tests/node_kinds_no_alloc.rs` and
  `crates/application/src/ports/audio_engine/node_kinds/tests.rs`.
- **Supersedes / superseded by:** none.

## Context

The audit of section 6 (`docs/progress/audio-status.md`, 6.1x) found two
gaps in the graph engine:

- the specification lists channel splitters and mergers, audio
  splitters and mergers, sidechain inputs, conditional routing nodes,
  network audio sources and physical and virtual outputs; the engine's
  `NodeKind` had inputs, buses, tracks, destination mixes, gain, balance
  and channel maps only;
- ADR-0156's planner computed the delay every connection needs so that
  paths of different latencies (a voice through a lookahead limiter, a
  dry music bed) meet aligned, but the engine did not run them: a bus
  summing two such paths comb-filtered, and tracks recorded side by side
  were off by a constant number of samples.

## Decision

### 1. Node kinds in the engine port

`NodeKind` gains, all on processor keys:

- **`Splitter`**: a channel splitter. It is a fader; every connection
  out of it carries an explicit channel map, and no two of them read the
  same channel (left to one track, right to another).
- **`Merger`**: a channel merger. It is a fader; every connection into
  it carries an explicit map, and no two of them write the same channel
  (one microphone on the left, one on the right).
- **`Sidechain { target }`**: a sidechain input. What is connected to
  it, after its fader, is the key the compressors of `target`'s effect
  chain detect in place of `target`'s own signal: the voice ducks the
  music. It feeds no other node; it renders before its target (an
  ordering edge counted by validation, loop detection and the
  compiler's render order; the latency planner carries no latency along
  it); one per target.
- **`Conditional { condition, pass_when }`**: a gate after the fader
  that passes while a `RoutingCondition` (`Recording`, `Live`) has the
  value `pass_when`, and silences the signal otherwise. The engine is
  told the conditions with `AudioEnginePort::set_condition`; each
  condition starts false. The gate is a parameter slot ramped over one
  block, so a condition that changes moves a gain, not the graph.
- **`NetworkInput`, `PhysicalOutput`, `VirtualOutput`**: modelled, and
  refused by `GraphPlan::validate` with "not available yet". Receiving
  audio from the network and rendering to devices are other work
  (ADR-0199 plays the Monitor bus on a device).

The routing nodes "audio splitter" and "audio merger" of the
specification need no kind of their own: any node already feeds many
nodes and sums many connections (ADR-0021).

Splitters, mergers and sidechain inputs render as faders, and a
conditional node as a fader and a gate: no new per-sample work beyond a
multiply, and nothing allocated on the mixer thread.

### 2. The compressor's sidechain key

A node keyed by a sidechain input hands that input's post-fader signal
to its chain before the chain runs, as one peak per frame (the
compressor's detector links channels on their peak, so this is all it
reads). `EffectChain::set_sidechain` copies the 480 peaks into a buffer
each compressor sized when it was prepared; a chain fading in over the
one it replaces passes the key to both. Without a sidechain, every
block clears the key and the compressor detects its own input again.
Only compressors are keyed; a gate keyed by a sidechain is left for
later.

### 3. Latency compensation as delay lines

Before compiling a graph, the control thread runs the planner with the
latency of every effect chain the engine runs
(`control/latency.rs`):

- each connection gets the planner's delay;
- the **outputs**, every track and destination mix, are padded to the
  slowest of them (`LatencyPlan::align`). Buses, the Monitor bus among
  them, are never padded: they should be heard as early as they can.

The compiler stores the delay in each connection and the padding in
each node; `CompiledGraph` allocates, on the control thread, one planar
ring of `delay + 480` samples per channel for each. At render, a delayed
connection writes its source block into its ring and mixes the block
read `delay` samples back. A padded output writes a delayed copy of its
post-fader signal beside the arena, and that copy is what its taps read
(`CompiledGraph::post`); its meter and the nodes it feeds read the
signal as it is. So a track that a destination mix follows feeds the
mix unpadded, the mix is padded once itself, and the planner's figures
hold for every path. The ring hears every block, muted or not, so a
connection unmuted later plays what was sent then.

A connection's delay is part of its identity: when it changes, the
connection is a new one that ramps in while the old one, with its own
ring, ramps out (ADR-0112's ghosts). A node's padding is not: its fader
is kept and its ring is new.

**Lines kept across graphs.** The compiler records, for every delayed
connection and padded node of a new graph, the index of the same one
(same identity, same delay, same channels) in the graph it follows. At
the swap the mixer exchanges the two rings (`adopt_lines`), which moves
boxes and copies nothing; the old graph leaves with the new graph's
silent rings and is dropped on the control thread as before. A graph
only adopts from the generation it was built to follow, so a mismatch
can never hand it the wrong ring.

**Bounds.** No ring is longer than one second (the planner's
`MAX_COMPENSATION_FRAMES`), and a graph holds at most 4 Mi samples of
ring (16 MiB): the compiled-graph check refuses more. A plan whose
delays the planner refuses is refused with its message; the running
graph keeps playing. A chain set later through the engine's own
interface (`set_effect_chain`) whose latency differs compiles the
running graph again, so the delays follow it.

The engine reports what runs: `AudioEngine::path_latency(node)` and
`AudioEngine::output_latency()`.

## Options considered

- **Delay lines owned by the mixer, outside the graph, keyed like the
  effect chains.** Keeps a ring across any change, but needs a second
  pool of slots and commands to create and drop rings; the exchange at
  the swap gives the same continuity for every kept connection.
- **Copying ring contents into the new graph at the swap.** Simple, but
  up to megabytes copied on the mixer thread in one block.
- **A sidechain flag on connections.** Would change `ConnectionPlan`,
  which every routing test builds by hand, and a connection that carries
  no audio is harder to show in the editor than a node.
- **Conditional nodes as new graphs on every change.** A condition flips
  when a recording starts; a parameter ramp is cheaper and cannot fail.

## Consequences

- A bus summing paths of different latencies no longer comb-filters, and
  recorded tracks line up to the sample:
  `parallel_paths_into_a_bus_meet_aligned_to_the_sample` measures the
  lag of the summed signal (240 samples, and one sample off already
  shows), `tracks_side_by_side_are_padded_to_the_slowest_one` the padded
  track bit for bit,
  `a_track_a_destination_follows_is_padded_for_its_taps_only` a track
  and the destination mix following it, and
  `a_delay_line_kept_by_a_new_graph_plays_on_bit_for_bit` the ring kept
  across a new graph.
- Every output now leaves with the latency of the slowest one: a mix
  with a 5 ms limiter on one track delays every track by 5 ms. The
  timestamps the taps put on their frames are **not** moved back by that
  latency, so audio is that much later than the video; before, only the
  processed tracks were. Moving the timestamps (ADR-0156 says the
  timestamps "are moved back") is left for later: it must not make a
  tap's timeline step back when a new plan changes the latency.
- The sidechain key path is not latency-compensated against its target:
  a key arriving later than the target's audio ducks slightly late.
- The connection delays also align the paths into the Monitor bus, so a
  dry input reaches it as late as the slowest path into it (a
  noise-suppressed microphone makes every input 512 samples later
  there). The Monitor path latency reported in Settings
  (`monitor_path_latencies`, ADR-0113) still counts only the chains on
  each input's own route, so it understated that delay. Since ADR-0285,
  `AudioEngine::monitor_latencies`, which Settings > Audio reports,
  raises each path to the Monitor bus's compensated latency.
- A refusal by the planner or by the line budget comes at the end of
  `apply`, after the sources and chains of the new plan were already
  set: the running graph keeps playing, but with them.
- When a connection's delay changes, the new connection starts from a
  silent ring while the old one ramps out over one block; that
  transient is not measured by a test.
- The routing document, its storage, the node editor and the matrix do
  not offer the new kinds yet: they exist in the engine port, so a plan
  can carry them, but a user cannot place one. Nothing in the app calls
  `set_condition` yet (the recording and Go Live paths belong to other
  lanes).
- Not tried on a real device or in the app's window; every test runs on
  simulated devices with the manual driver.
