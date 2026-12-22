# ADR-0135: Node editor model in the domain, patchbay view in GPUI

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.1y (native GPUI node editor);
  `docs/specs/advanced-audio-routing-engine.md` sections 3 to 5;
  ADR-0021 (the routing document, its commands and its editor layout),
  ADR-0074 (audio in the app, the mixer), ADR-0112 (graph validation).
- **Code:** `crates/domain/src/audio_routing/node_editor/` (the model),
  `crates/ui/src/views/production/mixer/patchbay/` (the view).

## Context

The owner's specification asks for a node-based routing editor: a
patchbay with Bézier links, per-connection gain and mute, activity
indicators, and a workspace with zoom, pan, snapping, selection,
clipboard, undo and redo, automatic layout, groups, search, a minimap and
persistent positions, drawn with culling and without redrawing what does
not change.

ADR-0021 already gives the routing document an editor layout (node
positions, groups, viewport) saved in `audio-routing.json`, and every
edit is a `RoutingCommand` that returns its inverse; the routing service
keeps those inverses as its undo history. What was missing is everything
between the document and the pixels: where a box and its ports are, which
link is under the pointer, what a drag, a paste or an automatic layout
changes.

Two constraints shape the decision. The editor's rules must be testable
without a window (GPUI headless tests are slow and the UI crate is edited
by many people at once), and nothing may duplicate the document's own
rules: a link the editor allows must be a link the engine accepts.

## Decision

1. **The model lives in the domain**, in
   `openrecord_domain::audio_routing::node_editor`, with no toolkit type:
   the camera (zoom about a point, pan, fit, focus), the scene (boxes,
   ports, Bézier links and group frames of a document, built once per
   change, with hit-testing by distance to the curve and viewport
   culling), the selection, snapping and alignment, the automatic layout,
   the clipboard, the node creation catalogue and search, the minimap
   transform and link activity.
2. **Every change is a routing command.** The model never keeps a
   history: moves, links, deletions, link gain, mute and tap, colours,
   groups, layouts and pastes are `RoutingCommand`s (a `Batch` when they
   touch several things), sent through `AudioRoutingService::edit_with`,
   so each is one undo step of the service's existing history. A node
   drag moves only the scene while the button is held and is sent once,
   on release.
3. **A link is checked against `validate` before it is made.** Beyond the
   structural checks (no input as destination, no duplicate pair, no
   loop, room left), the editor applies the link to a copy of the draft
   and refuses it with the first issue the copy has that the draft did
   not. The drawing shows the refusal while the pointer is over the
   port, and the reason is shown when the button is released.
4. **Positions persist in the routing document**, as ADR-0021 decided:
   no sidecar file and no new field. Nodes without a saved position are
   placed by the automatic layout, below the placed ones. The viewport
   (centre and zoom) is read from the document when the view opens and
   kept by the view while it is open; the view does not save it, because
   every edit through the routing service is an undo step and a pan or a
   zoom is not worth one. Edits that replace the editor layout (groups,
   automatic layout) write back the viewport the document already had.
   A service method that stores the viewport outside the history is left
   to a later change.
5. **The view draws in one GPUI canvas**: grid, group frames, links
   (`PathBuilder` cubic Béziers), boxes, ports, titles, the gesture in
   progress and the minimap, each from the cached scene and only for what
   culling keeps. The view re-renders only when notified (an edit, a
   gesture, a new viewport, new levels): a headless test counts no paint
   over 30 idle frames. Within a render the whole canvas is painted
   again; there is no partial redraw inside the view.

## Options considered

### Option A: model in the domain (chosen)

- Pros: plain unit tests run in milliseconds; the rules sit next to the
  commands and the validation they rely on; the same model can serve a
  Simple mode or another front end.
- Cons: the domain grows by a dozen files of geometry the engine never
  reads.

### Option B: model inside the UI crate

- Pros: geometry next to its only user.
- Cons: every test needs the UI crate to build; the rules would mix with
  GPUI types and be harder to reuse.

### Option C: a separate editor history

- Pros: pans and zooms could be undone apart from the routing.
- Cons: two histories that can disagree; ADR-0021 already gives every
  edit an inverse.

## Consequences

- The editor's geometry, selection, clipboard, layout and validation of
  links are covered by unit tests in the domain, and the view by headless
  GPUI tests (zoom about the pointer, pan, a drag as one undo step, links
  drawn and refused, selection, delete, mute, copy and paste, layout,
  minimap, culling).
- ADR-0151 mounts the patchbay in the mixer dock, keeps its viewport,
  feeds its activity from the live meters and adds the find field, the
  creation menu, group renaming and link gain to the view. Context menus
  and recolouring from the view remain to do.
- Collapsed groups draw as one box; links to their members attach to
  it, and links inside them are hidden.
- Inputs and processors have no colour of their own; giving them one
  needs a field in the document and a format change.

## Compliance and license notes

No dependency is added. GPUI is already used under its license.

## References

- `docs/specs/advanced-audio-routing-engine.md`, sections 3 to 5.
- ADR-0021, ADR-0074, ADR-0112.
