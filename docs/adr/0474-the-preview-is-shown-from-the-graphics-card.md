# ADR-0474: The preview is shown from the graphics card

- **Status:** Proposed
- **Date:** 2027-01-01
- **Authors:** BuuDevOff
- **Related:** ADR-0030 (the preview), ADR-0034 (what the user can see),
  ADR-0079 (transitions), ADR-0334 (projectors), ADR-0431 (a window that
  presents less), ADR-0473 (a scene of one layer has no canvas).
- **Code:** `PreviewSurface`, `ShownRows` and `SurfaceContent` in
  `crates/gpu/src/d3d11/shown.rs`; `PreviewEngine::submit_shown` in
  `crates/gpu/src/d3d11/preview.rs`; `D3d11PreviewRenderer::show` and
  `render_kept` in `crates/compositor/src/d3d11_preview.rs`;
  `PreviewRenderer::render_kept`, `Rendered`, `ShownSurface` and
  `ProgramPreview::shown_from_surface` in
  `crates/application/src/ports/program.rs`;
  `crates/ui/src/preview_picture.rs`; the native views of Windows in
  `vendor/gpui_renderer_d3d11/src/directx_native_views.rs` (see
  `vendor/README.md`).
- **Tests:** `a_frame_shown_has_the_pixels_of_one_read_back`,
  `a_frame_read_at_once_is_its_own_and_one_read_late_is_the_latest` and
  `no_texture_is_made_for_a_frame` in
  `crates/compositor/tests/d3d11_shown_preview.rs`;
  `a_view_on_a_surface_asks_for_a_redraw_twice_a_second` in
  `crates/ui/src/preview_picture.rs`.

## Context

A preview frame was drawn on the graphics card, copied to the processor,
handed to the interface as an image, uploaded again by GPUI into a texture
of its own, and the whole window was drawn again to show it: sixty times a
second, for a picture that never needed to leave the card. With the test
clip on screen that path was the whole distance to OBS Studio at rest: the
window's thread, the two threads that waited for the copies, and the
driver's own work for them (the breakdown is in the runs folder of the
measurements).

GPUI 0.3.0 draws a whole window or nothing, and has no element that shows
a texture of ours on Windows. It has native views, a platform view shown
beneath the window's content, implemented on macOS only.

## Decision

1. On Windows a preview presents its frames to a swap chain made for
   DirectComposition, on the device it draws with. The rows the read-back
   path copied out stay in the texture they were drawn in; one small pass
   writes them to the swap chain's buffer, byte for byte.
2. The window shows that swap chain beneath its own content. GPUI's native
   views are implemented for Windows in the copies under `vendor/`: the
   renderer erases what was painted earlier where the view is, and places a
   DirectComposition visual behind the window's swap chain. What the stage
   paints after the picture (the canvas chip, selection handles, guides,
   menus) covers it as before.
3. A view asks for it (`ProgramPreview::shown_from_surface`). A frame then
   carries the surface it is on, and the view redraws only when the
   surface, its size or what the frame was drawn from changes. Twice a
   second it asks for a redraw that nothing needs, since an unanswered
   redraw request is how a view learns that it left the screen.
4. The rows of such a frame are read from the card by the first who asks
   for them, and kept: a screenshot, a view that shows no surface. The
   card keeps one picture, the latest, in the one texture every frame is
   drawn into: rows asked at once are the frame's own, rows asked after
   later frames are the latest frame's. No texture is kept for a frame
   nobody reads.
5. The read-back path stays, and is the only one on Linux and macOS, for
   projectors, during a fade or a wipe (whose renderer gives rows), when
   the window is not composed with DirectComposition and when the swap
   chain cannot be made. A view that could not show a surface tells the
   previews to read back from then on.
6. How many frames a second a preview draws does not change: the limits of
   ADR-0034 and ADR-0431 apply as they did.
   A software adapter (WARP, the Basic Render Driver of a virtual machine
   or of a remote session) never shows a surface: its frames are read
   back from the first. A surface that cannot be made, or a present that
   fails while the card is still there, moves the preview to the read-back
   path for good, provided the frame can be drawn that way. A present is
   never waited for: one the system cannot take at once is given up with
   its frame.

## Consequences

- Nothing recorded or streamed changes: outputs never read the preview.
- The figures, measured alone, are in the report of the measurements
  (`docs/benchmarks/`), with the graphics card's 3D and copy engines, video
  memory and shared memory beside the processor.
- Video memory: each preview on a surface holds its swap chain's two
  buffers, the fewest a flip swap chain takes, at the size the preview is
  shown at (2.5 MiB for 716×403 on a GeForce RTX 3090 Ti, the buffers
  being 2.2), and GPUI no longer holds a texture for the picture. The
  staging textures of the read-back path are not made while nothing is
  read back. A preview that stops lets its swap chain go.
- A frame is on screen at the next composition after it is presented,
  without waiting for the window's next redraw.
- The corners of the picture are rounded by the hole the renderer erases,
  not by the image.
- `vendor/` carries a change to GPUI that has to be applied again to every
  new GPUI version (`vendor/README.md`).
- `openrecord-gpu` names `windows` 0.62 beside its own `windows`: the
  version GPUI is built with, already in the lock file, with no feature
  asked for. It hands the swap chain to the window as a typed COM object
  of that version, so the interface crate stays without `unsafe`.

## Alternatives considered

- **A child window over the stage.** It can only sit above GPUI's content,
  and the stage draws over the picture.
- **A shared texture GPUI samples.** GPUI would still redraw the whole
  window for each frame, which is most of the cost.
- **Redrawing only the picture's tiles.** Tried: GPUI still walks and
  presents the whole window; dropped for this.
- **Presenting transitions on the surface too.** Not done: a fade lasts a
  fraction of a second; the rows path shows it.
