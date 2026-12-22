# ADR-0107: Capture regions and display layout

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-21
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 4.5 (cursor, region cropping, multi-monitor
  capture, resize and source loss), 4.5b, 4.5c; ADR-0006 (capture
  abstraction), ADR-0008 (Windows display capture), ADR-0017 (GPU texture
  interop), ADR-0076 (window capture), ADR-0077 (desktop duplication
  fallback).
- **Code:** `crates/application/src/ports/capture/region.rs` (port types),
  `crates/capture/src/region.rs` (tracker and CPU crop),
  `crates/capture/src/windows/displays.rs` (layout and display watch),
  `crates/capture/src/windows/{mod,session,d3d,gpu_delivery}.rs` (WGC),
  `crates/capture/src/windows/duplication/{mod,pump}.rs` (duplication).
- **Supersedes / superseded by:** none.

## Context

The compositor can already crop a scene item, but it crops after the
whole display or window has been copied: a 3440×1440 display costs a
19.9 MB readback per frame on the CPU path (ADR-0008) even when only a
corner of it is shown. Region capture copies only the part that is kept.

Three things had to be settled:

1. How a region is expressed and what happens to it when the source
   changes size (a window resized, a display switched to another mode).
2. How a caller learns where the displays are, so a rectangle drawn
   across the desktop can become a display and a region of it.
3. How a display that is detached while it is captured is reported.

The port's `VideoCaptureConfig` and `VideoCaptureSourceDescriptor` are
built with struct literals in about twenty places, several of them in
code reserved for other work, so neither could gain a field.

## Decision

**Region.** `CaptureRegion { x, y, width, height }` is a rectangle in the
source's own pixels. It is checked when a session opens: it must not be
empty and must lie entirely inside the source's current size, otherwise
the open fails with `UnsupportedConfig`. When the source later changes
size, the region keeps its origin and is clamped to the new size (the
intersection of the requested rectangle and the source). It never grows
past the requested rectangle and is never moved: a region used to hide
part of a display or window keeps hiding it. When no pixel of it is left
inside the source, the session delivers no frame and emits `SignalLost`;
once the source grows back over it, the requested region is delivered
again after `SignalRestored`. `RegionTracker` in `openrecord-capture`
holds this rule once for every backend.

**Port.** The types live in the capture port as additive items
(`CaptureRegion`, `CaptureRegionError`, `DesktopRect`, `DisplayLayout`,
`locate_region`) with a new trait, `RegionCapturePort`, that a backend
implements next to `VideoCapturePort`: `display_layout()` and
`open_region(source, config, region)`. No existing port item changed.

**Layout.** `DisplayLayout` gives each display's source id, its rectangle
on the virtual desktop, its size in physical pixels and whether it is
primary. Desktop rectangles come from `GetMonitorInfoW` and follow the
calling thread's DPI awareness; the pixel size comes from the display
mode, as before. `locate_region` picks the display that shows the
largest part of a desktop rectangle (the first listed on a tie) and
scales the part it shows into that display's pixels, rounding edges
outwards and clamping to the display, so it works whether or not the
desktop coordinates are scaled for DPI.

**WGC.** Only the region is copied. The readback path copies the region
into a region-sized staging texture with `CopySubresourceRegion`; the
zero-copy path copies it into a region-sized pooled texture. A region at
the origin still goes through `openrecord_gpu::copy_region`; a region
elsewhere is checked the same way (one device, one format, single
sampled, inside both textures) before its copy. The region is clamped
against the frame's content size, after the frame pool has been
re-created for a resize.

**Duplication.** The desktop image is still read back whole and the
region is cropped on the CPU, which is a bounded fallback. The region is
checked against the display's mode at open; a rotated display is
duplicated unrotated (ADR-0077), so its region is clamped to the
unrotated image from the first frame.

**Detached display.** A WGC display session now also runs a watch, as a
window session does (ADR-0076): four times a second it checks whether the
display's GDI device name is still enumerated, and after two seconds of
absence in a row (the duplication fallback's grace period) it reports
`SourceClosed`, once, whichever of the watch and WGC's `Closed` event
notices first. An enumeration that finds no display at all decides
nothing. The duplication fallback already reported a missing output after
the same grace period.

## Options considered

### A crop field in `VideoCaptureConfig`

- Pros: one open method for every capture.
- Cons: every struct literal of the config would change, including in
  code reserved for other work. Rejected for now; the trait can be
  folded into the port later if the owner wants one method.

### Crop in the compositor only

- Pros: nothing new in capture.
- Cons: the whole source is still copied every frame, on the CPU path a
  readback of the full display. Kept for scene items, which can still be
  cropped further.

### Move or shrink the region to stay inside a smaller source

- Pros: always delivers something.
- Cons: shows pixels the user did not select, which defeats a region used
  to hide part of the screen. Rejected in favour of clamping and
  `SignalLost`.

## Consequences

- A region capture's frames change size when the source is resized
  across the region; consumers already handle a resized display or
  window.
- The app does not use region capture yet: the scene model, the program
  preview and the source menu have no region setting. Wiring it is a
  later step, outside this decision.
- Not verified live: no region was captured on a real display, no
  display was unplugged during a capture, and no window was resized
  during a region capture. `crates/capture/tests/wgc_region_live.rs` is
  an ignored live test for the first; the rules are covered by unit tests
  with fakes, and the GPU copies by tests on the WARP software adapter.
- Linux and macOS have no capture adapters yet; `RegionTracker` and
  `crop_cpu_frame` are platform-neutral for when they come.
