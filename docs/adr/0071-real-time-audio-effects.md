# ADR-0071: Real-time audio effects

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-14
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.7 (EQ, compressor, limiter, gate, expander,
  delay, reverb, effect chains with bypass and wet/dry, effect presets)
  and 6.1g (noise suppression);
  `docs/specs/advanced-audio-routing-engine.md` (the equalizer,
  compressor, limiter, noise gate and noise suppression of its
  processing list). Code in `crates/audio/src/effects.rs`,
  `crates/audio/src/effects/`, `crates/audio/src/graph/compiled.rs`
  (inserts), `crates/audio/src/rt/` and `crates/audio/src/control.rs`
  (chain transport); tests in `crates/audio/tests/effects.rs`,
  `effects_chain.rs`, `effects_engine.rs`, `effects_no_alloc.rs`,
  `effects_routing.rs` and `no_alloc.rs`. Persistence and editing:
  `crates/domain/src/audio_routing/effects.rs` (the chain as document
  data), `crates/storage/src/audio_routing/schema/effects.rs` (format
  2), `crates/application/src/services/audio_routing.rs` (the edit
  operations) and `crates/audio/src/effects/document.rs` (from the
  document to the engine). Builds on
  [ADR-0019](0019-real-time-audio-engine-and-threading.md) (real-time
  rules, `#![forbid(unsafe_code)]` in `openrecord-audio`) and
  [ADR-0021](0021-audio-routing-model-and-graph-engine.md) (planar
  arena, gain ramps; this ADR answers part of its open question 3).
