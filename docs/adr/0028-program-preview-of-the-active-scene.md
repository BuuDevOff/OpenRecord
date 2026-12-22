# ADR-0028: Program preview of the active scene

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-13
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 2.1d.2b (scene compositor), 5.2 (sources), 5.4
  (source settings), 11.4 (preview stage); ADR-0011 (CPU converter),
  ADR-0017 (layer compositor and shared Direct3D 11 device), ADR-0026
  (scene model and render list).
- **Supersedes / superseded by:** none

## Context

The scenes rail (ADR-0026) edits scenes and sources, but nothing draws
them: the preview stage shows empty wells, capture sources cannot be
pointed at anything, and the owner asked on 2026-12-13 for the sources to
work. The pieces exist separately:

- the domain turns the active scene into a flat render list
  (`openrecord_domain::scene::render_list`): layers with an affine map,
  an edge crop and nested-scene clips;
- the compositor draws layers (rectangle, crop, rotation, opacity) on the
  CPU (`CpuSceneCompositor`, the reference) and on Direct3D 11
  (`D3d11Compositor`, NV12 for the encoder);
- Windows display capture works (ADR-0008) and lists every display under
  a key built from its device name (`display:\\.\DISPLAY1`).

What is missing is something that keeps the capture sessions and still
images the active scene needs, composes them at the preview's size, and
hands frames to the UI, without the UI touching capture or the
compositor (ADR-0002) and without blocking its thread.

## Decision

1. **A use case in the application layer.** `ProgramPreviewService`
   runs one worker thread while the preview stage is on screen. It wakes
   at the frame rate (30 a second) and at once when the scenes change,
   reads the scene service's revision, rebuilds the render list when it
   changed, opens the inputs the list needs and closes the others, takes
   the newest frame of every capture, composes, and publishes the frame
   with the scenes, the revision and the source sizes it was drawn from
   (`ProgramPreview::drawn`); a still scene is drawn once. It draws one
   frame at a time: edits made while a frame is drawn are drawn together
   in the next. The UI reads the newest frame through the
   `ProgramPreview` port, and `ProgramPreview::subscribe` wakes it when
   one is published; it never waits on the worker.
2. **Inputs per source, shared by every layer that shows it.** A display
   source opens one capture session on its target, with its cursor
   setting, and keeps it while any visible layer uses it. A colour source
   is a solid frame. An image source is decoded once per path through a
   `StillImageLoader` port, with its size capped before decoding. Window,
   video device and text sources are listed as not drawn yet, with a
   sentence for the user, until their adapters exist (4.1b, 4.4, text
   rendering). A display that is not connected is "not available", not
   an error.
3. **The render list maps to compositor layers through one pure
   function.** It scales the program canvas (1920×1080 until canvases
   become settings, 5.5) to the preview size and turns each layer's map
   into a rectangle and a rotation. Maps the compositor cannot draw
   (skew, a single mirrored axis) and layers clipped by a nested scene are
   skipped and reported, never drawn wrong.
4. **Composition goes through a `PreviewRenderer` port** that returns
   BGRA rows. The first adapter is the CPU layer compositor at the
   preview's size; the Direct3D 11 compositor gains a BGRA output in a
   later step, so the preview, the recording and the streams can share
   one program render (2.1d.2b).
5. **The layer and scene value types move to the compositor port** in
   the application crate, so the use case can build them; the compositor
   crate re-exports them unchanged.
6. **Target pickers live in the source's context menu**: the displays the
   capture port lists (read when the menu opens) and the cursor switch, a
   file dialog for images, a few colours, and "Fit to canvas" for every
   item but a group. Each choice is an undoable edit of the scene.
7. **The stage drives the worker.** It starts the preview at the PC
   canvas's size in physical pixels, reads the port on the background
   executor as soon as a frame is published, and at least about 30 times
   a second for its status, and shows each new frame as a GPUI
   `RenderImage`, dropping the previous one. It stops the preview, closing
   every capture, when the window is hidden or a redraw it asked for goes
   unanswered for half a second (the stage left the screen). A start
   during a stop waits for it.
8. **Images are limited before decoding**: PNG, JPEG, BMP, GIF (first
   frame) and WebP only, at most 64 MiB, 16384 pixels a side and 100
   megapixels, checked from the header; the decoder runs with the same
   limits.

## Options considered

### Option A — compose in the UI with GPUI elements

- Pros: no new port; GPUI draws images and colours itself.
- Cons: the preview would not be the program: recording and streaming
  would need a second, different renderer, and the two would drift.
  Capture frames would still need a port.

### Option B — a use case with capture, image and renderer ports (chosen)

- Pros: one renderer for every output; the UI stays an adapter; every
  piece is testable with fakes.
- Cons: a CPU composition at preview size costs one core's share until
  the Direct3D 11 output lands; capture frames are read back to the CPU
  (ADR-0008, 5.5 ms per 3440×1440 frame in release).

### Option C — Direct3D 11 first

- Pros: no read-back of full captures; only the small preview is read.
- Cons: Windows only, and a new shader pass and read-back before anything
  is on screen; the CPU path is needed anyway as the fallback and the
  reference.

## Consequences

- The Production tab shows the active scene: displays, colours and
  images, placed by their transforms.
- A display source stays open only while it is shown; leaving the tab or
  minimising the window stops the worker and closes every session.
- Debug builds would compose and decode too slowly to judge, so the dev
  profile optimizes the compositor and the image decoders. The measured
  cost is in `docs/benchmarks.md` with the build profile.
- Follow-ups: the Direct3D 11 BGRA output, window capture, video devices,
  text, nested-scene clips, transform handles on the preview, and the
  program fanned out to recording and streams.

## Compliance and license notes

Images are decoded with the `image` crate (MIT or Apache-2.0), already
built for GPUI; only formats GPUI already enables are used, so no new
crate enters the build. GPUI enables more formats than image sources
accept; the loader refuses those before any decoder reads the file.
Window titles, display names and file paths are user content and are
never logged.

## References

- `openrecord_domain::scene::render_list` (ADR-0026).
- `openrecord_compositor::CpuSceneCompositor` (ADR-0017).
- GPUI 0.3 `RenderImage` and `Window::drop_image`
  (<https://docs.rs/gpui/0.3.0/gpui/struct.RenderImage.html>).
