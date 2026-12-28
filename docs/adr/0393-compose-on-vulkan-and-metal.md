# ADR-0393: Scenes are composed on the graphics card on Linux and macOS

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** ADR-0017 (Direct3D 11 compositor, tolerance), ADR-0030
  (preview on the GPU), ADR-0079 (transitions), ADR-0103 (blend modes),
  ADR-0106 (device loss), ADR-0127 and ADR-0198 (filters), ADR-0355 (one
  device for the previews).
- **Code:** `crates/gpu/src/portable/`, `crates/gpu/src/params.rs`;
  `crates/compositor/src/wgpu_compositor.rs`, `wgpu_preview.rs`,
  `wgpu_uploads.rs`, `engine_params.rs`, `kept_uploads.rs`.
- **Tests:** `crates/gpu/tests/portable_device.rs`,
  `crates/compositor/tests/wgpu/`.
- **Supersedes / superseded by:** none.

## Context

Outside Windows, only the CPU reference composed scenes. It takes about
70 ms for a 1080p frame of three layers, where 60 frames a second leave
16.7 ms.

## Decision

1. The card is reached through `wgpu` 31, on Vulkan and on Metal, with no
   other back end. GPUI already draws the interface with this version, so
   no crate is added to `Cargo.lock`. The Vulkan loader is opened at run
   time: without it, or without a driver, there is no adapter, the error
   says so, and the caller composes on the CPU.
2. The passes are the Direct3D 11 shaders ported to WGSL, operation for
   operation, as compute shaders on storage buffers. The canvas is a
   buffer of 32-bit floats and the blend is computed in the shader:
   blending on such a render target is not something every card offers.
   A buffer is also read back without the padding of texture rows.
3. The geometry, the numbers given to the shaders and the choice of what
   to upload are the same code on Direct3D 11, Vulkan and Metal. The CPU
   reference still defines the pixels, within the tolerance of ADR-0017.
4. Sources and frames are in CPU memory. A source is uploaded once while
   it does not change. A frame is read back before the call returns:
   nothing is delayed, and order and timestamps are those of the calls.
5. Filters run on the CPU reference and their copies are kept, as for the
   CPU sources of the Direct3D 11 compositor.
6. The default adapter is the first one that is not software. A software
   adapter (lavapipe) is used only when asked for.

## Options considered

- **Render passes, as on Direct3D 11.** The blend unit works on 32-bit
  float targets only where the card offers it; 16-bit floats would not
  match the reference.
- **`ash` and `objc2-metal` directly.** Two ports of every pass and much
  `unsafe` code, to save little.
- **A ring of read back buffers.** The card works on the next frame while
  one is read, at the price of a frame of delay and of a flush at each
  end. Not needed at the times measured; it can be added inside the
  engine.

## Consequences

- One 1080p frame of a changing display, a still image and a text, NV12
  read back, in release (`tests/wgpu/measure.rs`), median and 95th
  percentile:

  | Where | CPU reference | This compositor |
  |---|---|---|
  | lavapipe (Mesa 22.3.6, 16 threads), a software driver | 72.2 / 89.2 ms | 26.0 / 32.8 ms |
  | Metal, "Apple Paravirtual device" of GitHub's macOS machine | 69.0 / 90.0 ms | 14.3 / 32.8 ms |
  | Vulkan, RTX 3090 Ti, Windows driver 621.40 | 94.9 / 100.7 ms | 2.4 / 3.3 ms |

  The last line is a build made for the measurement only: Windows keeps
  Direct3D 11. No physical card was measured under Linux, nor a real Mac.
- Each frame crosses the bus twice: 8 MB up for a 1080p display that
  changes, 3 MB down. Captures that stay on the card (DMA-BUF, IOSurface)
  and encoders that take its textures would avoid it; a
  `SourceTexture` made from an imported texture is where they would enter.
- A canvas takes 16 bytes a pixel, 33 MB at 1080p, and as much again once
  a transition was drawn. A canvas larger than the device's largest buffer
  is refused.
- HDR (P010) canvases stay on Windows.
- WGSL cannot ask that a multiply and an add stay separately rounded, so
  scenes match within one code rather than bit for bit. Fits are exact.
