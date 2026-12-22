# ADR-0112: Graph validation and fading out removed nodes

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.1x (real-time routing graph engine);
  `docs/specs/advanced-audio-routing-engine.md` sections 1 to 4;
  ADR-0019 (the real-time engine, the command and garbage rings),
  ADR-0021 (the routing graph, its compiled form and the swap between
  two graphs).
- **Amends:** ADR-0021, "a removed node stops at the block boundary,
  without a ramp".
- **Code:** `GraphPlan::validate` in
  `crates/application/src/ports/audio_engine.rs`; the connection route
  check in `crates/domain/src/audio_routing/validate.rs`;
  `crates/audio/src/graph/check.rs`; `GraphCompiler::fade_graph` and
  `Compiled::Faded` in `crates/audio/src/graph/compile.rs`; `install` in
  `crates/audio/src/control.rs`. Tests: `crates/audio/tests/graph_validation.rs`,
  `graph_crossfade.rs`, `graph_fade_no_alloc.rs`, and the fade block in
  the reference renderer of `crates/audio/tests/support/reference_render.rs`
  that `graph_swap.rs` compares against.

## Context

The owner specification asks that an invalid routing graph never
compromise the running engine, with feedback loops detected and clear
errors for incompatible connections, and that routing changes do not
disturb the audio. Three gaps were found while checking the engine
against that:

1. `GraphPlan::validate` checked a connection's explicit channel routes
   against the source node's output layout whatever the tap point, while
   the engine reads the node's input layout before its fader. A
   pre-fader send from a stereo-to-5.1 channel map with a route from
   channel 4 passed, and the block render then sliced past the two
   channels it read: a panic on the mixer thread (reproduced before the
   fix: "range start index 1920 out of range for slice of length 960").
2. The refusals named less than they could: a feedback loop listed every
   node Kahn's sort left over, which includes the nodes the loop feeds;
   a connection to a missing node did not say which node was missing.
3. ADR-0021 lets a removed node stop at the block boundary. A node that
   carries sound into a node that remains (a submix removed, a processor
   taken off a path, a bus changed from stereo to mono, which is a new
   node to the compiler) therefore steps from full level to silence in
   one sample: a step of 0.497 on a −6 dBFS tone, measured by
   `graph_crossfade.rs` before this change. A track changed from stereo
   to mono steps the same way at its own output, which its tap reads. The existing click test
   moved a 1 kHz tone, whose period divides the 480-sample block, so
   every block boundary fell where the tone crossed zero and such a step
   could not show; the new tests use 925 Hz and switch at four phases.

## Decision

### Validation names what is wrong

`GraphPlan::validate` keeps its signature and its checks, with:

- a connection's explicit routes checked against the signal it taps:
  the source node's input layout before its fader, its output layout
  after;
- a missing node named: `connection bus-10 -> track-9: node track-9 does
  not exist`; a pre-fader connection marked as such in every message;
- a feedback loop reported as the loop itself, in signal order, from
  its node listed first and back to it: `feedback loop: bus-3 ->
  processor-4 -> bus-2 -> bus-3`. Nodes the loop feeds are not on it.
  The loop is found as in the domain's validation: every node left by
  Kahn's sort is fed by another node left, so walking back along those
  connections meets a node twice.

The routing document's own validation (`RoutingIssue`) already reports
typed issues for the editor; this is the engine's last gate and its
messages are what a refused plan returns.

### A compiled graph is checked before it is sent

After compiling a plan, the compiler reads the result the way the block
render will and refuses it if any read or write could leave its region:
every node's pre- and post-fader signals in order inside the arena, every
connection reading a signal wholly before the node it feeds, every
channel route within the channels it reads and writes, every range
within its table, every parameter and meter slot within its bank. The
render slices without further checks, so a graph that passes cannot
panic on the mixer thread. A graph that fails is a compiler fault: it is
refused (`compiled graph refused: …`), its slots are given back and
nothing is sent. The check runs on the control thread only.

### A sounding node that goes away fades out first

When a new graph drops a node that is an input or is fed by one and
that feeds a node the new graph keeps, or replaces such a node by a
node of another operation or channel count under the same key (a track
changed from stereo to mono), the compiler builds two graphs:

1. a *fade* graph: the running graph's structure again, with each
   connection out of the dropped node into a kept node, and each
   connection into the replaced node, marked as a ghost (target 0). What
   the dropped node fed and what reads the replaced node's key (taps,
   meters, the encoders behind them) fade out. It uses only the running
   graph's slots, has no new slot, and renders one block, in which those
   connections ramp to silence and every gain the new plan changes on a
   kept node or connection already ramps to its new value;
