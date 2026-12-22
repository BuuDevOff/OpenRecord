# ADR-0144: Filter switches, undoable effect edits and the source inspector

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 5.4 (source inspector, filters) and 4.7 (GPU
  compositor: blend, masks, chroma key, colour correction); ADR-0127
  (blend modes and source filters in scenes), ADR-0026 (the scene model,
  its file and its undo history).
- **Code:** `crates/domain/src/scene/effects.rs` (`DisabledFilters`),
  `crates/domain/src/scene/collection.rs` (`set_item_filter_chain`),
  `crates/storage/src/scenes/schema.rs` (file version 3),
  `crates/application/src/services/scene/effects.rs`,
  `crates/application/src/services/scene/edit.rs`
  (`Edit::SetItemBlend`, `Edit::SetItemFilters`),
  `crates/ui/src/views/production/inspector/` (the source inspector);
  tests in `crates/domain/src/scene/effects/tests.rs`,
  `crates/storage/src/scenes/schema/effects_tests.rs`,
  `crates/application/src/services/scene/tests/effects.rs`,
  `crates/application/src/services/scene/tests/random.rs` and
  `crates/ui/src/views/production/inspector/tests.rs`.
- **Supersedes / superseded by:** none. Extends ADR-0127.

## Context

ADR-0127 put a blend mode and a filter chain on every scene item that
shows a source, and drew them in the compositors, but left two things
out: no undoable edit in the scene service, and no way for a user to
reach them. A filter list in an inspector also needs to switch a filter
off without losing its settings, as other tools do, and the scene item
had no place for that. Constraints:

- `SceneItem` is built with struct literals only in the form
  `SceneItem { field, ..other }` across the workspace, so a new field
  with a default breaks no caller; `SourceFilter` is matched and built
  by the compositors and their tests, so its shape must not change.
- The scene file ignores unknown fields when reading and drops them when
  writing, so a new field raises the file version (ADR-0026).
- Every edit of the scene service is one primitive with an exact
  inverse; a gesture merges its edits into one undo step.

## Decision

1. **Switches.** A scene item gains `disabled_filters: DisabledFilters`,
   one bit per filter of its chain (a chain holds at most 16, so a
   `u16`). A filter switched off keeps its place and its parameters and
   is left out of `render_list_with_effects`, so the compositors and the
   port never see it and are unchanged. A switch past the end of the
   chain is refused (`EffectProblem::SwitchPastChain`), on any item,
   with every other invariant. `DisabledFilters` moves its bits with the
   filters: `inserted`, `removed` and `moved` follow `Vec::insert`,
   `Vec::remove` and a remove then insert.
2. **Collection.** `set_item_filter_chain` replaces the chain and its
   switches together and returns both, for undo. `set_item_filters`,
   which round 2 added, now switches every filter of the new chain on.
3. **File version 3.** Every filter object has a required `"enabled"`
   boolean, written right after `"type"`. The version 2 to 3 step
   switches every filter of every item on, group members included. A
   version 2 file read by this build is kept as `scenes.json.v2` before
   its first save, as for every migration. (Version 4, from another
   change, builds on this step.)
4. **Service.** Two primitive edits, `Edit::SetItemBlend` and
   `Edit::SetItemFilters` (the whole chain and its switches), and six
   intents on `SceneService`: `set_item_blend`, `add_item_filter`
   (appended, switched on, returns its index), `remove_item_filter`,
   `move_item_filter`, `set_item_filter_enabled` and `set_item_filter`.
   Each is one undo entry with its own label ("Change blend mode", "Add
   filter", "Remove filter", "Move filter", "Turn filter on", "Turn
   filter off", "Edit filter"); `set_item_filter` takes a gesture, so
   the values of one drag or one held key are one entry. An index past
   the chain is `SceneError::IndexOutOfRange`. A locked item keeps its
   effects editable: the lock is the transform's.
5. **Source inspector.** A GPUI view of the Production tab, floating
   near the window's top right corner over the other panels, opened on
   the one item selected in the scenes rail by Alt+Enter (Cmd+I on
   macOS) and closed by Escape or its Close button, or when its item is
   gone. It shows the item's blend mode as four choices, three buttons
   that add a color correction, a chroma key or an image mask, then one
   card per filter in the order they apply: a switch, Up, Down and
   Remove, a slider per parameter over the scene model's range (gamma
   on a logarithmic scale, 1 in the middle), key colour swatches and
   red, green and blue sliders for a chroma key, and for an image mask
   its image's file name (never its path), Choose and Clear, the
   channel and an invert switch. Every edit goes through the scene
   service; a slider drag or a held key is one gesture. Every control is
   a Tab stop; Tab and Shift+Tab go round the panel, the arrow, Page,
   Home and End keys move a slider, a double click puts a slider back to
   a new filter's value, the undo keys step the scene's history, and
   the panel scrolls to the card the keyboard reaches. A group or a
   nested scene shows a sentence instead of controls.

## Options considered

### An `enabled` flag inside each filter

- Pros: the switch travels with its filter with no bookkeeping.
- Cons: changes `SourceFilter`, which the compositors, the port's
  mapping and their tests build and match; every one of them would have
  to skip disabled filters.

### A parallel `Vec<bool>`

- Pros: no bit arithmetic.
- Cons: its length must equal the chain's, an invariant every caller
  that sets `filters` directly (tests, imports) could break. A bit set
  with "all on" as its default is valid for any chain.

### Removing a filter to switch it off

- Pros: nothing new in the model or the file.
- Cons: loses the filter's place and settings; the undo history is not
  a switch.

## Consequences

- Verified: switches follow their filters through inserts, removals and
  moves, a switched-off filter leaves the render list's effects, and a
  switch past the chain is refused (`scene::effects::tests`); version 3
  round-trips bit for bit with a switched-off filter, version 2 files
  load with every filter on (group members included), a missing or
  non-boolean `enabled` is refused (`schema::effects_tests`); every
  intent undoes and redoes exactly, a drag is one undo step, refused
  intents change nothing (`scene::tests::effects`); 300 seeded random
  sequences that now mix blend and filter intents with the others undo
  and redo exactly (`scene::tests::random`); in headless GPUI windows,
  presses on the inspector reach the scene through the service and the
  undo keys restore each step, a drag and a held key are one undo step
  each, every control is reached with Tab and works from the keyboard,
  the inspector follows edits made elsewhere and closes when its item
  goes, and the Production tab opens it on the one selected item, from
  the canvas selection and from the rail's source list
  (`inspector::tests`).
- Not verified: the inspector has not been looked at on a screen, at
  any scale, nor with a screen reader; the system file dialog that
  chooses a mask image is not exercised by a test; the scenes rail's
  item menu has no entry that opens the inspector yet, only the keys.
- Files written by this build are refused by builds that read only
  version 2.
- The program preview still draws neither modes nor filters
  (ADR-0127): the service hands it nothing new, and it reads the render
  list's effects once it is wired.