- **Supersedes / superseded by:** none
- **Amended by:** ADR-0111 (the limiter's entry ceiling and the
  suppressor's first noise floor).

## Context

The routing graph of ADR-0021 has gain, balance and channel-map
processors and nothing else. Streamers expect an equalizer, a
compressor, a limiter, a noise gate and noise suppression on a
microphone, a delay and a reverb as effects, and a limiter on what
leaves for a platform, each switchable without touching the rest. These run on the mixer thread, so they
inherit its rules (ADR-0019): no allocation or deallocation, no lock,
no logging, no I/O, no system call. They also inherit the promise of
ADR-0021 that changing something while recording does not put a step
in the waveform.

Forces:

- **Real time.** Anything sized by the sample rate or by a delay
  (lookahead lines, deques) has to be allocated before the mixer sees
  the effect.
- **No clicks.** A parameter that jumps (an EQ gain, a makeup gain, a
  ceiling) multiplies the signal by a step.
- **Denormals.** Recursive filters and envelopes that decay toward zero
  in silence enter the subnormal range, where x86 arithmetic is many
  times slower. The usual cure, the FTZ and DAZ bits of MXCSR, needs
  `unsafe` (or a deprecated intrinsic) in a crate that forbids it, and
  changes the floating-point mode of the whole mixer thread.
- **Verifiable numbers.** The task fixes tolerances (0.5 dB on the EQ
  response and on the compressor curve, a limiter that never exceeds
  its ceiling, latency equal to the measured delay); the design must
  make them testable with generated signals.

## Decision

### The effect model

`openrecord_audio::effects::Effect` is a `Send + Debug` trait:

| Method | Thread | May allocate | Does |
|---|---|---|---|
| `prepare(ProcessSpec)` | control | yes | sample rate, channel count and largest block; sizes buffers, computes coefficients, clears state, lands parameters on their targets |
| `reset()` | mixer | no | clears signal state as if after endless silence |
| `latency() -> usize` | any | no | delay in samples between input and output |
| `process(&mut AudioBlockMut)` | mixer | no | processes one planar block in place |

`AudioBlockMut` wraps the planar layout of the graph arena (ADR-0021):
`channels` runs of `frames` samples. Blocks of any length up to the
prepared maximum are accepted, down to one frame. Channels beyond the
prepared count pass through; an effect never prepared passes its input
through. Effects are concrete types with their own parameter setters
(`set_band`, `set_params`): setters are allocation-free and may be
called on the mixer thread between blocks. Values out of range are
clamped and non-finite ones replaced by the default, so a setter never
fails and never panics.

Multichannel dynamics are linked: the detector reads the loudest
channel of each frame and one gain applies to every channel, so the
stereo image does not move.

### Parameter smoothing

- A continuous parameter (`Smoothed`) moves **linearly** to a new
  target over `SMOOTHING_SECONDS` = 20 ms and then sits exactly on it.
  A linear ramp ends, unlike a one-pole glide, so a settled parameter
  costs nothing (no coefficient recomputation, no dB conversion).
- **EQ**: frequency (on a log2 scale), Q and gain are smoothed; while
  any of them moves, the coefficients of the band are **recomputed from
  the smoothed parameters every frame**, never interpolated, so every
  intermediate filter is a stable cookbook design. Recomputing every 16
  frames stepped the filter, and a low pass swept from 200 Hz to
  0.49 fs then tripled the largest sample step of a 1 kHz sine; per
  frame, the step stays within 6.3 % of the input's. A band switched on or off, or whose filter type changes,
  **crossfades** with its input over the same 20 ms: the band fades
  out, takes its new type with a cleared memory, and fades back in.
- **Compressor**: threshold, slope (`1 − 1/ratio`), knee width and
  makeup are smoothed per sample. **Limiter**: the ceiling is smoothed.
  **Gate**: threshold and range are smoothed.
- Attack, release, hold and the detector choice are time constants or
  modes: they change at once, which moves no sample.

### Denormals

Every recursive state is flushed to zero in software once its magnitude
falls below `DENORMAL_FLOOR` = 1e-30, far above the subnormal range of
`f32` (1.2e-38) and `f64`. The two memories of a biquad are flushed
**together**, only when their summed magnitude is below the floor:
flushing each on its own nudged a resonant section (50 Hz, Q 10, at
48 kHz) at every zero crossing of one memory, and the resonance sustained the
nudges as a limit cycle near 2e-28 that never decayed (found by the
unit test that now guards it). Silence therefore reaches exact zeros.
MXCSR stays untouched.

### The effects

- **Parametric EQ** (`eq::ParametricEq`): up to 8 bands in series; each
  band is an RBJ Audio EQ Cookbook biquad (low pass, high pass, low
  shelf, high shelf, peaking; Q also for shelves) in transposed direct
  form II with `f64` coefficients and state, so low bands keep their
  precision. Latency 0.
- **Compressor** (`compressor::Compressor`): feed-forward, log domain.
  Detector: the sample magnitude (peak) or the mean square over 10 ms
  (RMS). Static curve: the soft knee of Giannoulis, Massberg and Reiss
  (2012). Attack and release: a decoupled peak detector on the
  attenuation (release stage, then attack stage). Gain applied: makeup
  minus attenuation. Latency 0.
- **Limiter** (`limiter::Limiter`): lookahead `L` samples, ceiling and
  release. For every frame, `g_req = min(1, ceiling / peak)`; the
  minimum of `g_req` over the last `L + 1` frames (a monotonic deque),
  allowed to rise only at the release rate and never above that
  minimum, then averaged over the last `L + 1` frames. Every value in
  that average is at most `g_req` of the frame leaving the delay line,
  so the delayed frame leaves at or below the ceiling by construction;
  the average turns each gain step into a ramp of `L + 1` samples
  (the attack). A final clamp to the ceiling absorbs floating-point
  rounding of the product and frames already in the delay line when the
  ceiling is lowered; while the ceiling moves, frames entering the line
  are held to the lower of its current and target values. Under a
  sustained signal those entering frames pull the averaged gain down in
  time and the clamp only removes rounding; a loud frame in the line
  followed by quiet is **clipped** by the clamp (see Known limits;
  ADR-0111, proposed, holds each frame to the ceiling it entered with
  instead). The
  clamp counts what it touches (`backstop_samples`, `backstop_excess`).
  **The lookahead is configuration** (`Limiter::new`, 0 to 50 ms): it
  sets the latency and the size of the delay lines, so it changes only
  through a new `prepare`. The ceiling bounds **sample** peaks;
  inter-sample (true) peaks are not limited.
- **Gate and downward expander** (`gate::Gate`): a peak detector that
  jumps to each peak and decays in 20 ms. Gate: opens at the threshold,
  closes `hysteresis_db` below it after the hold time, and its gain
  falls to `−range`. Expander: below the threshold (after the hold), the
  gain falls by `ratio − 1` dB per dB, at most to `−range`. The gain
  moves in dB with the attack time when it rises and the release time
  when it falls. Latency 0.

### Delay, reverb and noise suppression

- **Delay** (`delay::Delay`): one line per channel; the wet signal is
  the line read `time` samples back and the line takes
  `input + feedback·wet`, so an impulse repeats every `time` samples,
  each echo `feedback` times the last. The time is in milliseconds (no
  tempo), **rounded to whole samples**, so an echo lands exactly on a
  sample and is bit-exact. Feedback is clamped to `0..=0.98`: every
  echo is smaller than the one before. A new time does not move the read
  point (which would sweep the pitch): the output **crossfades from the
  old tap to the new** over 20 ms; a time set during a crossfade waits
  for it. Feedback and mix are smoothed. The longest time (up to 5 s)
  is configuration (`Delay::new`) because it sizes the lines. Latency 0:
  the delay is the effect, the dry signal passes at once.
- **Reverb** (`reverb::Reverb`): Freeverb's structure (Jezar at
  Dreampoint, public domain), written here: per channel 8 parallel
  low-pass-feedback combs then 4 series all-passes (feedback 0.5), all
  fed the mono sum times 0.015; Freeverb's 44.1 kHz tunings scaled to
  the sample rate, odd channels 23 samples longer. Room size sets the
  comb feedback `0.7 + 0.28·room`, at most **0.98 < 1**, so every loop
  gain is below 1 and the tail decays; damping sets the in-loop one-pole
  low pass (`0.4·damping`); mix is the wet share, the wet signal scaled
  by 3 as in Freeverb. The three are smoothed; lines and comb memories
  are flushed below the denormal floor, so a tail ends in exact zeros.
  Latency 0.
- **Noise suppression** (`denoise::Denoise`): a short-time Fourier
  transform, **written here** (`fft::Fft`, iterative radix-2): frames of
  about 10 ms (512 points at 44.1 and 48 kHz, 1024 at 96 kHz), hop half
  a frame, square-root Hann windows on analysis and synthesis (their
  product, a Hann window, sums to exactly 1 at that hop). Per bin and
  channel: the power, averaged with its two neighbours (¼ ½ ¼), is
  smoothed over 20 ms; the **noise floor** follows it down at once and
  rises at most 5 dB/s (a minimum tracker, so it settles on the quiet
  moments between words and follows noise that grows slowly); a frame
  either half of which is **digital silence** (windowed mean square
  below −160 dBFS: a muted source, one not started yet; not the zeros a
  `prepare` or `reset` leaves in the first frame) passes as it is and
  teaches the estimates nothing (except, under ADR-0111, proposed, the
  frame where a channel's first sound starts, for a channel that has
  learnt nothing yet), since a floor pulled to zero would
  never rise from it, and one pulled down by a frame where a sound fills
  a few samples after silence would take many seconds to rise; the gain
  is `max(1 − β·floor/power, −reduction)` with `β` the sensitivity as a
  power ratio (default 6 dB); the gain rises at once and falls with a
  50 ms time constant against musical noise. **Latency: one frame**
  (512 samples at 48 kHz); with no reduction the output is the input one
  frame late. Parameters: reduction (0 to 60 dB, smoothed) and
  sensitivity (0 to 20 dB).

