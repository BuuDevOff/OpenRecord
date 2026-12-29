# ADR-0431: Silent, hidden and idle work rests

- **Status:** Proposed
- **Date:** 2026-12-29
- **Authors:** BuuDevOff
- **Related:** ADR-0022 (audio encoding), ADR-0034 (exposure), ADR-0071 (the
  denoiser), ADR-0248 (background shortcuts), ADR-0291 (the studio kept),
  ADR-0358 (less processor time), ADR-0372 (preview rate).
- **Code:** `crates/audio/src/{taps,engine}.rs`, `rt/source.rs`,
  `effects/denoise.rs`; `crates/audio-codecs/src/mf.rs`;
  `crates/application/src/services/audio_encode_hub.rs`,
  `studio/stingers.rs`, `program_preview/rate.rs`;
  `crates/application/src/ports/global_hotkeys.rs`;
  `crates/streaming/src/chat/timed_read.rs`; `crates/ui/src/exposure.rs`.
- **Supersedes / superseded by:** once accepted, amends ADR-0022 (no fan-out
  thread per audio stream), ADR-0248 (no 40 ms timer), ADR-0291 (which stingers
  the start reads) and ADR-0372 (a window without the focus).

## Context

Some work ran at full pace with nobody to use it: a thread woken every few
milliseconds without a tap, five default recorded tracks encoding silence, two
channels of one mono microphone treated twice, pictures a window never presents.

## Decision

1. **The tap thread sleeps while no tap is open.** Opening one wakes it.
2. **A mono device is resampled once** and its denoiser analyses one channel
   while both hold the same bits. They part at the first sample that differs. A
   frame of zeros is not transformed. The samples are the same, bit for bit.
3. **An audio stream has one thread.** The encode loop hands its packets to the
   subscribers. A reliable one gets the 16 packets of room the second thread had.
4. **On Windows, an AAC track that has only been silent does not encode.** It
   gives the encoder's own packet of silence, with the encoder's times and
   count. The first 16-bit sample that is not zero wakes the encoder, which
   first takes the 16 packets of silence before the two held back. It does not
   rest again: a quiet passage is encoded as before.
5. **Twitch chat is looked at every 5 ms, then less often while nothing comes,**
   up to every 50 ms. What comes sets it back to 5 ms.
6. **A press of a background shortcut wakes its reader.** No timer runs.
7. **The preview stage and the Program view draw 30 pictures a second in a window
   without the focus** and without the pointer over it, which is what GPUI
   presents there. Captures keep their rate, so none is opened again. Projectors
   are left out: they are watched without the focus.
8. **The buffer a preview picture is read back into is the one shared.**
9. **The Performance figures and the chat rest while other windows cover them.**
   They read the newest as soon as they can be seen.
10. **At the start, only a stinger that a canvas plays is read.** Another stays
    chosen and is read when the user picks Stinger again.

## Consequences

- A sound that starts after silence is not encoded to the same bytes as before.
  The encoder remembers more than the 16 packets it is given. The tests compare
  both with the sound fed: the error is the same within 5 %, from the first
  packet, and no packet comes later than from the encoder.
- A chat message can be read up to 50 ms later after a quiet moment.
- The first time Stinger is picked after a start on another transition, its
  images are read then, as for a folder just chosen.
- A preview takes about a tenth of a second to go back to its full rate when its
  window gets the focus.
- The gains in the running app are not measured.
