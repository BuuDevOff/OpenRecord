# ADR-0352: Links that read a strip before its effects, and links duplicated alone

- **Status:** Proposed
- **Date:** 2026-12-23
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.1x and 6.1y;
  `docs/specs/advanced-audio-routing-engine.md` section 4 ("Pre-effects
  and post-effects routing", "Connection selection, deletion,
  duplication, and muting"); ADR-0021 (the routing model), ADR-0071
  (effect chains), ADR-0112 (fades between graphs), ADR-0135 (the node
  editor), ADR-0156 and ADR-0200 (latency compensation), ADR-0184
  (sends).
- **Code:** `crates/domain/src/audio_routing/model.rs`,
  `node_editor/taps.rs`, `node_editor/scene.rs`;
  `crates/application/src/services/audio_plan/latency.rs`;
  `crates/audio/src/graph/`; `crates/storage/src/audio_routing/schema.rs`;
  `crates/ui/src/views/production/mixer/patchbay/taps.rs`,
  `mixer/rows/sends.rs`.
- **Tests:** `crates/audio/tests/pre_effects.rs`,
  `node_kinds_no_alloc.rs`; the tests of the files above;
  `crates/ui/.../patchbay/taps_tests.rs`, `rows/sends_tests.rs`;
  `apps/desktop/src/recording/sound_tests/pre_effects.rs`.
- **Supersedes / superseded by:** amends ADR-0021 (at most one connection
  per pair of nodes) and ADR-0156 (every tap of a node carries its
  chain's latency).

## Context

A link read its source before or after the fader, always after the
effects of the strip. To record a voice untouched beside the processed
one, the effects had to go on a gain node after the input. The owner's
specification asks for both points.

It also asks for the duplication of a connection. Two nodes could be
joined by one link only, so a link was duplicated only with the nodes at
its ends. Two links that read the same point carry the same sound: they
are one link 6 dB louder, and a second one drawn by mistake is hard to
see. Two links that read different points are useful: the processed voice
and a little of the untouched one, each with its own level and mute.

## Decision

1. **A third point, `PreEffects`.** What a node was sent, summed, before
   its effect chain, its fader, mute and pan; for an input, its device's
   sound after the trim and the sync offset. It has the node's input
   channels, as the pre-fader point has. A mute or a fader of the strip
   does not reach it, and solo treats it as the pre-fader point.
2. **One link per point between two nodes.** The rule "at most one
   connection per pair of nodes" becomes "per pair and point", in the
   document, the plan and the engine. A pair has at most three links.
3. **Duplicating a link gives the copy another point.** The copy keeps the
   gain and the mute, and the channel map unless the source has other
   channels at the new point. It reads the first point no link of the pair
   reads yet: before the effects when the source has some, then after the
   fader, then before it. The view says where the copy reads and that the
   two links add up. Once every point is read, duplicating is refused with
   that reason. An exact copy is never made.
4. **Drawing a second link stays refused**, since a drag says nothing of a
   point; the refusal names the way to have one, duplicating.
5. **In the patchbay** the link menu offers each point by name; P goes
   from after the fader to before it to before the effects, passing over
   the points the pair already reads. Ctrl+D with links selected and no box
   duplicates them; with a box selected it duplicates the boxes, as
   before. The curve is marked "Pre-FX", and the links of a pair part so
   that each is seen and clicked. The button of a strip's send goes
   through the same three points.
6. **The engine keeps a copy of the sound before the effects only for a
   node that such a link reads**: one more region of the graph's arena,
   allocated with the graph off the audio thread, and one copy a block. No
   other node has it. A link removed ramps out from the same copy.
7. **Latency.** A link before the effects leaves its source's own latency
   out. Where it meets a path that went through them it waits, in the
   delay lines ADR-0200 has; alone it is early by what the effects would
   have taken. The monitoring latency shown counts it the same way.
8. **Routing format 14** adds the tap `pre_effects`, and lets two nodes be
   joined by one connection per tap. Older files read as they are; an
   older build refuses a version 14 file by its version, so no link is
   read at another point than the one chosen.
9. **The matrix shows one crosspoint per pair.** Turning it off removes
   every link of the pair, muting mutes them all, and it shows muted once
   they all are. Its level is the first link's; the patchbay sets each.

## Consequences

### Positive

- A track can record a voice untouched while the stream hears it
  processed, from one strip.
- Parallel processing (a processed and an untouched path into one bus)
  needs no extra node, and stays aligned to the sample.

### Negative / trade-offs

- A link that reads before the effects still lights from the source's
  meter, which is after its fader: a muted strip's link looks idle while it
  carries sound, as a pre-fader one already did.
- A node read before its effects costs one copy of its block.

## Alternatives considered

- **Refusing any second link and asking for a gain node.** It works for
  the untouched sound already, but it is what the specification asks to do
  without.
- **Letting two equal links exist.** They only add 6 dB, which the gain of
  one link does, visibly.
- **A tap between two effects of a chain.** Not asked for; a gain node with
  the second half of the chain does it.

## Validation

- Sample by sample through the real engine over a simulated device: a link
  before a limiter equals the device's samples bit for bit, up to a
  track; duplicated, the two meet aligned at 240 samples of lookahead;
  mute, fader, undo; a removed link ramps to zero.
- Three links per pair, added, changed and removed while running, match an
  offline render written apart from the engine.
- No allocation on the mixer thread with such a link in the graph.
- A recording made by the app's own launcher over simulated devices holds
  the untouched sound on one track and the processed one on another.
- **Not checked:** anything heard by ear, or on a real device.
