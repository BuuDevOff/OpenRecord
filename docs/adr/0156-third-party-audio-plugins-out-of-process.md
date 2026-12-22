# ADR-0156: Third-party audio plugins out of process, and latency compensation

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 6, "Evaluate VST3 and CLAP hosting,
  licensing, plugin scanning, crash isolation and latency compensation";
  ADR-0021 open question 8. Builds on
  [ADR-0064](0064-plugin-abi-manifest-capabilities-and-isolation.md)
  (media plugins as separate processes, one block behind, faults and
  quarantine), [ADR-0016](0016-virtual-camera.md) (shared memory ring
  rules), [ADR-0019](0019-real-time-audio-engine-and-threading.md)
  (real-time rules), [ADR-0020](0020-audio-video-sync-and-drift-correction.md)
  (sources on the media clock),
  [ADR-0071](0071-real-time-audio-effects.md) (effect chains, a latency
  that does not move) and
  [ADR-0113](0113-monitor-buffers-latency-and-feedback-prevention.md)
  (monitoring latency). The evaluation itself:
  [`docs/architecture/audio-plugins.md`](../architecture/audio-plugins.md).
- **Code:** `crates/application/src/services/audio_plan/latency.rs`
  (`plan_latency_compensation`, `LatencyPlan::align`), tests in
  `crates/application/src/services/audio_plan/latency/tests.rs`.
- **Supersedes / superseded by:** none.
- **Amended by:** ADR-0200 (the engine runs the planned delays as delay
  lines; the tap timestamps are not moved back yet).

## Context

Streamers ask for their VST3 and CLAP effects. A plugin is a native
library from a third party: hosted in Open Record's process, its crash,
hang or blocking call stops the mixer and every recording and stream
with it. ADR-0064 already forbids loading a plugin's native library into
Open Record and plans media plugins as separate processes, but it was
written for plugins packaged for Open Record; VST3 and CLAP binaries are
installed by the user, unsigned as far as Open Record is concerned, and
carry their own latency, state and editor.

Latency is the other half: an effect delays what its node sends, and
where paths with different latencies meet (a bus summing a processed
and a dry voice, two tracks recorded side by side) the faster one must
wait. ADR-0071 reports each chain's latency but compensates nothing
between paths. The built-in effects already differ (the limiter's
lookahead, the noise suppressor's frame), so the engine needs the
compensation with or without plugins.

No SDK, header or plugin was downloaded or read for this decision. Every
licence statement below is the author's knowledge and is **to be checked
by the owner against the official text**.

## Decision

### 1. Licensing (to be checked by the owner against the official text)

- **CLAP**: headers under MIT. Usable; the C ABI can be written by hand
  in Rust, with the MIT notice in `NOTICE`, so no binding crate is
  needed.
- **VST3**: SDK up to 3.7.x dual-licensed under GPLv3 or Steinberg's
  proprietary agreement; from 3.8 (2025) under MIT, as the author recalls
  Steinberg's announcement. The GPLv3 branch is excluded (`deny.toml`,
  the project's source-available licence). The "VST" name and logo are
  Steinberg trademarks under separate terms, whatever the SDK's licence.
- **Binding crates**: `vst3-sys` is GPL-3.0 and excluded; `clap-sys` and
  `clack` are MIT OR Apache-2.0 but none is added (no new dependency
  without review).
- **VST2**: not considered (no longer licensed to new hosts). **ASIO**:
  not needed (WASAPI).
- **Plugins** keep their vendors' licences; Open Record ships none.

### 2. Plugins run out of process, in a first-party bridge

- `openrecord-plugin-bridge`, built here, signed and shipped with Open
  Record, loads **one plugin instance per process** and speaks
  ADR-0064's media protocol (pipe for control, one shared memory section
  per instance). 64-bit only.
- Containment as ADR-0064: job object with kill-on-close and memory
  limits, cleared environment, no inherited handle beyond its pipe and
  section. **Not a sandbox**: the plugin has the user's rights.
- Consent: the user is asked once per plugin before its first load;
  faults restart and quarantine as ADR-0064 decides; a fault never stops
  a recording or a stream.