2. the new graph, as before. Its new connections ramp in from 0 over its
   first block; a connection it shares with the old graph by identity
   continues from where the fade left it.

The mixer swaps one graph per block, so the fade renders exactly one
block before the new graph. Slots the new graph drops are released with
its generation, so they stay reserved while the fade runs. A chain
rebuilt for a node whose layout changes is installed after the new
graph, in its block, never on the fade graph. A path fed by no input is
silent, so dropping it builds no fade: the first plan applied over the
engine's empty default graph swaps once, as before.

A removed path therefore fades out over 10 ms and the new path fades in
over the next 10 ms: no step, at the cost of a dip through silence when
one path replaces another, and of one block more before the new graph
runs.

## Alternatives considered

### Cross-fade the whole old graph into the new one

Render both graphs for one block and mix their outputs (already weighed
in ADR-0021). Covers every change at once, but doubles the work of the
change block and needs two arenas live together; rejected again for the
same reasons.

### Ghost nodes inside the new graph

Keep a dropped node in the new graph for one block, as connections are
kept as ghosts. It would make the old and new paths overlap (a true
cross-fade instead of a dip), but a node replaced by one of another
layout keeps its key, so the new graph would hold two nodes with one
key, and every lookup by key (taps, meters, effect chains, the node
outputs tests read) would need to tell them apart. The fade graph needs
none of that: it is the running graph, unchanged but for ghost flags.

### Leave it to the editor

Have the routing service mute a node and wait before removing it. It
would work only for plans that come through that service, needs timing
outside the engine, and leaves the engine's own rule unsafe.

## Consequences

- The panic of gap 1 cannot happen: the plan is refused with the
  channel route that does not fit, and the compiled-graph check would
  refuse the graph even if a later validation change let such a plan
  through.
- `GraphMetrics::generation_sent` and `swaps` count the fade graphs: a
  change that fades advances them by two.
- Evidence (`cargo test -p openrecord-audio`, 2026-12-22):
  - `graph_validation` (7 tests): the exact reason for each refused
    graph (loop path, pre-fader route, missing node, layouts a node
    cannot take), nothing sent to the mixer, and an engine sent every
    invalid graph between its blocks renders track 1 and the Master bus
    sample for sample like one sent nothing;
  - `graph_crossfade` (6 tests): a sounding bus removed, a channel map
    removed, a bus changed from stereo to mono and back, a track changed
    from stereo to mono and back (read at the track), and a bus added,
    each at four block phases of a 925 Hz −6 dBFS tone: largest step
    0.0606, the tone's own (0.497 before this change); full level before
    the change and from two blocks after it. A bus with a delay chain
    changed to mono runs its stereo chain in the fade block and the
    chain rebuilt for mono from the new graph's block;
  - `graph_fade_no_alloc`: 500 changes, 400 of them fades, 900 swaps
    over 1,500 armed block renders: 0 allocations, 0 deallocations,
    nothing leaked or deferred on the garbage ring;
  - `graph_swap`: every node of every block still matches the offline
    reference render within 1e-6, the reference now rendering the fade
    block; its last stage drops a processor feeding a kept track and
    swaps twice;
  - `no_alloc`: unchanged, 10,000 armed blocks with 752 swaps and 0
    allocations (none of its changes needs a fade);
  - `routing_scenarios`: a 5.1 track made mono now hears both sides at
    half one block later than before, after its fade block;
  - outside the crate, `openrecord-tests` `av_multitrack_pipeline` (4
    passed, 1 ignored) and the desktop app's `sound` tests (13 passed)
    still pass;
  - `check` unit tests: a connection reading its own node or past it,
    routes outside the signal, ranges and slots outside their tables,
    signals that overlap or overrun the arena, a map outside its
    layouts.
- Known limits:
  - a removed *source* still stops at the block boundary: the control
    side clears its slot on the mixer before the fade graph renders, so
    the fade reads silence. Mute the source first;
  - a change of a channel-map processor's coefficients still steps at
    the block boundary (ADR-0021);
  - the fade is a dip through silence, not an equal-power cross-fade.
- The routing document's validation
  (`crates/domain/src/audio_routing/validate.rs`) had the same pre-fader
  route check as gap 1 and now checks the tapped layout too, so the
  editor marks such a route (`a_pre_fader_route_fits_the_signal_before_the_fader`).
