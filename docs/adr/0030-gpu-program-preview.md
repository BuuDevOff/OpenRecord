# ADR-0030: Program preview drawn on the GPU

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-13
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 4.7a (this decision), 4.6b (GPU texture
  interop), 2.1d.2b (GPU scene compositor); ADR-0008 (Windows display
  capture and its CPU read back), ADR-0017 (GPU texture interop and the
  shared Direct3D 11 device), ADR-0028 (program preview of the active
  scene).
- **Supersedes / superseded by:** none

## Context

ADR-0028 draws the program preview on the CPU (`CpuPreviewRenderer`) and
lists a Direct3D 11 output as its follow-up. The owner found the preview
too slow and asked for 250 frames a second or more. Measured before this
change (`docs/benchmarks.md`, "Program preview on the GPU"), in release:

- the CPU renderer draws a 3440×1440 display fitted into a 1920×1080
  preview in 38.3 ms (3.8 ms at 640×360, 15.7 ms at 1280×720), which caps
  a 1080p preview near 26 frames a second;
- through the preview service, a synthetic display changing 60 times a
  second was published 20 times a second at 1920×1080 and 12 times at
  2560×1440, 75 ms and 143 ms after capture on average;
- every captured frame is first read back to the CPU by the capture
  (ADR-0008), 7.6 ms per 3440×1440 frame in the capture callback here.

Recording already stays on the GPU: capture textures go through
`ComposeEngine` to NV12 and NVENC (ADR-0017). GPUI 0.3 on Windows has no
surface for an external texture, so a preview frame must reach the UI as
CPU pixels (`PreviewFrame`): something has to be read back, but it can be
the small preview rather than every full-size capture.

## Decision

1. **A Direct3D 11 renderer behind the existing port.**
   `D3d11PreviewRenderer` (`openrecord-compositor`, Windows) implements
   `PreviewRenderer`, whose shape does not change. Its passes are
   `PreviewEngine` in `openrecord-gpu`, where the unsafe Direct3D calls
   already live.
2. **The recording's layer pipeline, at the preview's size.** The shaders,
   constants, blend and rasterizer that draw scene layers move from
   `ComposeEngine` into `LayerPipeline`, which both engines use. The
   preview is therefore drawn like the program: it matches
   `CpuSceneCompositor::compose_rgb` within the ADR-0017 tolerance.
3. **Only the preview is read back.** The layers are drawn on a float
   canvas of the preview's size (any size from 1×1 to 8192×8192, odd
   ones included). `to_bgra.hlsl` quantizes it into 8-bit BGRA rows with
   the rounding of the NV12 passes, into an `R8G8B8A8_UINT` texture
   written blue first, which is copied into a ring of three staging
   textures. The targets and the ring are reallocated only when the size
   changes.
4. **Waiting without holding the shared context.** A read maps its
   staging texture with `D3D11_MAP_FLAG_DO_NOT_WAIT`, takes the context
   guard only for each try and for the unmap, and copies the rows out
   between them (ADR-0017 forbids holding the guard across a wait). It
   yields for 2 ms, then sleeps 0.2 ms between tries, and reports the GPU
   as stuck after 2 s.
5. **`render` returns the frame it was asked for.** Returning the
   previous frame, which would never wait, breaks the port's contract:
   a still scene is drawn once, and a resized preview must show its new
   size. `render` therefore submits and waits for its own frame.
   `submit` and `read` expose the ring to a caller that can show frame
   N − 1 while the GPU draws frame N (phase 2).
6. **Sources are uploaded once.** A `"d3d11"` GPU frame of the same
   device is drawn where it is. A CPU frame is uploaded and kept while the
   same frame is drawn again, keyed by its buffer (`Arc` identity, the
   clone held so the address cannot be reused) and its layout, never by
   its index, which changes from frame to frame. An image or a colour is
   uploaded once; a display each time it changes, into the texture of its
   previous frame. A texture no layer of a frame uses is released.
7. **Tiny previews are drawn, not refused.** The area filter's limit
   (`MAX_TEXELS_PER_PIXEL`, a guard against GPU resets) now applies only
   to area-filtered layers: bilinear sampling reads four texels at any
   scale. A preview layer beyond the limit (a display in a well a few
   pixels wide) is sampled bilinear, so the GPU renderer takes every size
   the CPU renderer takes.
