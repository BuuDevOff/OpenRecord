# ADR-0110: Input gain trim

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.5 (mixer strips with gain, fader, mute, solo,
  pan, meters and monitoring). Code in
  `crates/domain/src/audio_routing/model.rs` (`Input::trim`),
  `crates/domain/src/audio_routing/validate.rs`,
  `crates/storage/src/audio_routing/schema.rs` (format version 4),
  `crates/application/src/services/audio_plan.rs` (the source's trim),
  `crates/application/src/services/audio_routing.rs`
  (`AudioRoutingService::set_input_trim`) and
  `crates/ui/src/views/production/mixer/` (`trim.rs`, the trim row of an
  input's strip). Tests in those files and in
  `crates/audio/tests/input_trim.rs`. Builds on
  [ADR-0019](0019-real-time-audio-engine-and-threading.md) (the source
  trim the engine already ramps),
  [ADR-0021](0021-audio-routing-model-and-graph-engine.md) (the routing
  document and its file) and
  [ADR-0074](0074-audio-in-the-app.md) (the mixer strips).
- **Supersedes / superseded by:** none

## Context

The mixer strips of 6.5a have a fader, mute, solo, pan and meters, but no
input gain trim: a quiet microphone or a loud game could only be evened
out with the fader, which also moves every post-fader send and leaves
the effects (a gate, a compressor) working on the device's raw level.
A trim belongs before all of that.

The engine already had what a trim needs: every source of a plan has a
linear gain (`SourcePlan::gain`), applied to the device's signal before
the source's input node and ramped over one block when it changes, with
no stream reopened. Plans built from the routing document always left it
at unity. The routing document had nowhere to keep a trim.

## Decision

### A trim on every input, not on every strip

`Input` gets `trim: f32`, a linear gain in `0..=MAX_GAIN` (silence to
+24 dB), unity by default, checked by `validate` like a strip's gain. It
is a field of the input, not of `Strip`: buses and tracks have no device
signal to trim, a strip literal is built in many places across the
crates, and the engine's trim exists for sources only. A reserved input
kind (application, scene source, media file, plugin) keeps its trim
without effect until its capture exists.

### The engine applies it as the source's trim

`build_plan` puts the input's trim into its source's `gain`. The trim so
comes before the input's effect chain, fader, meter and pre-fader sends,
and a change reaches the running engine as a ramped gain change, not a
new stream.

### One undo step per gesture, refused when out of range

`AudioRoutingService::set_input_trim(input, trim, gesture)` edits the
draft through `RoutingCommand::UpdateInput`, with the gesture rule of
`set_strip`: the edits of one drag or one held key are one undo step. A
trim out of range is refused with `AudioRoutingError::InvalidTrim`, and
an unknown input with `CommandError::UnknownNode`, before anything
changes; the same trim again changes nothing.

### Format version 4

The routing file and both preset formats move to version 4, with a
`trim` on every input. Versions 1 to 3 are still read, with every input
at unity trim; writing always produces version 4. As before, an older
build refuses a newer file instead of dropping the trim.

### The control on the strip

An input's strip has a trim control under its fader, drawn like the pan
from its centre, which is 0 dB. It runs linearly in decibels from -24 to
+24 dB: the pointer sets half-decibel steps, the arrow keys whole
decibels, the Page keys 6 dB, Home and a double click 0 dB (stored as
exactly `1.0`). Its readout is the fader's ("+6.0 dB"). It is a Tab stop
between the clipping indicator and the pan, and a slider with its value
in decibels for screen readers. A bus or a track draws an empty row of
the same height, so that strips line up. The trim's edits have their own
queue in the panel, since the service takes them apart from the strip's.

## Options considered

- **A `trim` field on `Strip`.** Every node would get one, but only
  sources have a device signal to trim, and the engine would need a new
  pre-effects gain on buses and tracks. Rejected.
- **A gain processor node in front of each input.** Already possible in
  the routing editor, but it comes after the input node, so the input's
  effects, meter and sends would not see it, and the mixer would have to
  find or create the node. Rejected.
- **The input's fader alone.** It moves the post-fader sends and leaves
  the effects on the raw level. Not enough.

## Consequences

- An input's trim is saved with the routing and with presets, and moves
  the input's meter, its effects' input level and every send.
- A file written by this build cannot be opened by a build that reads
  version 3 at most; it is refused as newer, not damaged.
- The UI's range stops at -24 dB; a lower trim stored by hand (down to
  silence) still loads, and is shown at the control's left end.

## Not done here

- Per-strip monitoring (listening to one input in the headphones): the
  engine has no playback output for the monitoring bus yet
  (`Monitoring::device` is kept for later), so a monitoring control would
  have nothing to drive. It is left to the monitoring work of `TASK.md`
  6.6 and 6.10b.
- A trim on a bus or a track.
- Nothing here was looked at on screen or tried with a real device.