### Effect chains

`chain::EffectChain` runs effects in order, in place. Its slots hold a
`ChainEffect`, an enum of the effects above (the EQ boxed), so a run-time
parameter change calls the effect's own setter without downcasting.
Each slot has:

- a **wet/dry mix** (`0..=1`, smoothed): `dry·(1 − mix) + wet·mix`,
  where the dry signal goes through a line as long as the effect's
  latency, so it lines up with the wet signal (a limiter's lookahead
  would otherwise comb with its own input). The dry scratch and lines
  are allocated by `prepare`;
- a **bypass**: switching it crossfades over 20 ms. Faded out, the
  effect is **not processed** and the slot passes its input **bit for
  bit**, delayed by the effect's latency through the same dry line.
  Switched back on, the effect is **reset** first (it has not heard the
  signal in between, so its delay lines and envelopes are stale), and
  faded in **once its latency has passed**: before that a reset limiter
  only gives the silence of its cleared lookahead, and fading that in
  stepped a 0.9 sine by 0.12660 when the signal arrived (0.05183
  around it); holding the fade gives 0.05183. Switched off again during
  that hold, the slot is bypassed at once (the effect was never faded
  in), so switching it on once more resets it and waits again; without
  that, on, off and on 100 samples apart over a suppressor dipped the
  output by up to 0.268;
- a **latency that does not move**: a bypassed slot keeps its effect's
  latency, so the chain's latency, **the sum of its slots' latencies,
  bypassed or not**, never changes while the chain runs, and a
  recording or a stream in sync stays in sync.

A chain is **plain data first**: `ChainSpec` (a list of `SlotSpec`:
`EffectConfig`, bypass, mix) is what the control side keeps; the chain
is built and prepared from it on the control thread. Run-time changes
are `ChainEdit` values (bypass, mix, `EffectParams`), small and `Copy`,
applied by the mixer between blocks; the control side folds each into
its `ChainSpec` too, so a chain rebuilt later starts where the running
one is. A block longer than the prepared maximum is processed in
prepared-size pieces through a scratch buffer, with the same output.

### Chains in the routing graph

- **Where**: any node of the graph (input strip, bus, track,
  destination mix) can carry one chain, run in place on its
  **pre-fader** signal once its connections are summed. The fader, the
  node's own processing (balance, channel map), its pre- and post-fader
  sends and its meter all see the processed signal, as in a mixing
  console's insert.
- **Ownership**: the processor owns the chains, in 32 fixed slots
  (`EFFECT_CHAIN_SLOTS`), each keyed by its node. The compiled graph
  only maps each node to a slot (`CompiledGraph::link_inserts`, a linear
  scan, at a swap and when a chain is set or cleared). So **a graph swap
  keeps every chain's state**: a reverb tail or a delay line goes on
  through a routing change elsewhere, bit for bit. A chain whose node
  leaves the graph stops and keeps its slot; when the node comes back
  the chain is **reset** at that swap, so it does not play what it held
  when the node left.
- **Transport**: `AudioEngine::set_effect_chain(node, Some(spec))`
  builds and prepares the chain on the control thread, for the node's
  input layout (stereo while the node is not in the graph), and sends it
  on the command ring (`SetChain`). When it replaces a chain on the same
  node, and that node is in the graph and the channel counts match, the
  new chain **fades in over the old one** (`EffectChain::fade_in`): the
  old chain keeps playing alone until the new one's latency has passed
  (a new chain starts with that much silence in its delay lines), then
  the output crossfades linearly to the new chain over 20 ms. Both run
  meanwhile, the old one on a copy of the input kept in a buffer the
  new chain allocates when it is prepared. Once faded in, the mixer
  sends the old chain back on the garbage ring, and it is dropped on the
  control thread; a chain that cannot fade goes back at once. A chain
  replaced again before it has faded in drops the one it was fading
  from, and steps from its mix to its own output: only the latest
  replacement fades. A node's **first** chain fades in the same way over
  the dry signal. `set_effect_chain(node, None)` sends `ClearChain`: a
  chain whose node is in the graph **fades out** to the dry signal over
  20 ms in its slot (without waiting for its latency: the dry signal
  plays at once) and is retired once faded; the driver stops reporting
  it at once, and the control side reuses its slot last, so a new chain
  rarely cuts that fade. A chain set on a node whose removed chain is
  still fading out fades in over it.
  `AudioEngine::edit_effect_chain` sends `EditChain` with a `ChainEdit`;
  an edit naming no slot the chain runs (none, or one past the 16 a
  chain runs), the wrong kind of effect or no EQ band is refused on the
  control side. When a new graph changes a chained node's channel count,
  the chain is rebuilt for it (its state is lost) and sent just before
  the graph, so it applies in the same block or, when the commands of a
  block run out, one block earlier; either way the chain processes at
  most the channels it was prepared for and passes the others.
- **Latency**: `AudioEngine::effect_chain_latency(node)` reports the
  chain's latency in samples at 48 kHz. It is not compensated between
  parallel paths (see Known limits).
