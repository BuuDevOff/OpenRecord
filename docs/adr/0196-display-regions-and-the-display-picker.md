# ADR-0196: Display regions and the display picker

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 4.5 (cursor capture, region cropping,
  multi-monitor capture), 4.5c, 5.2b; ADR-0026 (scene model), ADR-0028
  (display picker and cursor switch in the source menu), ADR-0107
  (capture regions and display layout), ADR-0132 (captures open only
  with consent).
- **Code:** `crates/domain/src/source/region.rs` and `Source::region`,
  `crates/domain/src/scene/{check,collection}.rs`;
  `crates/storage/src/scenes/schema.rs` (file version 7);
  `crates/application/src/services/scene/{edit,service}.rs`
  (`SetSourceRegion`, `set_source_region`, `set_source_kind_and_region`);
  `crates/application/src/ports/capture/displays.rs` (`DisplayPictures`);
  `crates/application/src/services/display_pictures.rs`
  (`CaptureDisplayPictures`);
  `crates/ui/src/views/production/scenes/display_picker/`.
- **Supersedes / superseded by:** none.

## Context

ADR-0107 gave the capture adapters regions (`RegionCapturePort`) and the
displays' places on the desktop (`display_layout`), but the scene model
had no region and the app no way to choose one: a display source could
only pick a display by name from its menu and switch the cursor.

Three things had to be settled:

1. Where a display source keeps its region, and in which unit.
2. How the user chooses the display and the region.
3. Where the arrangement and a picture of a display come from, without
   the UI touching a capture adapter.

`SourceKind::Display { target, cursor }` is built with struct literals
in code owned by other work (the recording lanes), so it could not gain
a field without breaking a commit of that code.

## Decision

**Region in the domain.** `Source` gains `region: Option<SourceRegion>`,
the part of the display a display source keeps, in the display's own
physical pixels with the origin at its top-left corner; `None` is the
whole display, and the whole display chosen is stored as `None`. Only a
display source may have one. Every edge is on an even pixel, so a 4:2:0
encoder never splits a chroma sample at the region's edge, and the
region is not empty and ends within 16384 pixels. `SourceRegion::snapped`
turns any rectangle into a valid one by moving the left and top edges up
and the right and bottom edges down to even pixels: a snapped region
never shows a pixel outside what the user chose, the rule ADR-0107 keeps
when a source shrinks. The domain does not know the display's size; the
picker checks the region against the display it is drawn on, and the
adapter clamps it when the display changes (ADR-0107).

**History.** `SetSourceRegion` is a primitive edit whose inverse holds
the previous region. A region belongs to the display it was drawn on:
choosing another display, from the menu or from the picker, keeps the
whole of it, in the same undo step (`set_source_kind_and_region`).
Switching the cursor keeps the region.

**File.** Scene file version 7: every source has `region`, `null` or
`{ "x", "y", "width", "height" }`; the step from version 6 gives every
source `null`. A region is checked by the collection's rules when read.

**Port.** `DisplayPictures` (in the capture port, additive) gives every
display with its desktop rectangle, its size in pixels, whether it is
the main one and the same key as the display source's capture target,
and one still picture of a display, scaled to a longest edge, as opaque
BGRA rows. `CaptureDisplayPictures` implements it over a
`VideoCapturePort` and a `RegionCapturePort`: the arrangement from
`display_layout`, named by `enumerate`; a picture by opening the
display through `open_with_consent` without the cursor, keeping the
first frame (3 s at most), stopping the session and scaling the frame
on the CPU by averaging. A refused permission opens nothing. Errors
reach the user as one sentence that names no display.

**Picker.** The display source's menu says which area it keeps and has
**Display and area…**, which opens a panel beside the scenes rail:

- the displays drawn where they sit, scaled to fit, the one in use
  marked; each is a radio button and a Tab stop;
- a still picture of the chosen display, asked for once when the
  display is chosen and never refreshed, with the part left out shaded;
  dragging on it draws the area, kept on release (a click keeps
  nothing);
- Left, Top, Width and Height fields; Enter or **Keep this area**
  snaps the numbers inwards to even pixels, writes them back and keeps
  the area, or says why not (not a whole number, less than 2 × 2
  pixels, or not inside the display, with its size);
- **Whole display**, and the cursor switch.

Escape or Close closes it; it closes itself when its source is gone,
and follows changes made elsewhere (undo, the menu) except that typing
survives a cursor change.

## Options considered

### A `region` field in `SourceKind::Display`

- Pros: the region travels with the kind, and the existing settings
  edit covers it.
- Cons: every struct literal of the variant changes, some in files owned
  by other work. Rejected; the region can move into the kind later in
  one change if wanted.

### A crop of the scene item instead of a region of the source

- Pros: nothing new in the model.
- Cons: the whole display is still captured and copied each frame, and
  an item crop is per item, not per source. Kept for items.

### Rounding the edges to the nearest even pixel

- Pros: the region changes less.
- Cons: can show a pixel outside the rectangle chosen. Rejected.

### A live preview of the display in the picker

- Pros: shows moving content.
- Cons: a capture running while the panel is open; one still is enough
  to draw a rectangle. Rejected.

## Consequences

- The region is saved and edited, but nothing captures it yet: the
  program preview, the program canvas and recordings open the whole
  display until they call `RegionCapturePort::open_region` with the
  source's region (the media lanes' work). The picker says so.
- `UiServices::display_pictures` defaults to `NoDisplayPictures`; the
  composition root must set `CaptureDisplayPictures` over the Windows
  capture port for the picker to show the displays in the app.
- Tests: the snapping, checks, history and file format with unit tests;
  the adapter with a fake capture port; the picker in GPUI's headless
  window with fake displays (opening, arrangement, typed and dragged
  areas, refusals, switching displays and the cursor, undo, Escape).
  Not verified: a real display pictured, the panel looked at on screen,
  a screen reader reading it, Linux and macOS (no display capture
  there).
