# ADR-0342: The sound of a plugin as an input of the routing

- **Status:** Proposed
- **Date:** 2026-12-23
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.1x (input nodes of the routing graph) and 12;
  `docs/specs/advanced-audio-routing-engine.md` section 3; ADR-0021 (the
  routing model), ADR-0064 (the two kinds of plugin and their
  capabilities), ADR-0306 (pictures, sound and streams of a plugin),
  ADR-0311 (components in a sandbox), ADR-0173 and ADR-0323 (audio files
  and the network behind the device port).
- **Code:** `crates/domain/src/audio_routing/plugin_input.rs`;
  `crates/application/src/ports/plugin_sounds.rs`,
  `ports/audio/plugins.rs`, `services/audio_inputs.rs`;
  `crates/audio/src/plugin_sound/`, `fan_out.rs`;
  `crates/plugins/src/media/sound.rs`, `sounds.rs`,
  `component/sandbox.rs`, `wit/openrecord-plugin.wit`;
  `crates/ui/src/views/settings/audio_plugins.rs`;
  `apps/desktop/src/plugin_sounds.rs`.
- **Tests:** `apps/desktop/src/plugins_sound_tests.rs`,
  `crates/audio/tests/plugin_input.rs`,
  `crates/audio/src/plugin_sound/feed_tests.rs`,
  `crates/plugins/tests/process_plugin.rs`,
  `crates/plugins/src/component/tests/sound.rs`,
  `crates/plugins/src/media/sound_tests.rs`.
- **Supersedes / superseded by:** amends decision 2 of ADR-0064 for one
  capability: a component may hold `audio-source`.

## Context

The specification lists "plugin-provided audio sources" among the input
nodes. The routing document has `InputKind::Plugin` since its first
version, documented as reserved: the engine gave it no source and it
stayed silent. The capability `audio-source` and its permission text
exist since ADR-0064, but no message carried anything for it, and only a
program could ask for it. It was the last kind of node the engine never
executed.

The mixing thread never waits and never allocates. A plugin may be slow,
stuck, stopped or removed at any moment, and one that runs on this
computer's clock has no clock of its own to be corrected against.

## Decision

1. **Open Record asks, the plugin answers.** `make-sound {seq, ms}` is
   answered with `sound-block {seq, sample_rate, channels, bytes}` and the
   samples, 32-bit floats, interleaved: exactly `ms` milliseconds, or none
   for silence. 8,000 to 192,000 samples a second, as long as `ms` holds
   a whole number of them, and 1 to 8 channels. The size is checked
   against what was asked before a byte is read; a block nobody asked
   for, or of another length, stops the plugin, as ADR-0306 does.
2. **A component may hold it**, and exports `make-sound` of the WIT world
   `sound-source`. The call runs under the limits it already has: its
   `call_budget_ms`, its memory, 256 KiB a call. A sandbox is the better
   place for a synthesiser or a metronome than a program with the user's
   rights. The export and its shape are checked when the package is read.
3. **Host API 0.1.2, manifest format 3.** A message added is a new host
   API version (ADR-0306), and is sent only to a plugin whose manifest
   needs it. A component with `audio-source` says format 3, so a build
   that would refuse the capability says "newer format". A program with
   it stays in format 1, where it was already allowed.
4. **A thread of its own asks ahead**, one per plugin, and only while the
   running routing plays it: blocks of 20 ms, four ahead. 80 ms is more
   than the 50 ms a call may take by default, so a call that uses its
   whole budget once is not heard. The first block fixes the format.
5. **A block is due every 20 ms on the media clock.** When it is not
   there, a silent packet is handed over in its place and counted; the
   late block is dropped. Until it has come nothing more is asked, so
   that what a plugin owes does not make every block after it late too.
   At most eight blocks are asked or kept on the host's side. A plugin
   that does not answer for 2 seconds is stopped by the deadline every
   other question has.
6. **It stands behind the device port**, like files and the network
   (`openrecord-plugin:<identifier>`). The engine's own resampler, channel
   map, drift correction and ring do the rest, and the mixing thread is
   untouched. A plugin that is off, removed or stopped, or that gives
   another format, is a device that went: looked for again after at most
   a second. A block is stamped with the time it is handed over, since it
   was made and not captured.
7. **One sound per plugin**, named `main`. An input that names another
   sound, or whose identifier no plugin can have, is kept as written and
   stays silent. The file format does not change: the kind is in it since
   version 1.
8. **Samples are made safe on the host's side**: not finite becomes
   silence, and the rest stays within 12 dB above full scale.
9. **What the user sees.** Settings > Audio > Sources lists the installed
   plugins that provide sound beside the devices and the applications.
   The row of an input says whether its plugin runs, starts, is off, was
   stopped by a fault, or is not installed any more, and how often it was
   late. The mixer and the patchbay need nothing new: it is an input.

## Options considered

- **A host call that pushes samples.** Simpler for a program, but the
  plugin would set the pace: the host would need a queue for the fast
  one, a rule for what to drop, and a clock to correct. A component has
  no clock at all and could only push from `tick`, once a second.
- **Calling the plugin from the mixing thread.** Refused by ADR-0019: a
  call can take its whole budget.
- **Shared memory rings** (ADR-0064). Not needed: 48 kHz stereo is
  384 KB a second, over pipes that already carry pictures.
- **Keeping components out.** The only way to give a sound would be a
  program that reads whatever the user can read.
- **Several sounds per plugin.** No plugin asks for it. The name is in
  the document, so it can come without a new file format.

## Consequences

- The last kind of input the specification lists is executed.
- A plugin's sound comes 80 ms after it is asked for. For a source that
  reacts to something, such as a key, that is a delay one can hear.
- A plugin that takes a little longer over a block than the block lasts
  is heard with holes, and one that was stuck once is heard again after
  about 100 ms. The row says how many blocks were late.
- `fan_out.rs`, what one reading thread hands to several streams, is
  shared by the network input and this one.
- **Not verified:** nothing was heard by ear or on a real device. The
  shipped app's test runs a component through the real host into the
  real engine over fake devices; a program that makes sound is started
  and gives its blocks (`crates/plugins/tests/process_plugin.rs`), which
  no test then plays in the engine.