- **Driven by the routing document**: the chains are part of the
  routing document, stored in `audio-routing.json` and edited through
  the routing service; see the next section.

### Chains in the routing document

- **Model** (`openrecord_domain::audio_routing::effects`): plain data,
  no engine type. `RoutingDocument::effects` maps a node (`NodeRef`:
  input, bus, track or processor) to its `EffectChain`, a list of
  `EffectSlot { effect, bypass, mix }`; `Effect` is an enum of the seven
  effects with their settings (`EqSettings` with 8 optional bands,
  `CompressorSettings`, `LimiterSettings` with its lookahead,
  `GateSettings` with gate or expander mode, `DelaySettings` with its
  longest time, `ReverbSettings`, `DenoiseSettings`). Destination mixes
  have no `NodeRef` and so no chain in the document. An empty chain is
  never kept: emptying a chain removes the node's entry.
- **Ranges** live in the domain (`effects::ranges`), equal to what the
  effects accept, so a document value is never clamped by the engine.
  Out of range or not finite is **refused**, with an error naming the
  effect, the parameter, the value and the range ("compressor ratio 150
  is outside 1..=100", "EQ band 3 gain (dB) 40 is outside -30..=30").
  One rule spans two fields: a delay's time must not exceed its longest
  time. The EQ frequency is bounded at 20 kHz, below the 0.49 fs the
  biquads clamp to at 44.1 kHz. `crates/audio/src/effects/document.rs`
  tests that both bounds of every range pass each effect's `sanitized`
  unchanged.
- **Limits** in `audio_routing::limits`: at most 16 effects per chain
  (`MAX_CHAIN_EFFECTS`, the engine's `MAX_SLOTS`) and 32 nodes with a
  chain (`MAX_EFFECT_CHAINS`, the engine's `EFFECT_CHAIN_SLOTS`); an EQ
  has 8 bands (`EQ_BANDS`). A test in the audio crate ties the three to
  the engine's constants.
- **Edits**: one command, `RoutingCommand::SetEffectChain { node,
  chain }`, whose inverse carries the previous chain. Removing a node
  removes its chain; undoing the removal (a whole-document restore)
  brings it back. `validate` reports a chain on a missing node, a chain
  too long, too many chains and any value out of range
  (`RoutingIssue::UnknownEffectNode`, `InvalidEffect`, `TooMany`), so a
  hand-edited file or an imported preset cannot bring one in.
- **Service** (`AudioRoutingService`): `add_effect`, `remove_effect`,
  `move_effect`, `set_effect_bypass`, `set_effect_mix` and `set_effect`
  (new settings for an effect of the same kind: how a parameter is
  set). Each builds the new chain from the draft's, checks it, and
  applies `SetEffectChain` as one undoable edit, stored then sent like
  any other. A refused edit (`AudioRoutingError::Effect`: out of range,
  no such effect, wrong kind, a full chain, a 33rd chain; or
  `Command(UnknownNode)`) changes nothing: no write, no plan, no undo
  step. An edit that changes nothing adds no step.
- **File format 2**: `openrecord.audio-routing` and
  `openrecord.audio-routing-preset` both move from version 1 to 2 (a
  preset holds a document). Each document gains `effects`, a list of
  `{ "node": ..., "chain": [ { "bypass", "mix", "effect": { "type",
  ...settings } } ] }`; effect types are `eq`, `compressor`, `limiter`,
  `gate`, `delay`, `reverb` and `denoise`, an EQ lists its bands with
  `null` for an unused one (trailing unused bands omitted), a gate's
  `mode` is `"gate"` or `{ "expander": { "ratio": r } }`. Values are
  stored as the domain holds them (dB, ms, Hz, linear shares). A
  **version 1 file or preset is still read, as a routing without
  effects** (an `effects` key in it is ignored), and is written back as
  version 2. A file with two chains on one node, more than 8 EQ bands or
  a value out of range is corrupt and set aside like any other. An entry
  with an empty chain is never written; a hand-made one is dropped on
  reading, so the document still holds no empty chain.
- **Effect presets** (`audio_routing::effect_preset`, the service's
  `effect_presets.rs`): an `EffectPreset { id, name, chain }` is a named
  copy of one node's chain, kept next to the document like the routing
  presets, at most 64 (`MAX_EFFECT_PRESETS`), numbered one past the
  highest in their own list. `save_effect_preset(node, name)` copies the
  applied chain of a node (refused for a node with no effect,
  `AudioRoutingError::NoEffects`); `rename_effect_preset` and
  `delete_effect_preset` change the list, not the routing, so they are
  not undoable, as for the routing presets;
  `apply_effect_preset(id, node)` replaces the node's chain in the draft
  through the same path as every effect edit: one undo step, no step
  when the node already has that chain, and in the engine a rebuilt
  chain that fades in over the old one. A node keeps no link to the
  preset it got its chain from. The routing file stores them as
  `effect_presets: [ { "id", "name", "chain": [ ...slots as above ] } ]`
  in **version 3** of `openrecord.audio-routing`, the version that also
  adds the strip pan (ADR-0074); both were added before version 3
  reached `main`. A preset is checked when the file is read, since
  nothing validates it later: identifier 0, two presets with one
  identifier, an invalid name, an empty chain, a value out of range or
  more than 64 presets make the file corrupt. A version 1 or 2 file
  reads with no effect presets, whatever it holds. The routing preset
  file does not change.
- **Plan**: `MixPlan::effects` carries the chains as `ChainPlan { key,
  chain }` on the nodes' engine keys. `Some` lists every chain the
  engine runs; `None` leaves the engine's chains alone (the
  `set_effect_chain` interface above keeps working for callers that
  manage chains themselves). `MixPlan::validate` refuses two chains on
  one node, a chain on a node outside the graph, more than 32 chains
  and values out of range.
- **Following the plan in the engine** (`ControlCore::apply`), per
  node:
  - a chain equal to the running one is left alone;
  - a chain that differs only in **bypasses, mixes and parameters** is
    reached with `EditChain` edits (`ChainSpec::edits_to`): smoothed as
    every setter is, the effects' state kept, the same chain object
    running;
  - any other change (an effect **added, removed, moved or replaced**,
    a limiter's lookahead or a delay's longest time changed) **rebuilds
    the chain**: it is built and prepared on the control thread and
    swapped in between two blocks (`SetChain`);
  - a chain no longer listed is removed (`ClearChain`).
  New and rebuilt chains are sent before the graph, so a node that
  comes back with its chain (an undo) runs it from its first block;
  removed chains are emptied after the graph. Freed slots are reused
  last, so a new chain takes a fresh slot when one is left.

### Real-time rules, restated for effects

`prepare` is the only method that allocates. `process`, `reset`,
`latency` and every setter allocate and free nothing, take no lock,
make no system call and do not log; their loops are bounded by the
block length and by the lookahead. The state an effect needs for every
channel is either a fixed array (`MAX_CHANNELS` biquad memories per
band) or allocated by `prepare` (limiter delay lines, deque and
average). `crates/audio/tests/effects_no_alloc.rs` enforces this with a
counting allocator, as `no_alloc.rs` does for the engine.

## Options considered

### Chains owned by the compiled graph

Rejected: a routing change anywhere builds a new graph, and the chains
would be rebuilt with it, cutting every reverb tail and delay line on
every change. Owned by the processor and keyed by node, they outlive
swaps, and the graph keeps only a slot index per node.

### Inserts on the post-fader signal

Rejected: a pre-fader send (a monitor mix, a recording track) would
get the raw microphone, without its noise suppression or EQ, and the
fader position would change what a compressor or gate hears. Pre-fader
inserts are what mixing consoles do.

### A trait object per slot, with downcasting for parameters

Rejected: a parameter change would need `Any` downcasting or a generic
parameter map. An enum of the known effects calls each effect's typed
setter, and the parameter values stay `Copy` for the command ring.

### Dropping a bypassed effect's latency

Rejected: the chain's latency would jump by the effect's latency when
it is bypassed, which shifts the audio against the video of a running
recording. A bypassed slot delays its input by the same latency, bit
for bit.

### A modulated read position for delay time changes

Rejected: sliding the read position sweeps the pitch (the tape-delay
effect) and makes the echoes land between samples. A crossfade between
two whole-sample taps keeps every echo on a sample.

### A noise suppression crate

Not taken: no FFT or noise suppression crate is in the dependency tree,
and adding one is a new dependency to vet; a radix-2 FFT and a
minimum-tracking spectral gain are about 300 lines, tested here.
Learned (neural) suppressors need model files and a runtime, out of
scope.

### FTZ and DAZ through MXCSR

Rejected for now: it needs `unsafe` (or the deprecated
`_mm_setcsr`) in a crate that forbids it, is x86-only, and changes
arithmetic for all code on the mixer thread (resampler, drift
estimator). Software flushing costs a compare per state update and is
tested.

### Interpolating biquad coefficients

Rejected: a linear path between two stable coefficient sets can pass
through unstable or strongly resonant filters. Recomputing from
smoothed parameters keeps every intermediate filter a valid design.

### One-pole (exponential) parameter smoothing

Rejected: it never lands exactly on its target, so a settled EQ band
would keep recomputing coefficients, or need a threshold to stop.

### A peak-hold limiter with a one-pole attack

Rejected: an exponential attack reaches the required gain only
asymptotically, so a fast transient after silence overshoots unless the
attack is instant (which distorts). The sliding minimum and box average
give a bound that holds by construction.

### Lookahead as a run-time parameter

Rejected: it changes the latency, which the graph has to compensate,
and the size of the delay lines, which the mixer cannot allocate.

### Chains as fields of each node

An `effects` field on `Input`, `Bus`, `Track` and `Processor`. Rejected:
every struct literal of those types in the workspace would change, and
processors and inputs would need the same code four times; a map keyed
by `NodeRef` has one place to check and one place to clean up when a
node is removed, as the editor's positions do.

### One command per chain operation

`AddEffect`, `RemoveEffect`, `MoveEffect` and so on, each with its own
inverse. Rejected: `SetEffectChain` with the old chain as its inverse
is exact for every operation, and the engine decides between edits and
a rebuild by comparing chains, not by the kind of command.

### Clamping out-of-range values

What the effects' setters do. Rejected for the document: a value the
user typed would be stored as one thing and played as another. The
setters keep clamping, as a last guard for callers of the engine
interface.

### A separate engine port method for chains

`AudioEnginePort::apply_effects(...)` next to `apply(plan)`. Rejected:
two calls cannot order a restored node's chain before the graph that
brings the node back, so the node could play a block without it.

### Swapping a rebuilt chain without a crossfade

The first version swapped a rebuilt chain in between two blocks and
dropped the old one at once: simple, but it clicked (steps of 0.34 to
0.47 on a 0.5 tone, see Known limits). The replaced chain now keeps
running, held for the new chain's latency, then crossfaded over 20 ms,
as a slot does when it comes out of bypass (see Transport). It costs a
block buffer per chain and both chains' processing during the fade.

### Effect presets inside routing presets, or in files of their own

A routing preset already holds every chain of its document, so a
"voice" chain could be carried by a routing preset; applying one,
though, replaces the whole routing, not one node's effects. Exporting
an effect preset as a file of its own would need a third format and a
codec port of its own, or a second method on `AudioPresetCodec` and
every implementation of it; left for when the effects UI shows what
users share. Factory presets (a voice chain shipped with the app) need
values tuned on real microphones, which no test here has.

## Consequences

- Positive: seven effects exist with the measured accuracy below;
  they are real-time safe and click-free by test; their latency is
  reported exactly, which latency compensation will need. Any node of
  the routing graph can run an ordered chain of them with per-slot
  bypass and wet/dry, whose state survives routing changes and whose
  latency does not move when a slot is bypassed.
- Negative: the EQ recomputes coefficients (a `sin_cos`, a `powf`)
  every frame per moving band; the compressor and gate convert dB
  to gain (`powf`) every frame; the suppressor runs two 512-point FFTs
  per channel every 256 samples, and the reverb 12 filters per channel
  per sample. No CPU benchmark was run. A chain that is replaced
  (rather than edited) starts from silence: every effect of it is reset,
  including those the edit did not touch.
- Known limits (not done in this decision):
  - chains have **no UI** yet: the routing service and the file carry
    them, but no view edits them;
  - an edit that **rebuilds a chain** (adding, removing or moving an
    effect, changing a lookahead or a longest delay time) was first
    swapped in between two blocks and clicked: on a 0.5-amplitude
    440 Hz tone (largest step 0.02879), adding a 5 ms limiter gave a
    step of 0.47418, moving it 0.34000 and removing it 0.34662. The new
    chain now fades in over the old one, a node's first chain over the
    dry signal, and a removed chain fades out (see Transport). A chain
    for another channel count (its node changed layout) is still
    switched between two blocks. The fade waits only for the latency
    an effect reports: a fully wet delay reports none, so its first echo
    starts mid-wave during the fade, an edge scaled by the fade's share
    at that moment. Every effect of a rebuilt chain restarts from its
    reset state: a
    suppressor relearns its floor, and a reverb tail or a delay line
    fades out with the old chain rather than going on. During the fade
    the two chains' outputs can partly cancel (their latencies differ),
    so the level dips for up to 20 ms. Bypasses, mixes and parameters
    are not affected: they are edited in place;
  - every edit through the service is one undo step: a parameter
    dragged through many values leaves many steps (nothing coalesces
    them);
  - **no latency compensation** between paths: a node whose chain has
    latency (a limiter, the suppressor) arrives late where it is summed
    with a path without one; the latency is reported, not compensated;
  - when a chained node changes channel count the chain is rebuilt and
    its state (tails, envelopes, noise floor) starts over; a chain whose
    node leaves and comes back starts over too (reset), and a reset at
    a swap clears every line of the chain on the mixer thread (bounded
    by the lines' size, up to 5 s per channel for a delay);
  - bypass is bit-exact for the slot; the chain's output is bit-exact
    once the slots after a switched one have flushed what the fade put
    in their dry lines (the sum of their latencies);
  - the reverb's wet signal can exceed its input: full-scale noise at
    room size 1 gave +2.98 dBFS RMS and sample peaks of 6.47; a limiter
    after it keeps the bus in range;
  - the suppressor takes any sound held for many seconds for noise (the
    floor rises 5 dB/s under it), learns a noise from where its first
    frames put the floor and then rises at most 5 dB/s (steady noise from
    the start: 4.7 to 5.0 dB less in the first second, the full
    reduction from 3 s), takes the first sound after digital silence
    partly for noise (a 1 kHz burst over noise after 2 s of silence lost
    2.66 to 4.12 dB over its first 250 ms, against 0.12 dB at most from
    the first sample; ADR-0111, proposed, learns the first floor from
    the frame where that sound starts when it starts within 32 samples
    of a hop, which gives the same 0.12 dB),
    is pulled down by a signal attenuated rather than
    silenced (a closed gate before it: steady noise 80 dB down for 1 s
    left no reduction for the 6 s measured after it), so a gate belongs
    after the suppressor,
    passes transients (a click, a hard-gated tone's edges), and holds
    the bins a sound opened for about 50 ms after it, so the noise just
    after a word is reduced less (21.1 dB instead of 30 at 100 ms);
  - the four factory presets (6.7f) are fixed chains that were not tuned on real
    voices; no sidechain input, no true-peak limiting;
  - only sample rates and blocks generated in tests and the simulated
    devices of the engine tests were exercised; no effect has processed
    a real device stream;
  - lowering the limiter ceiling clips a loud frame that is already in
    the delay line when quiet follows it: 2.65 dB for a 5 ms lookahead
    and a ceiling lowered from −1 to −12 dB 10 frames after the frame,
    more for a longer lookahead. Delaying the ceiling the clamp checks by
    the lookahead, so that each frame is held to the ceiling in force
    when it entered, would remove the clip at the price of a ceiling
    change taking effect one latency later; decided in ADR-0111
    (proposed);
  - non-finite input is not handled: a NaN sample stays in the EQ's
    biquad memories until `reset`, and an infinite sample leaves the
    compressor's detector at infinity, so it outputs silence until
    `reset`.

## Verification

- Unit tests in `crates/audio/src/effects*`: smoothing ramps, cookbook
  parameter clamping, a high-Q biquad decaying to exact zero over 20 s
  with no subnormal memory, the sliding minimum, the compressor curve
  continuous across the knee, EQ band type changes and bypass.
- `crates/audio/tests/effects.rs` (generated sines, squares and noise):
  - EQ: 185 points (9 bands × 7 frequencies at 44.1, 48 and 96 kHz,
    those below 0.45 fs) against the cookbook analog prototypes at the
    bilinear-warped frequency, plus the anchors at f0 (peaking gain,
    `20·log10(Q)` for low and high pass, half the gain for shelves);
  - compressor: 84 levels (−40 to 0 dBFS, peak and RMS detectors, knees
    of 0, 6 and 12 dB, makeup 0 and 4 dB) against the curve; RMS
    detector on sines reads 3.01 dB below the peak;
  - limiter: stereo bursts of noise and sines up to +18 dBFS, a
    full-scale step from silence, impulses at +20 dBFS, the first block after `reset` and a
    ceiling lowered from −1 to −12 dB mid-burst: no sample above the
    ceiling;
  - gate: opens and closes at its thresholds on a level ramp of
    20 dB/s; expander curve over 13 levels;
  - latency equals the measured delay for every effect; below its
    ceiling the limiter is a pure delay, bit for bit;
  - parameter changes on a 1 kHz sine at its crest: the largest
    sample-to-sample step during the change stays within 2 % of the
    settled one (5 % for an EQ type change), while the same EQ change
    spliced without smoothing is 5.75 times larger; covered: EQ gain,
    type, Q and cutoff (low pass swept up to 0.49 fs, down from it and
    to an out-of-range target, within 10 % of the input sine's step),
    compressor makeup, threshold, ratio and knee, limiter ceiling, gate
    threshold and range;
  - 30 s runs of noise then silence: no subnormal output, exact zeros.
- `crates/audio/tests/effects_no_alloc.rs`: 10,000 stereo blocks
  through EQ, compressor, limiter, gate and expander, and through a
  delay, a reverb, a noise suppressor and a five-effect chain, with
  1,000 parameter changes and chain edits and 10 resets, 0 allocations
  and 0 deallocations.
- `crates/audio/tests/effects_chain.rs`: delay impulse responses
  bit-exact at 44.1, 48 and 96 kHz (echoes at multiples of the tap,
  each half the last); echoes that never grow for feedback 0 to 4
  (used: at most 0.98); a 100 to 250.3 ms time change whose largest
  step (0.03151) stays below the settled one (0.03170); reverb impulse
  tails whose energy falls every second at room sizes 0, 0.5, 0.8 and
  1, with 60 dB decay times of 0.65, 1.15, 2.45 and 8.80 s and exact
  zeros from 6.42, 13.02 and 28.38 s (room 1 still decaying at 60 s);
  no growth under 10 s of full-scale noise at room 1; the suppressor
  reaching −12.0, −19.9 and −29.1 dB on steady noise for reductions of
  12, 20 and 30 dB (and −19.9 dB for 20 dB on a noise that starts
  after one block or 2 s of silence, and after a 0.5 s mute in it),
  removing 11.9, 19.4 and 26.7 dB of noise between
  1 kHz bursts (from 200 ms after each) while the bursts change by
  −0.001 dB, with latency 512, 512 and 1024 samples reported and
  measured at 44.1, 48 and 96 kHz; chain order (EQ then compressor
  −16.99 dBFS, compressor then EQ −8.00 dBFS); bypassed slots bit-exact
  (zero-latency ones in place, a limiter and the suppressor 752 samples
  late); a run-time bypass fading without a click then bit-exact, and
  switched back off without a click (largest step 0.05183, equal to the
  signal's around it); a
  50/50 and 70/30 wet/dry over latent effects keeping an impulse a
  single impulse; blocks of 4000 frames giving the output of blocks of
  480.
- `crates/audio/tests/effects_engine.rs`: two engines over the same
  simulated devices, one with a chain: a 10 ms delay on the Master bus
  or on an input strip makes what the node feeds (Master, a track, a
  pre-fader aux send) bit-exact 480 samples late; a reverb on the
  Master bus gives the same 110,400 samples per channel with and
  without a graph swap after block 30; bypass through the engine is
  bit-exact one chain latency (752 samples) late; a chain follows its
  node from stereo to 5.1 and a waiting chain to its mono node; a
  100 ms echo chain on a track that leaves and comes back is silent for
  its first 100 ms back (it played a peak of 1.565 before the reset was
  added).
- Chains in the routing document (format 2, service, plan):
  - domain unit tests: defaults in range, the error texts quoted above,
    edits that check before they change anything, the 16-effect limit,
    `SetEffectChain` undone exactly (including emptying a chain), a
    removed node's chain restored by undo, and `validate` reporting a
    chain on a missing node, an effect out of range, a chain too long
    and a 33rd chain;
  - storage (`schema.rs`, `audio_routing.rs`): every effect, every
    filter kind, both detectors and both gate modes, each value away
    from its default (or at a bound), round-trip through the file bit
    for bit, and through an exported preset; a hand-written version 1
    file and preset, and the full test state written as version 1, read
    as routings without effects and are written back as version 2; a
    ratio, a mix or an EQ frequency out of range, 9 EQ bands, an unknown
    effect type, a chain on a missing node and two chains on one node
    make the file corrupt; version 3 is reported as newer; effects
    added, moved and bypassed through the service reach the file, and a
    refused edit writes nothing;
  - application: the six operations stored, sent and undone step by
    step; out-of-range values, a missing effect or node and a settings
    change of another kind refused with no write, no plan and no undo
    step; a 33rd chain refused; the plan lists chains on their engine
    keys and `MixPlan::validate` refuses duplicate, misplaced and
    out-of-range chains;
  - `crates/audio/src/effects/document.rs`: both bounds of every range
    pass the effects' `sanitized` unchanged; the limits equal the
    engine's; parameter, mix and bypass changes become edits that bring
    the spec to its target, and moved, removed or rebuilt effects do
    not;
  - `crates/audio/tests/effects_routing.rs`: the routing service drives
    a manual engine over a simulated 440 Hz, 0.5-amplitude desktop
    device and edits the Master bus chain between blocks, 275 blocks
    probed. In-place edits (compressor ratio, mix, bypass on and off,
    limiter ceiling) kept the same chain object; their largest steps
    were 0.01290, 0.01793, 0.02879, 0.02875 and 0.01793 against the
    tone's own 0.02879, and no block's peak fell below 0.12. Adding a
    compressor, adding, moving and removing a limiter each ran a new
    chain; the limiter's latency was reported as 240 samples; a refused
    edit left the running chain alone; every block was finite; no
    garbage leaked. A Master bus removed and restored by undo had its
    chain linked in the graph that rendered its first block back.
- `crates/audio/tests/no_alloc.rs`: the engine's 10,000-block run with
  chains on the Master bus, an input strip and a track that comes and
  goes, 1,000 chain edits and 10 Master chain replacements while armed:
  0 allocations, 0 deallocations, no garbage leaked.
- Fades, non-finite input, presets and the editor (6.7d):
  - `crates/audio/tests/effects_chain.rs`: a replacing chain plays
    the old one for its latency, then the output equals the linear
    blend of the old and new outputs over 20 ms; a NaN or infinite
    sample gives exactly the output of silence in its place; an effect
    that overflows is silenced before the next one;
  - `crates/audio/tests/effects_engine.rs`: a node's first chain fades
    in over the dry signal and a removed one fades out to it, both
    against the exact linear blend (a delay's first echo starts
    mid-wave, so a step bound alone was not enough);
  - presets: the domain refuses identifier 0, an empty name or chain
    and values out of range; the service saves from the applied chain,
    applies to another node as one undo step, renames, deletes and
    refuses with nothing changed, and bounds the list at 64; storage
    round-trips them bit for bit, and repeated identifiers, invalid
    names, empty chains and a 65th preset make the file corrupt;
  - `crates/domain/src/audio_routing/effect_params.rs`: every parameter
    of every effect is listed in range, both ends of every range set
    and checked, and control positions follow the scale and stay in
    range;
  - `crates/ui/src/views/production/mixer/effects.rs` and `tests.rs`
    (headless GPUI): readouts, keys, rows and tab order; the send
    queue folds the values of one gesture and keeps moves in order; the
    editor floats over the preview and adds an effect; a slider drag
    is one undo step; a lookahead drag released outside its slider is
    sent once.
- The presets in the editor (6.7e), `crates/ui/src/views/production/
  mixer/tests.rs` (headless GPUI): a preset saved from Master with
  Enter under the name offered, applied to Desktop Audio as one undo
  step, deleted on the second press of Delete; blank and 65-character
  names refused with the reason and nothing saved; Save and Cancel by
  pointer; Ctrl+Z typed in the name field leaves the routing's undo
  alone; a delete the routing refuses shows the reason and the list is
  read again. Saving reads the applied routing, which is the draft
  unless the routing has issues. Not looked at on screen.
- Rename and factory presets (6.7f), same file: a preset renamed from
  its row is kept by the routing and not saved twice, a blank name is
  refused and Escape keeps the name; a built-in preset applied to
  Desktop Audio and undone in one step. `effect_preset.rs`: every
  factory preset is well formed, named once and ends on the limiter;
  `effect_presets.rs`: a factory preset applies as one undoable edit
  and is not stored with the user's presets.
- Effect preset files (6.7g): `crates/storage/src/audio_routing.rs`, a
  file round trip and its replacement, and garbage, a routing preset, a
  newer version, an empty chain and a file over 1 MiB refused with the
  reason and left byte for byte; `effect_presets.rs`, an import under a
  free identifier and refused imports that store nothing; the mixer's
  headless tests with GPUI's simulated dialogs, an export to the file
  picked and an import. No real file dialog was opened.
- Measured (`cargo test -p openrecord-audio --test effects --
  --nocapture`, debug build, Windows 11): EQ worst error 2.89e-7 dB
  over the 185 points; EQ bands in series 8.75e-8 dB; compressor curve
  5.48e-7 dB; RMS compressor on sines 2.28e-2 dB; expander curve
  1.04e-6 dB; limiter output peak −1.0000 dB for a −1 dB ceiling over
  129,600 frames, the clamp touching 16 samples by at most 1.02e-14 of
  the ceiling (rounding), and 41 samples while the ceiling moved, by at
  most 4.2e-15 of it; a loud frame in flight when the ceiling was
  lowered clipped by 2.65 dB; EQ cutoff sweeps at most 1.063 times the
  input sine's step; gate
  opened at −39.995 dBFS (threshold −40) and closed at −45.998 dBFS
  (−46) after its hold; latency 0, 0, 240 and 0 samples reported and
  measured for EQ, compressor, limiter (5 ms) and gate; the EQ gain
  change peaked at a step of 0.10393, equal to the settled 0.10393,
  against 0.59793 unsmoothed; silence reached exact zeros within 3
  blocks for every effect.