8. **The composition root picks the GPU on Windows.** The app draws with
   Direct3D 11 on the default adapter, created on the preview's first
   frame so that start-up does not wait for the device or the shaders.
   When it cannot be created, or the GPU is lost, the CPU renderer draws,
   from then on. macOS and Linux keep the CPU renderer. Either way the
   renderer is wrapped in `TimedPreviewRenderer`, which logs a summary of
   render times and capture ages at debug level every five seconds,
   without any source name.
9. **The preview's capture still reads back, for now.** The preview
   service accepts only CPU BGRA or RGBA frames from a live capture
   (`program_preview/inputs.rs`); a GPU frame is reported as "frames the
   preview cannot draw". That file belongs to the source-transforms work,
   so this change does not touch it: the app keeps the read-back capture
   and uploads its frames. The renderer already draws GPU frames, and a
   live test proves the zero-copy path outside the service (Windows
   capture textures straight into the renderer). Switching the preview's
   capture to GPU frames on the renderer's device is phase 2.

## Options considered

### Option A — make the CPU renderer faster

- Pros: one renderer on every system.
- Cons: the read back of every full-size capture stays (7.6 ms per
  3440×1440 frame here), and so does the per-pixel work, which grows with
  the preview. Even spread over all cores it would not reach 250 frames a
  second at 1080p.

### Option B — draw on the GPU, read back the preview only (chosen)

- Pros: the preview is the program, drawn by the same shaders; the read
  back shrinks from the capture to the preview; the GPU work is a
  fraction of a millisecond.
- Cons: Windows only for now; a read back and a copy into the UI's image
  remain while GPUI cannot show a texture.

### Option C — hand the texture to the UI

- Pros: no read back at all.
- Cons: GPUI 0.3 on Windows has no external-texture surface; it would
  need a fork or upstream work.

### Option D — `render` returns the previous frame

- Pros: never waits for the GPU.
- Cons: a still scene would show the frame before its last change, and a
  resize would show the old size; the service would have to render twice.
  Kept as `submit`/`read` for a caller built for it.

## Consequences

- At 1920×1080, in release, the GPU work is 0.5 ms and the renderer
  returns in 2.0 ms from a GPU texture, or 4.9 ms from the read-back CPU
  frame that the app's capture delivers today, which it uploads.
  Pipelined through `submit`/`read` it draws 1277 frames a second.
  Through the service, the preview keeps its 30 frames a second at every
  size, where the CPU renderer fell to 21 at 1920×1080 and 13 at
  2560×1440. In the app, at its default preview size (613×344 in my
  runs), the GPU renderer is about as fast as the CPU renderer, about
  4 ms a frame, because it uploads each 3440×1440 capture frame; it pulls
  ahead from 1280×720 up, and phase 2 removes the upload. The
  measurements, per size and build, are in `docs/benchmarks.md`.
- What limits the frames shown is not the renderer:
  - Windows.Graphics.Capture delivers a frame only when the screen
    changes, at most at the display's refresh rate and at most at the
    session's minimum update interval, which follows the preview's
    frame rate (30 a second);
  - the preview service paces itself at 30 frames a second;
  - the service copies each rendered frame into a new `Arc<[u8]>`
    (2.2 ms at 1920×1080);
  - the stage waits 33 ms after each poll for a new frame and copies
    each one into a new GPUI image;
  - the GPUI window presents at its own rate.
- Phase 2, in `stage/` and `program_preview*`: accept GPU BGRA and RGBA
  frames in `inputs.rs` and open the preview's capture on the renderer's
  device; draw when a frame arrives instead of on a 30 fps tick, at the
  source's rate; notify the stage instead of polling; reuse frame buffers
  (the service copies every rendered frame into a new `Arc<[u8]>`, 2 ms
  at 1080p); show frame N − 1 through `submit`/`read`.
- The upload cache holds one CPU frame per source shown, until the next
  frame replaces it.

## Compliance and license notes

No new crate. The shaders are compiled at run time with `D3DCompile`, as
the compositor's are. Timings are logged without display names, window
titles, capture labels or paths.

## References

- ADR-0017, "GPU texture interop: device ownership, GpuTextureHandle
  contract, synchronization, threading".
- ADR-0028, "Program preview of the active scene".
- `ID3D11DeviceContext::Map` with `D3D11_MAP_FLAG_DO_NOT_WAIT`
  (<https://learn.microsoft.com/windows/win32/api/d3d11/ne-d3d11-d3d11_map_flag>).
