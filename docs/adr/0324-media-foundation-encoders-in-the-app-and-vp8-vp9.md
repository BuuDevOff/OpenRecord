# ADR-0324: The Media Foundation encoders in the app, and VP8 and VP9

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.1c.2 (VP8/VP9, H.264 and HEVC on other GPUs),
  7.2b (AMF, Quick Sync) and 7.3; ADR-0062 and ADR-0237 (the Media
  Foundation backends), ADR-0009 (rav1e), ADR-0018 (NVENC), ADR-0061
  section 14 (the scene on the program pipeline), ADR-0090 (one encoder
  for Record and Go Live), ADR-0180 (the camera's read-back), ADR-0263
  (the saved encoder settings), ADR-0321 (scenes on the software encoder).
- **Code:** `crates/encoding/src/media_foundation/` (`choice.rs`,
  `enumerate.rs`, `mapping.rs`, `encoder.rs`, `backend.rs`,
  `asynchronous_tests.rs`); `apps/desktop/src/recording/plan.rs`
  (`VideoPath`), `apps/desktop/src/recording/windows/media_foundation.rs`
  and `software_scene.rs`.
- **Supersedes / superseded by:** none. It extends ADR-0237.

## Context

ADR-0237 wrote the Media Foundation backends, and the app did not use
them: a computer without an NVIDIA GPU records its canvases with rav1e,
made smaller than 640 x 360 pixels at 30 fps at most (ADR-0321), in AV1,
which only a custom server takes from a stream. The asynchronous path every hardware
MFT needs was not run by any test, and no test may open a hardware
encoder. VP8 and VP9 had no encoder at all, although Matroska and WebM
hold them.

Read on the development machine (Windows 11): the VP9 Video Extensions,
a Store package Windows carries, register one synchronous encoder MFT,
`VP9VideoExtensionEncoder`, for both VP8 and VP9 from NV12. It takes every
`ICodecAPI` property ADR-0237 sets. Its `IsModifiable`, and that of
Microsoft's H.264 and HEVC encoders, returns `E_NOTIMPL`. Setting
`AVEncCommonMeanBitRate` on a running encoder changes the H.264 stream's
rate; the HEVC encoder takes the value and keeps the old rate.

## Decision

### 1. VP8 and VP9 through the same backends

The two codecs join `MF_CODECS` with the subtypes `MFVideoFormat_VP80`
and `MFVideoFormat_VP90`. The software backend opens the extension's MFT,
known by its name as the HEVC one is; the hardware backend opens a GPU's
VP9 MFT when the driver registers one (Intel's does). Packets are
`PacketFraming::Raw`, one frame each, with no configuration record; the
profile is VP9's 0, and VP8 sets none. B-frames are refused by name: the
codecs have none and the MFT takes the property in silence.

### 2. A session changes its rate

`VideoEncoder::switch_rate` (ADR-0090) works on every Media Foundation
session. An H.264 bitrate changes on the running MFT. Any other change
(constant quality to a constant bitrate, or a bitrate of another codec)
opens a second session of the same MFT; it is refused when its parameter
sets differ from those containers already hold; then the first session is
drained and the second takes its place, its first picture a keyframe.

### 3. The app takes a Media Foundation H.264 encoder without NVENC

`VideoPath` gains `MediaFoundationH264 { hardware }`. When NVENC does not
offer H.264, the program is composed on the default adapter's Direct3D 11
device as ADR-0321 composes it for rav1e, each frame read back once, and
encoded at its canvas's own size and rate. Record and Go Live share the
encoder, and a canvas or a destination that asks for its own encode gets
one, HEVC included where the GPU's encoder makes it. A computer with no
graphics card composes on WARP, as the capability report says (ADR-0167),
and Microsoft's encoder encodes. rav1e stays for a computer where Direct3D
11 makes no device at all, or with no H.264 encoder (Windows N without the
Media Feature Pack).

The status line and the Output page name the first encoder listed, the
adapter's vendor first, then the software one; listing opens nothing. A
driver registers its MFT whether or not it takes the settings, so the
first start of Record or Go Live gives it a trial: a session with a
recording's settings, eight grey frames, the switch to a stream's bitrate,
eight more, and a drain. One that fails is logged and left for the next,
for that start and every later one.

After a lost GPU, a start takes a new device only for the same path, so a
driver being replaced never moves the user to another encoder.

### 4. The asynchronous path is tested on an MFT made in the test

The test wraps Microsoft's software H.264 encoder in a COM object that
follows the asynchronous model: locked until unlocked, input only on
request, outputs announced and handed out in samples of its own, a drain
that ends with an event. The session must write byte for byte what it
writes on the plain encoder.

The bound on a picture's size is now 4096 on either side, for the Mobile
canvases ADR-0237's 4096 x 2304 refused.

## Options considered

- **The AMF and oneVPL SDKs.** More control (textures without a
  read-back, more settings), but each needs its headers or a new
  dependency and hardware to test on. The MFTs are those vendors' own
  encoders, already on the machine.
- **libvpx.** A C library to build and ship; the MFT is libvpx.
- **Descriptors trusted without a trial.** No probe cost, but a user with
  an MFT that refuses the settings could record nothing.
- **Software H.264 only.** Fully tested here, but it leaves the GPU's
  encoder idle on AMD and Intel computers.

## Consequences

- Positive: canvases at their own size and one encoder for Record and Go
  Live on every Windows computer, H.264 that every platform takes, and VP8
  and VP9 streams.
- Negative: each frame is read back and copied on this path; the software
  encoder uses the processor at the canvas's size, 1080p60 by default.
- A change of rate that needs a second session adds a keyframe.

## Not verified

- Any hardware MFT: no AMD, Intel or NVIDIA MFT was opened, by a test or
  by hand, so their settings, records and speed are unknown. The trial and
  the software encoder behind it are what a user falls back on.
- The processor time of 1080p60 on the software encoder.
- VP8 and VP9 are not offered by the app's Record, which writes H.264 or
  AV1; the encoder port, the muxers and the tests use them.
- VA-API and VideoToolbox: Linux and macOS come after V1.
