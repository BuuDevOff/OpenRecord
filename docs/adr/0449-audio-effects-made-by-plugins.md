# ADR-0449: Audio effects made by plugins, in the chains of the mixer

- **Status:** Proposed
- **Date:** 2026-12-30
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 12.9c; ADR-0064 (kinds of plugin and capabilities),
  ADR-0071 (effect chains), ADR-0156 (third-party audio effects out of
  process), ADR-0200 (latency compensation), ADR-0269 (confined processes),
  ADR-0306 (the messages), ADR-0342 (the sound of a plugin as an input).
- **Code:** `crates/domain/src/audio_routing/plugin_effect.rs`;
  `crates/application/src/ports/plugin_effects.rs`;
  `crates/audio/src/effects/plugin.rs`; `crates/plugins/src/effects.rs`,
  `media.rs`; `crates/ui/src/views/production/mixer/plugin_effects.rs`;
  `apps/desktop/src/plugin_sounds.rs`.
- **Tests:** `crates/plugins/tests/effect_in_the_mixer.rs`,
  `crates/audio/src/effects/plugin_tests.rs`,
  `crates/audio/tests/effects_no_alloc.rs`,
  `crates/plugins/src/media/tests.rs`.
- **Supersedes / superseded by:** none.

## Context

A plugin could hold `audio-effect` and answer `process-audio` since ADR-0306,
but the mixer offered no place for one. The mixing thread never waits,
allocates or calls the system, and a plugin is another process that may be
slow, stopped or gone at any moment.

## Decision

1. **An effect plugin stands in a chain like the other effects**, on any
   source, bus or track, with the same bypass and wet/dry mix. It has no
   control on its card: a plugin keeps its own settings. The routing file has
   version 15 and names the plugin by its identifier. One that is not
   installed keeps its place, and the card says so.
2. **A constant 20 ms.** A block of 10 ms goes to a thread of the effect's own
   and is played two blocks later. The latency is the same when the plugin
   answers, is late, is off, or is not installed, so nothing moves when it
   comes or goes, and ADR-0200 lines up the other paths.
3. **What does not come back in time is heard as it was**, and counted on the
   card. The processed sound fades in over 10 ms; when it goes missing, the
   step to the sound as it was wears off over 10 ms.
4. **The two threads exchange a fixed set of blocks over rings.** The mixing
   thread takes no lock and makes no system call, so the other thread looks for
   the next block: 8 ms after the last, then every millisecond; every 20 ms
   while the effect is bypassed or its plugin does not run.
5. **Host API 0.1.3 numbers the places.** `process-audio` carries `instance`,
   and `end-audio {instance}` says that a place is gone. A plugin used twice, or
   whose chain is rebuilt while the old one fades out, keeps what it remembers
   of each apart. The mixer offers only plugins built for 0.1.3.
6. **The path of the sound goes before what can wait.** The threads between the
   mixer and the plugin are raised as audio threads, and Windows starts the
   process of an audio effect above the normal priority. Its share of the
   processor stays capped by its job.
7. **Samples are made safe**, as in ADR-0342: not finite becomes silence, and
   the rest stays within 12 dB above full scale.

## Measured

`how_often_a_block_comes_back_too_late`, a debug build, on Windows 11 with the
app's launcher and priorities, 20 seconds each, the template that halves the
level:

| | Without point 6 | With it |
|---|---|---|
| Computer as it is | 0 of 2,000 | 0 of 2,000 |
| Every processor kept busy | 292 of 2,000 | 0 of 2,000 |

## Options considered

- **One block of latency** (ADR-0156 plans it for shared memory rings). Two
  pipes and four threads leave too little room in 10 ms.
- **One place per plugin.** Simpler, but a noise filter is wanted on every
  microphone.
- **Waking the plugin from the mixing thread.** A system call, refused by
  ADR-0019.
- **WebAssembly components.** Left out: the capability is for programs only
  (ADR-0064). Nothing here stands in their way.

## Consequences

- A chain with a plugin delays its node, and through ADR-0200 every output, by
  20 ms. The timestamps of the video are not moved for it.
- Each place costs a thread that wakes a few hundred times a second while it
  is heard.
- The identifiers of the plugins named in the routing are kept in memory until
  the app ends, so that an effect stays a small value to copy.
- An older build sets a version 15 routing file aside.
- On Linux and macOS the process of the plugin has the normal priority. What
  that gives on a busy computer was not measured. On GitHub's macOS machine,
  before point 6 was used in the test, most blocks came back too late.
- **Not verified:** nothing was heard by ear or on a real device.