- The bridge's audio thread runs the plugin's processing (MMCSS "Pro
  Audio"); its main thread runs a message loop for the editor and the
  main-thread calls of both formats.
- Plugins are activated at the engine's format: 48 kHz, fixed blocks of
  480 frames, 32-bit float, the node's channel layout.

### 3. The audio path keeps the real-time rule

Section header (protocol version, channels, 480, 48000, reported
latency, heartbeat, `host_seq`, `plugin_seq`, miss counter), three input
and three output slots of planar `f32`, and a bounded SPSC ring of
parameter events with sample offsets. Pages are touched when the section
is created.

For block `n` the mixer copies the pre-fader block into input slot
`n mod 3`, publishes `host_seq = n` (release), and reads output slot
`(n - 1) mod 3` if `plugin_seq >= n - 1` (acquire). Otherwise it counts
a miss and outputs the dry signal through a host-side delay line of
`latency + 480` samples, joined by a short crossfade. The bridge's
thread sleeps to the same media-clock deadlines, offset by a fraction of
a block, and polls `host_seq`. **The mixer makes no system call, takes no
lock and allocates nothing**; an auto-reset event to wake the bridge is
the alternative to measure if polling misses deadlines.

**The node's latency never moves**: hit, miss, crash or bypass, its
output is its input delayed by exactly the plugin's latency plus 480
samples (ADR-0071's rule, across processes). A crash or a heartbeat
still for 2 seconds leaves the dry path playing; the restarted bridge
gets the last saved state and fades back in.

### 4. Scanning in a separate process, with a cache

`openrecord-plugin-bridge --scan` loads one file per process, with a
time limit (10 s to start with) and a size-capped answer parsed as
untrusted. Results, failures included, go to `audio-plugins.json`
(atomic, versioned), keyed by path, size and modification time; a file
that crashed or timed out is not loaded again until it changes or the
user asks. Scans run in the background, never blocking the interface or
the engine. Paths are never logged.

### 5. Latency compensation through the graph

`plan_latency_compensation(graph, node_frames)` is a pure function run
off the real-time thread:

- inputs start at latency 0 (aligned by their capture timestamps,
  ADR-0020);
- `arrival(node) = max(output(feeder))`, `output(node) = arrival(node) +
  own(node)`;
- each connection gets `arrival(to) - output(from)` samples of delay, so
  every path into a node arrives together; the slowest path into a
  node gets none;
- muted connections count, so an unmute moves no delay of what plays;
  pre- and post-fader sends carry the same latency (a chain runs before
  both);
- no delay over one second (`MAX_COMPENSATION_FRAMES`, 48,000 samples),
  so delay lines are sized before the graph reaches the mixer; a plan
  that needs more is refused with the connection named.

`LatencyPlan::align(outputs)` pads outputs read side by side (the tracks
of one recording or one stream) to the slowest and returns that common
latency, by which their timestamps are moved back. The Monitor bus is
not padded. A plugin's own latency in this plan is its reported latency
plus 480 samples; the bridge refuses at activation a plugin that reports
more than one second, since the planner caps delays, not a node's own
latency. During a recording or a stream the aligned latency
only grows: a smaller one is padded back, a larger one shifts the
outputs once and is logged.

### 6. What V1 ships

- **No third-party plugin hosting in V1.**
- **The latency planner** ships, tested, for the built-in effects; the
  engine compiling its delays into delay lines is the next step of
  `TASK.md` 6.1x.
- **After V1, first step: CLAP only**, out of process, Windows x64,
  audio effects only, behind an experimental setting. **VST3 second**,
  once the owner has confirmed its SDK licence and what the trademark
  terms allow Open Record to display.

## Consequences

- No native third-party code ever runs in Open Record's process; a
  plugin crash costs its effect, not the session.
- One block (10 ms) of latency per hosted plugin, on top of its own.
  Acceptable for streaming and recording; for monitoring it adds to
  ADR-0113's path latency, which the user sees.
- A process per instance costs memory; heavy users with many instances
  may want sharing later, at the cost of shared crashes.
- The bridge needs `unsafe` code, in its own binary and in the adapter
  crate ADR-0064 plans for media plugins; the library crates keep
  `#![forbid(unsafe_code)]`.
- Plugin editors are separate top-level windows owned by the bridge,
  with focus and DPI rough edges.
- Some copy-protected plugins may refuse a bridge process: unknown until
  tried with real plugins on the owner's machines.

## Options considered

### Hosting plugins in Open Record's process

Rejected: lowest latency (no extra block) and simplest editors, but one
faulty plugin stops every recording and stream, and ADR-0064 rules out
native plugin libraries in the process.

### One bridge process for all plugins

Rejected as the default: fewer processes, but one crash takes every
plugin with it. Kept as a later option per plugin.

### Waiting for the bridge within the block (no block of delay)

Rejected: the mixer would wait on another process, which breaks the
real-time rule; a slow plugin would make the whole mix late.

### Compensating only where buses sum, not across outputs

Rejected: two tracks of one recording would keep a constant offset, and
6.1n requires sample-accurate tracks.

### Leaving muted connections out of the plan

Rejected: unmuting would change delays of paths that are playing, a
jump in time in the middle of a recording.

### VST3 first

Rejected for the first step: its licence and trademark terms need the
owner's confirmation; CLAP's do not raise the same question and its ABI
needs no binding crate.

## Verification

- `cargo test -p openrecord-application latency`: hand-made graphs (no
  latency, a diamond, a chain on the summing bus, chains on inputs, a
  node fed by nothing, muted and pre-fader connections, tracks padded,
  the one-second limit for connections and outputs, saturation, a loop
  and a missing node refused) and 200 random acyclic graphs whose every
  path is enumerated and found aligned, with no connection delayed more
  than it must be.
- Not verified: any licence statement (to be checked by the owner);
  anything with a real plugin, the bridge, the shared memory path or the
  scanner, none of which exists; the engine does not run the planned
  delays yet (it does since ADR-0200).

## Compliance and licence notes

No new dependency, nothing downloaded, no SDK header read or copied.
The planner is pure safe Rust in `openrecord-application`.
