# ADR-0332: One set of scene inputs for every canvas

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 5.2 and 7.9. Code in
  `apps/desktop/src/scene_inputs.rs` (`SceneInputs`, `SceneView`),
  `apps/desktop/src/recording/windows.rs` (`with_scene_inputs`) and
  `apps/desktop/src/preview_media.rs`. Tests in
  `apps/desktop/src/recording/windows/source_parity_tests.rs` and
  `camera_steady_tests.rs`. Builds on
  [ADR-0028](0028-program-preview-of-the-active-scene.md) (the inputs),
  ADR-0061 section 14 (the program canvas) and
  [ADR-0180](0180-feeding-the-virtual-camera-from-the-program.md) (the camera's canvas).
- **Supersedes / superseded by:** none

## Context

The app draws the same scenes on several canvases: the Production
preview, the studio's Program view, the projectors, the program Record
and Go Live encode (with NVENC or the software encoder, ADR-0321), the
canvases beside it, and the virtual camera's. They share the
layout and the inputs of `scene_sources`, but what draws a kind of source
(a text rasterizer, a folder lister, a video file reader, a region
capture, the camera sessions, Reconnect, the chat and the alerts of
[ADR-0331](0331-chat-and-alert-widgets-on-every-canvas.md)) is given to each by a builder
call. The composition root made those calls in three places, so a kind
wired in one was forgotten in another: the virtual camera said text,
video files, playlists and folder slideshows were not drawn while the
preview and the recording drew them.

## Decision

1. `SceneInputs` in the desktop app holds everything that draws a source
   besides a canvas's own capture port, image loader and compositor.
   `SceneInputs::of_system` is the only place that names the adapters.
2. `SceneInputs::apply` hands all of it to a view, taking the struct
   apart field by field: a field added and not handed on does not
   compile. `SceneView`, implemented for the preview and the program
   canvas, has one method per part, so a view that does not take a new
   part does not compile either.
3. The previews and the projectors get it through `PreviewMedia::apply`; the program, the
   canvases beside it and the camera through `with_scene_inputs`.
4. A test walks `SourceKindTag::ALL` over each of these canvases, made by
   the app's own functions, and holds a table, exhaustive over the kinds,
   of what each gives: a picture, a reason (the display, window or camera
   is not there) with the sentence the user reads, or nothing because it is
   heard (audio file).

## Slow sources

Nothing changes in how sources are read: files, folders, fonts, captures
and devices are opened and read on helper threads (ADR-0028, ADR-0193),
and the canvas composes on every slot with the newest picture of each.
The virtual camera therefore keeps its frame rate while a source is slow,
which is now tested on its own canvas and feed. As on Record, the first
frame waits up to two seconds for sources still opening; an application
that starts watching sees the camera's placeholder until then.

## Options considered

- **Add the three missing calls to the camera's canvas.** It repairs this
  defect and leaves the next one possible.
- **Put the adapters into `ProgramCanvas::new`.** The application crate
  may not name adapters (ADR-0002).

## Consequences

- The camera decodes the video files of its scene itself, as each canvas
  does: a video shown in the preview, recorded and sent to the camera is
  decoded three times. Each canvas starts the file when it starts showing
  the scene, so the camera, opened later, is at another place of it than
  the recording. Sharing one decoder is left for a later decision.
- The camera opens files and reads fonts only while an application
  watches it; nothing is added to startup.

## Verification

On WARP and the CPU, with a stand-in for the camera sessions, no display
or window captured and nothing encoded. Not verified: a real application
watching the camera, a hardware adapter, and the cost of decoding
high-resolution video a second time while recording.
