# ADR-0459: Plugins that listen to a sound

- **Status:** Proposed
- **Date:** 2026-12-31
- **Authors:** BuuDevOff
- **Related:** ADR-0019 (the audio engine and its taps), ADR-0064
  (capabilities), ADR-0215 (plugin processes), ADR-0449 (audio effects made by
  plugins), ADR-0450 (settings of a plugin), ADR-0456 (the crate for plugins).
- **Code:** `crates/application/src/ports/sound_choices.rs`,
  `crates/application/src/ports/sound_analysis.rs`,
  `crates/audio/src/analysis.rs`, `crates/audio/src/analysis/measure.rs`,
  `crates/plugins/src/listeners.rs`, `apps/desktop/src/plugin_analysis.rs`.
- **Tests:** `crates/audio/tests/sound_analysis.rs`,
  `crates/plugins/tests/sound_to_a_plugin.rs`, and beside the code.
- **Supersedes / superseded by:** none.

## Context

A plugin that draws a spectrum or moves with a voice needs to know what a sound
is like, up to 60 times a second. Until now it could only stand in the chain of
the mixer as an effect, be given every sample, and delay the sound by 20 ms.

## Decision

1. **Open Record analyses, the plugin is told.** It is given levels, bands and
   points of the wave. The capability is `audio-analysis`, in manifest format 6,
   for media plugins and scripts, from host API 0.1.4. Its risk is elevated: it
   tells when somebody speaks, and the wave is close to the sound itself. A
   plugin may ask 512 points of the last 43 ms, 60 times a second: the asks
   overlap, so one that kept them all holds a rough copy of the sound, about
   what a telephone carries. The owner chose (2026-12-31) to keep the wave as
   precise as it is and to say so: the consent text names the wave, how often
   it is told, and that a rough copy of the sound could be rebuilt. It no
   longer says that no recording is given.
2. **A sound is named by the identifier of the routing document**: empty for the
   whole mix, `input-3`, `bus-7`, `track-1`. The document never gives the same
   identifier twice, so the text lasts across launches and renames, and that of
   a removed sound names nothing. It holds nothing the user wrote.
   `sound_choices` lists the sounds, `SoundChoice` reads and writes the text.
3. **A sound is heard after its fader.** A muted microphone is silent for the
   plugin too. `TapId::Input` lets a tap read a source.
4. **One tap for each sound**, whoever listens to it. The mixer copies its block
   into the ring of the tap and goes on: it never waits for a listener. The
   engine keeps 16 taps for this. A seventeenth different sound is refused
   (`over-quota`), so a recording never finds the taps taken.
5. **One thread for every sound.** It starts with the first listener and ends
   within 0.1 seconds of the last. It sleeps until the next listener's turn, and
   listeners of the same rate have the same turns and share one transform.
6. **The newest or nothing.** One message for each listener waits for the plugin
   at most. While it does, the turn is left out. A sound that is silent (85 ms
   under -90 dBFS) is told once, with zeros, then not at all until it is heard
   again.
7. **A sound that is not there is no error.** It is silent, and looked for every
   second: the engine may start after the plugin, and an undo brings a source
   back.

## What the numbers are

- **Bands**: 20 Hz to 20 kHz in steps of the same ratio, from the last 4,096
  samples (85 ms) under a Hann window. A band is its strongest frequency, and a
  tone reads its own level or up to 1.42 dB less.
- **Peak**: the highest sample since the message before. **RMS**: the last 50 ms.
- **Wave**: the last 2,048 samples (43 ms), both sides mixed. A point is the
  sample that goes furthest in its share.
- A mono sound is on both sides. A surround one is folded to stereo.

The transform is the one of the noise suppression (ADR-0071). Both sides go
through it at once. No dependency is added.

## Measured

`cargo test --release -p openrecord-audio --test sound_analysis -- --ignored
--nocapture`, Windows 11, 2026-12-31, other builds running, 10 seconds each, at
60 times a second with 128 bands a side and 512 points. Processor time of the
whole test process beyond that of the mixer alone, as a share of one core:

| Sounds | Listeners of each | More |
|---|---|---|
| 1 | 1 | 0.78 % |
| 1 | 8 | 1.56 % |
| 3 | 8 | 4.53 % |

Each listener was told 567 to 573 times in 10 seconds. Writing the messages to
the plugin's pipe is not in these figures.

## Consequences

- A bin is 11.7 Hz wide. Under about 200 Hz, narrow bands next to each other
  read the same bins, and a tone shows in the ones beside it too.
- The text of a sound belongs to one routing document. Under another one it
  may name another sound or none.
- A plugin that stops reading may still find old messages in the system's pipe,
  after the one that waits here. It misses its heartbeat and is stopped.
- A plugin can still guess at speech from the bands, and at loud words from
  their shape. That is why the risk is elevated.
- Components (WebAssembly) are not offered it: their interface has no function
  for it.
