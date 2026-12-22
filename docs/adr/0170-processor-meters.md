# ADR-0170: Meters on processor nodes

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.1q and 6.5 (real-time meters) and the
  patchbay of section 6. Code in
  `crates/application/src/ports/audio_engine.rs`
  (`MeterTarget::Processor`), `crates/audio/src/graph/compile.rs`
  (`meter_target`), `crates/audio/src/meters.rs` (`encode`, `decode`) and
  `crates/ui/src/views/production/mixer/patchbay/meters.rs` (`node_of`).
  Tests in `crates/audio/src/meters.rs`,
  `crates/audio/tests/processor_meters.rs` and
  `crates/ui/src/views/production/mixer/patchbay/meters.rs`. Builds on
  [ADR-0021](0021-audio-routing-model-and-graph-engine.md) (meters per
  node), [ADR-0109](0109-meter-ballistics-in-the-engine.md) (the
  ballistics) and
  [ADR-0151](0151-patchbay-in-the-mixer-dock-and-its-viewport.md) (links
  lit from the meters).
- **Supersedes / superseded by:** none. Replaces the sentence of
  ADR-0151, decision 4, "Processors have no meter, so their links stay
  idle".

## Context

The graph compiler gave a meter slot to inputs, buses, tracks and
destination mixes, not to processor nodes (gain, balance, channel map).
The patchbay lights a link from the meter of the node it leaves
(ADR-0151), so every link out of a processor looked idle, even while it
carried the whole program. A processor may also run an effect chain
(an EQ, a compressor), and nothing showed what that chain did to the
level.

## Decision

Every node of a compiled graph is metered, processors included:

- `MeterTarget` gains `Processor(ProcessorId)`. The enum is
  `#[non_exhaustive]`, so the change is additive: readers that match it
  already have a fallback arm, and the mixer strips, which look meters up
  by their own targets, ignore the new ones.
- The compiler's `meter_target` maps `NodeKey::Processor(id)` to it, so a
  processor gets a slot like any node: kept across graphs while its key
  and channel count stay, reset when it is given a new target, released
  once no running graph uses it.
- The slot stores the target as kind 6 with the processor's id, and
  reads back as itself (`encode`/`decode`); without that it would read
  as a second Master meter and `clear_clip(Master)` would clear it.
- The mixer writes the meter where it writes every other one: after the
  node's effect chain, its fader and its own processing, so it reads what
  the links leaving the node carry before their own gain. The ballistics,
  hold, RMS window and clip latch are those of ADR-0109.
- `AudioMeterLevels` and `AudioMeterSource` report processor meters like
  any other. The patchbay maps `MeterTarget::Processor(id)` to
  `NodeRef::Processor(id)`, so its links light through their gain and
  mute, and its output port fills while it sounds.

## Options considered

- **Light a processor's links from the nodes that feed it.** No engine
  change, but wrong as soon as the processor changes the level (a gain
  at 0, an EQ cutting the band that carries the signal) and silent on
  what an effect chain does.
- **A separate set of meter slots for processors.** Nothing gained: the
  bank already holds `3 × GraphPlan::MAX_NODES` slots, enough for every
  node of three graphs in flight, processors being nodes.

## Consequences

- A graph uses one more meter slot per processor. The bank's size is
  unchanged and still bounds every graph `GraphPlan::validate` accepts.
- The mixer does one more meter write per processor and block: a pass
  over the node's post-fader samples and a few relaxed atomics, no
  allocation, lock or I/O. The `no_alloc` test routes through a balance
  processor, so the new writes run armed there.
- Readers that list every meter (`AudioMeterSource::read`,
  `AudioMeterLevels::levels`) return one more entry per processor.

## Evidence

- `crates/audio/src/meters.rs`: every target, the processor one
  included, reads back as itself.
- `crates/audio/tests/processor_meters.rs` (offline engine, a 1 kHz sine
  at -6 dBFS): a gain processor at 0.5 reads -12.04 dBFS peak and hold
  and -15.05 dBFS RMS within 0.01 dB; a unity processor running a +6 dB
  EQ bell at 1 kHz reads the peak it wrote within 0.02 dB and -3.03 dBFS
  RMS within 0.05 dB; a gain processor pushed to +8 dB latches its own
  clip, which stays after the level drops and is cleared on its own; a
  processor dropped from the graph is no longer reported.
- `crates/ui/src/views/production/mixer/patchbay/meters.rs`: a processor
  meter names its node, and its level lights a unity link, leaves a muted
  one idle, and falls idle when the meter stops.
- Not verified here: the patchbay drawn in a window with a live engine
  (no window is opened in these tests).
