# ADR-0388: The graphics card encodes on Linux through VA-API

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** ADR-0062 and ADR-0237 (Media Foundation, the same place on
  Windows), ADR-0090 (a rate changes while a stream runs), ADR-0097 (rav1e,
  the encoder without a card), ADR-0018 (NVENC).
- **Code:** `crates/encoding/src/vaapi.rs` and `crates/encoding/src/vaapi/`,
  `crates/encoding/tests/vaapi_calls.rs`, `crates/encoding/tests/vaapi_live.rs`.
- **Supersedes / superseded by:** none.

## Context

Linux had one encoder, AV1 on the processor. Platforms take H.264. The owner
decided: VA-API when the card has it, else AV1 on the processor, no openh264,
and no patented codec shipped by the project.

## Decision

1. **H.264 and HEVC through VA-API**, 8-bit NV12 from CPU frames. The driver
   of the card encodes; the app ships no codec.
2. **libva is loaded when an encoder is looked for**, `libva.so.2` and
   `libva-drm.so.2`, with `libloading` (ISC, already in the lock file). The
   app starts without them, and a sentence says what is missing: the library,
   a render node, the right to open it, a driver, an encoder.
3. **The interface is written by hand** from libva's MIT headers. A test
   compiles a C program and compares every size, offset, bit and constant.
4. **What the driver answers decides**: profile, entry point, rate control,
   and the headers it wants written for it. Constant quality is the ICQ mode,
   or a constant QP where a driver has none (Mesa).
5. **One reference picture, no B-frames**, two pictures in flight. A packet
   comes out one frame after its picture at the latest.
6. **The configuration record comes from the driver's own stream**: a grey
   picture is encoded at open. Keyframes that lack the parameter sets get
   them.
7. **A new bitrate goes to the running encoder.** Another rate control opens a
   second one, refused if its record differs from the running stream's.
8. **Pictures go straight into the surface's memory** (`vaDeriveImage`), or
   through an image (`vaPutImage`) where a driver refuses. With Mesa always
   through an image: version 22 describes both planes and may map only the
   first. Its Direct3D 12 driver is written to directly, because it encoded
   old luma after `vaPutImage`.
9. **Mesa's status of a coded buffer is not read**: version 22 leaves it as
   the memory was.

## Consequences

- A backend of the kind `HardwareVaApi`, `hardware.vaapi`, with the
  functions the Media Foundation one has.
- NVIDIA's cards are not served on a normal Linux system: the VA-API driver
  for them only decodes.
- Looking for encoders starts each card's driver, which takes time and
  memory. The caller keeps the answer.
- `vaSyncSurface` has no time limit: a card that hangs holds the encoder
  thread.
- A constant bitrate is held as the driver holds it. The Radeon tried gave
  half the H.264 bitrate for four seconds, then all of it; ffmpeg gets the
  same from it.
- A frame is copied by the processor. Reading GPU surfaces is later work.

## Alternatives considered

- **Vulkan Video**, through `ash`, already in the lock file. One interface for
  AMD, Intel and NVIDIA, and frames that need not leave the card. It asks for
  recent drivers, and for the session, the reference pictures and all
  headers to be managed here. The better second step, NVIDIA being the reason.
- **NVENC on Linux:** the crate `openrecord-nvenc` has the interface already;
  it needs another way to give it frames than Direct3D 11.
- **A crate for libva:** the maintained ones link it at build time, so the app
  would not start without it.
- **FFmpeg:** LGPL, not linked in this project.

## Verification

- The headers are decoded by ffmpeg to the exact pixels of a hand-made H.264
  stream, and read field by field for H.264 and HEVC.
- A libva without a card, in C against the real headers, checks the order of
  the calls, the references and that nothing is left.
- `vaapi_live` ran on Mesa 22.3.6's Direct3D 12 driver in a container over
  WSL2, on an AMD Radeon and an NVIDIA RTX 3090 Ti: H.264 and HEVC, four rate
  controls, 1920x1080 and 1000x562, changes of rate, decoded by ffmpeg. There,
  Microsoft's `libd3d12core.so` crashed the process when a thread that had
  used it ended after the display was closed. The runs passed with that
  library loaded beforehand (`LD_PRELOAD`). Not seen elsewhere, nor looked for
  on a native driver.
- Not run: any native Linux driver (Intel's `iHD`, AMD's `radeonsi`), so
  neither the copy through an image on a card, the low power entry point, the
  ICQ mode, nor HEVC predicted from both lists. H.264 headers written for a
  driver only met the libva without a card.
