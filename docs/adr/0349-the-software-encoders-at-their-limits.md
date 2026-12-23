# ADR-0349: The software encoders at their limits

- **Status:** Proposed
- **Date:** 2026-12-23
- **Authors:** BuuDevOff
- **Related:** `TASK.md` sections 2, 7 and 13; ADR-0009 (rav1e), ADR-0237
  and ADR-0324 (Microsoft's encoders), ADR-0321 (small canvases for
  rav1e), ADR-0162 (the transport bar's meters), ADR-0263 (encoder
  settings), ADR-0267 (Stats panel), ADR-0330 (why an encoder is used).
- **Code:** `crates/encoding/src/software_av1.rs` (`FINEST_QUANTIZER`);
  `crates/application/src/services/software_encoding.rs`;
  `crates/application/src/services/recording/live_meter.rs`;
  `crates/ui/src/keep_up.rs`; `crates/ui/src/views/settings/video/memory.rs`;
  `apps/desktop/src/stats/own_recordings.rs`;
  `apps/desktop/src/recording/windows/software_load.rs`.
- **Tests:** `crates/encoding/tests/rav1e_still_scene.rs`; the tests
  beside each file above; `apps/desktop/src/recording/sound_tests/slow_encoder.rs`.
- **Supersedes / superseded by:** none.

## Context

Without an encoder on a graphics card, Record and Go Live encode with
Microsoft's H.264 encoder or, without it, with rav1e. Three limits were
not handled.

**rav1e's rate control overflows.** With a bitrate rather than a quality,
rav1e 0.8.1 aims each frame at a finer quantizer when the picture spends
less than its share, and learns the next aim from the last. On a picture
that cannot spend its bitrate this has no end: the 64-bit logarithm in
`rate.rs` (line 1116) overflows. Measured at 30 fps, a keyframe every
2 s, the fastest preset:

| Picture | Rate | Overflows after |
|---|---|---|
| Black, 640×360 | variable, 1000 kb/s (Go Live's own) | 185 pictures, 6 s |
| Black, 160×96 | variable, 1000 kb/s | 195 pictures |
| Still desktop, 160×96 | variable, 1000 kb/s | 323 pictures, 11 s |
| Black or still, 160×96 | constant, 1000 kb/s | 49 and 55 pictures, 2 s |
| Noise, 160×96 | constant, the most the settings take | 47 pictures |
| Any of them | 1 kb/s | not in 400 pictures |
| Pointer moving on a still desktop, 640×360 | variable, 1000 kb/s | not in 600 pictures |

So a waiting screen or a still window at a usual bitrate reaches it. A
debug build panics. A build with rav1e's checks off, as a release build
has them, goes on from the wrapped value:

- While the picture stays still the file is right: black at 640×360 for
  15 s and at 160×96 for 30 s decodes to black, at 5 to 7 kb/s.
- What comes after is not always. A still 160×96 scene for 10 s, then a
  busy one, variable 500 kb/s: one second at 3170 kb/s, then three at 5 to
  7 kb/s with a picture 12 to 20 dB from its source, before the rate
  comes back. Every packet still decodes.

A recording with nothing changed in Settings uses a constant quality and
never reaches it. Go Live with rav1e does with nothing changed.

**The memory is not said.** A session holds, measured on this computer:

| Encoder | 640×360 | 1280×720 | 1920×1080 | 2560×1440 | 3840×2160 |
|---|---|---|---|---|---|
| rav1e, heap | 41 MB | 133 MB | | | about 1.2 GB (from 144 bytes a pixel) |
| Microsoft's H.264, private bytes | | 104 MB | 170 MB | 245 MB | 447 MB |

The app never gives rav1e more than the pixels of 640×360 (ADR-0321), so
the gigabyte of a 3840×2160 canvas is not reached: there the cost is the
number of canvases, twice when they are recorded and streamed.
Microsoft's encoder takes each canvas at its own size.

**An encoder that does not keep up is not said.** The queues before the
encoder fill, and new pictures are left out where they are captured; the
picture before stays longer. The bar's indicator and the Stats panel
counted this for the program's pipelines, but a recording on a pipeline of
its own (rav1e, VP9) only at its stop. No text said what to do.

## Decision

1. Both bitrate modes of rav1e get a lowest quantizer of 40, which is
   quality 8 of the app's scale. rav1e applies it after the step that
   drifts, so its aim stays where it is. No setting reaches rav1e without
   it. rav1e is not patched.
2. 40 rather than 1, which is enough against the overflow: the floor is
   also what the pictures after a cut are encoded at before the rate
   control has seen them. In the case above the second after the cut takes
   1997 kb/s with a floor of 1, 1589 with 40 and 1155 with 80, and still
   pictures are 56, 46 and 41 dB from their source. The
   last is the first that would be low for a still text.
3. The memory the encoders need is estimated from the canvases turned on,
   the encoder in use, and whether Record and Go Live share it: 8 MB and
   144 bytes a pixel for rav1e, 75 MB and 46 bytes a pixel for
   Microsoft's, never less than measured. When it is more than half of
   the memory free, Settings > Video says so under the canvases, with both
   figures and what to do, before anything starts. The memory is read
   off the UI thread, only while that page is drawn and only where the
   processor encodes.
4. A recording on a pipeline of its own gives its counters while it runs.
   The bar's indicator and the Stats panel count it with the others.
5. The window reads those counters once a second. When at least 5 % of the
   pictures are left out over ten readings, and still over the last five,
   and the encoder runs on the processor, one notification a run says how
   many, that the sound is complete, and what to change: a faster preset
   if there is one; else a smaller canvas or a lower frame rate; for
   rav1e, which takes every canvas small, a lower frame rate, fewer
   canvases or less work beside it. The app changes nothing by itself.

## Alternatives considered

- **Constant quality instead of a bitrate for easy pictures.** A stream
  needs a bitrate, and whether a picture is easy is known too late.
- **A patched rav1e.** The project does not patch its dependencies, and
  waiting for another release leaves the fault in the app.
- **Refuse to start when memory is short.** The figure is an upper bound
  and what is free changes; the user decides.
- **The same notification for graphics cards.** Their losses have other
  causes and remedies. The indicator still counts them.
- **Lower the size or the rate by itself.** Neither can change inside a
  running file or stream.

## Consequences

- A still picture at a high bitrate in AV1 is no longer encoded finer than
  quantizer 40; its file is smaller.
- The estimate is of the encoders alone, not of the pictures waiting for
  them or of the scene. On other processors rav1e and Microsoft's encoder
  may hold more with more threads; that was not measured.
- The encoder is known once Production has asked for Record's status,
  right after the window opens. Before that nothing is said, and nothing
  is probed for it.
- What a VP9 recording needs (ADR-0343) is not in the estimate. When VP9
  does not keep up beside a graphics card's encoder, the bar counts the
  pictures lost but no notification says it.
- rav1e's overflow in a build whose rav1e has the checks off was measured
  on the test build with those checks off, not on the installed app.
