# ADR-0401: NVENC on Linux, from frames in CPU memory

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** ADR-0018 (NVENC on Windows), ADR-0050 (allocation-free hot
  path), ADR-0060 (an encoder ends with its device), ADR-0090 (rate
  switching), ADR-0167 (capability report), ADR-0360 (AV1), ADR-0382 (one
  program pipeline on every system), ADR-0393 (scenes composed on Vulkan).
- **Code:** `crates/nvenc/` (`cuda.rs`, `guid.rs`, and the modules
  `device`, `library`, `session` and `encoder`, each with a file per
  system); `apps/desktop/src/recording/graphics/portable.rs` and
  `portable/nvenc.rs`.
- **Tests:** `crates/nvenc/tests/nvenc_live.rs` (Windows and Linux),
  `crates/nvenc/tests/nvenc_linux_live.rs`.
- **Supersedes / superseded by:** none.

## Context

NVIDIA's VA-API driver only decodes, so on Linux an NVIDIA card has to be
reached through NVENC. ADR-0018 opens NVENC on a Direct3D 11 device and
gives it textures. Linux has neither, and scenes come out of the compositor
in CPU memory there (ADR-0393).

## Decision

1. **One encoder, two ways in.** The settings, the session calls, the rate
   switch, the packets, the timestamps and the errors are the same code on
   both systems. Only the device and the input differ, behind modules of
   the same name: a Direct3D 11 device and mapped textures on Windows, a
   CUDA context and NVENC's own input buffers on Linux.
2. **Libraries of the driver only.** `libnvidia-encode.so.1` and
   `libcuda.so.1` are opened by name when NVENC is asked for, with
   `libloading` (ISC), which the capture crate already uses. Without them
   the app starts as before, the capability report says that NVENC is
   absent, and another encoder is chosen. The CUDA toolkit is not needed to
   build or to run.
3. **Where the declarations come from.** For NVENC, `sys.rs` as it was, and
   for the two input buffer structures, their versions, their four entry
   points and the CUDA device type, the crate `nvenc` 0.1.0 (MIT) read on
   docs.rs. For CUDA, the documentation of the crate `cust_raw` 0.11.3 (MIT
   OR Apache-2.0) on docs.rs: eight functions, two error codes and one
   flag. No NVIDIA header was read, and neither crate is a dependency.
4. **The context lives with its users.** It takes memory of the card, so it
   is made for the first encoder or probe, shared by those of the same
   device, and destroyed with the last. It is made current on the thread
   for the time of the calls and never left so: an encoder is opened, fed
   and dropped on different threads.
5. **Inputs.** There is one input buffer for each picture in flight. A
   frame is copied into it, row by row, at the pitch the driver gives.
6. **The card.** The app composes on the NVIDIA card where Vulkan lists it,
   and otherwise on what it composes on by default. A card chosen in the
   settings is found in CUDA by its name.

## Options considered

- **CUDA memory registered with NVENC, or a Vulkan image shared with
  CUDA.** It would avoid copies once captures stay on the card. Today the
  frame is in CPU memory already, and it would take more CUDA functions.
- **A CUDA binding as a dependency.** `cust_raw` links to the CUDA library
  when the app is built; the app would not start without the driver.
- **FFmpeg's NVENC.** A large library for one encoder that exists here.

## Consequences

- H.264 and HEVC work as on Windows. AV1 uses the same path and is offered
  by the cards that list it (GeForce RTX 40 and later); no such card was
  there to try it.
- Each picture is copied once more than on Windows, 3 MB at 1080p.
- Two cards of the same model cannot be told apart by name: the first one
  encodes.
- An NVIDIA driver 570 or newer is needed, as on Windows.
- What was run, on 2026-12-28, is an RTX 3090 Ti in an Ubuntu 24.04
  container under WSL2, with the driver 621.40 of Windows behind it. It is
  not a native Linux driver, which remains to be tried. There, ffmpeg
  decoded H.264 and HEVC clips up to 1080p with every bar edge, colour,
  time and keyframe in place, and the bitrates on 640×360 noise were those
  of Windows:

  | kb/s | Constant quality | Switched to CBR 1000 | Switched back |
  |---|---|---|---|
  | H.264, WSL2 | 8737 | 1001 | 6827 |
  | H.264, Windows (ADR-0090) | 8766 | 1004 | 6836 |
  | HEVC, WSL2 | 2693 | 1027 | 2693 |
  | HEVC, Windows (ADR-0090) | 2697 | 1027 | 2696 |

  The app's own probe chose NVENC there and its Record launcher made a
  256×144 file of a scene, which ffmpeg decoded. Vulkan listed no NVIDIA
  card in that container, so the scene was composed on the processor:
  composing on the same card, and finding a chosen card by its name, were
  not tried. The memory the context takes was not measured.
- The capability report plans its encoder from Direct3D 11 facts, which
  Linux has none of: its plan does not name NVENC there, even where the
  launchers use it.
