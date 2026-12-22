# ADR-0151: The patchbay in the mixer dock, its viewport and its activity

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.1y (native GPUI node editor); ADR-0135 (the
  node editor model and the patchbay view), ADR-0021 (the routing
  document and its editor layout), ADR-0041 (the mixer dock), ADR-0074
  (the mixer), ADR-0109 (live meter levels).
- **Code:** `crates/ui/src/views/production/mixer/dock.rs`,
  `crates/ui/src/views/production/mixer/patchbay/`,
  `AudioRoutingService::set_viewport` in
  `crates/application/src/services/audio_routing.rs`.
- **Amended by:** ADR-0170 (replaces decision 4's "Processors have no
  meter, so their links stay idle").

## Context

ADR-0135 put the node editor's rules in the domain and drew them in a
GPUI view, but left the view unmounted, its viewport unsaved, its
activity indicators without a source, and groups and search without a
way in from the view. It also called the routing service from the UI
thread, while the service says every call may write the disk.

## Decision

1. **The patchbay is a tab of the mixer dock.** The dock's header has
   two tabs, Strips and Patchbay; the dock shows one at a time, in the
   same place and at the same size, wherever the workspace puts the
   mixer. The patchbay is made the first time its tab is chosen and
   kept while hidden. Each view reads the routing again when it comes
   forward, so an edit made in the other shows at once. Without a
   routing the Patchbay tab is disabled.
2. **Every call to the routing service leaves the UI thread.** The
   patchbay queues its reads, edits, undos, redos and viewport writes
   and sends them one at a time, in order, on the background executor.
   A dropped node is drawn where it was dropped until the routing has
   the move. What an edit adds (a paste, a new node) is found by
   comparing the documents before and after, and selected.
3. **The viewport is kept outside the undo history.** A new service
   method, `AudioRoutingService::set_viewport`, sets the viewport in the
   draft and in the applied routing and stores it, with no undo step and
   no engine plan. The patchbay calls it half a second after the last
   pan or zoom, and at once when it is hidden. Node positions were
   already moves of the routing, stored with it. Both come back after a
   restart, from `audio-routing.json`, with no sidecar file and no
   format change.
4. **Links light up from the engine's live meter levels** (ADR-0109).
   While the dock shows the patchbay and Production runs its meters, the
   patchbay reads `AudioMeterLevels` every meter period into a buffer it
   keeps. Each metered node's loudest channel peak is rounded to 3 dB
   steps, silence under the activity floor; only a change in that value
   redraws. A link is lit through its gain and mute
   (`link_activity`); a node with signal fills its output port.
   Processors have no meter, so their links stay idle.
5. **Groups and search are reached from the graph.** Ctrl+G groups,
   Ctrl+Shift+G ungroups, C or a double click on a group's title band or
   collapsed box collapses or expands, F2 renames. Ctrl+F opens a find
   field that selects the boxes whose title holds the text and brings
   each into view on Enter. Shift+A, or a double click on the
   background, opens the node creation menu searched as typed; Enter or
   a click adds the node there. `[` and `]` step the selected links'
   gain by 1 dB (silence to +24 dB) and 0 puts it back to 0 dB; a link
   not at 0 dB has its gain written on it. Each change is one undo
   step; group changes on several groups are built one on the other,
   since each replaces the whole editor layout. Undoing such a change brings back
   the viewport the editor had then; the patchbay keeps its own and
   writes it again once quiet.

## Options considered

### Viewport through the history (rejected)

- Pros: no new service method.
- Cons: every pan would be an undo step, and undo would walk the view
  around instead of the routing.

### Viewport in a sidecar file (rejected)

- Pros: the routing file would not be written for a pan.
- Cons: a second file to keep in step, migrate and clean; ADR-0021
  already gives the document a viewport.

### A dock panel of its own (rejected for now)

- Pros: strips and patchbay side by side.
- Cons: a new panel kind in the workspace layout, a frozen port; the
  dock's tab needs no layout change.

## Consequences

- Panning or zooming writes the routing file at most twice a second
  while the user moves the view.
- Production's meter loop runs for the visible tab only; the strips'
  loop stops while the patchbay is shown.
- A view closed within half a second of a pan, without being hidden
  first (the app quitting), loses that last pan.
- The patchbay's headless tests cover the activity, groups, find, the
  creation menu and the viewport and positions after a restart; the
  dock's cover the tab, the shared routing and the meter loops.

## Compliance and license notes

No dependency is added.

## References

- ADR-0021, ADR-0041, ADR-0074, ADR-0109, ADR-0135.
