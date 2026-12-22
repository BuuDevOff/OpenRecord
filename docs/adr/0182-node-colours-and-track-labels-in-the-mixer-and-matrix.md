# ADR-0182: Colours on every node, and track labels edited from the mixer and the matrix

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.1d (track names, order, colours and
  metadata), 6.1y (the patchbay) and 6.5 (the mixer strips). Builds on
  [ADR-0021](0021-audio-routing-model-and-graph-engine.md) (the routing
  document), [ADR-0022](0022-multitrack-audio-encoding-and-output.md)
  (track names in the containers) and
  [ADR-0169](0169-patchbay-context-menus-and-the-dock-following-the-routing-mode.md)
  (the patchbay's menus). Replaces the sentence of ADR-0169, decision 4,
  "Inputs and processors have no colour field and the menu says so".
- **Code:** `Input::color` and `Processor::color` in
  `crates/domain/src/audio_routing/model.rs`, `RoutingDocument::color`,
  `node_color_command` and `clear_node_color_command` in
  `crates/domain/src/audio_routing/node_editor/edit.rs`; format 8 in
  `crates/storage/src/audio_routing/schema.rs`; the patchbay's menu in
  `crates/ui/src/views/production/mixer/patchbay/menu.rs`; the strip's
  name and its menu in `crates/ui/src/views/production/mixer/label.rs`;
  the matrix's rename field in
  `crates/ui/src/views/routing_matrix/rename.rs`.

## Context

The routing document kept a colour for every bus, track and editor
group, not for inputs and processors, so the patchbay could not
recolour their boxes and its menu showed a disabled entry instead
(ADR-0169). The mixer strips had no way to rename or recolour anything:
names were edited only from the patchbay (F2 or its menu), which is
hidden in Simple mode, and the routing matrix of Settings > Audio
showed track names it could not change.

A track's name is what a recording calls the track: the planned
recording copies it into the container's track description, and the
writers store it as the MP4 and QuickTime handler name (and `name` user
data) and as the Matroska `Name` element (ADR-0022, round 3 of the
audio work). Editing labels where the tracks are shown is therefore
also how the user names the tracks of a file.

## Decision

1. **An optional colour on inputs and processors.** `Input` and
   `Processor` gain `color: Option<Rgb>`. `None`, the value of every
   existing and new input or processor, draws the neutral colour of the
   node's kind, as before. Buses and tracks keep a colour that is always
   set. `RoutingDocument::color(node)` reads any node's colour; the
   patchbay's boxes and the links they send follow it, so a coloured
   input's links take its colour as a bus's do.
2. **Commands.** `node_color_command` now recolours any node.
   `clear_node_color_command` gives an input or a processor back no
   colour; a bus or a track refuses it with `EditError::ColorRequired`,
   which replaces `NoColor` (nothing returns that any more). Both are
   `UpdateInput`, `UpdateBus`, `UpdateTrack` or `UpdateProcessor`, so
   each is one undo step through the routing service. A colour changes
   nothing the engine plays: the engine plan is the same before and
   after.
3. **Routing format 8.** The routing file and exported routing presets
   move to version 8, which writes `"color"` on every input and
   processor, as `"#rrggbb"` or `null`. A file or preset of version 7 or
   earlier reads with no input or processor coloured, whatever it holds;
   a malformed colour makes the file corrupt, as for a track; version 9
   and later are refused as newer, so an older build never drops a
   colour silently.
4. **The patchbay's node menu** lists the seven colours (the six track
   colours and the Master bus's silver) for every node kind, the one in
   use marked Current, and, for an input or a processor, ends on
   No colour, marked Current while the node has none.
5. **The mixer strip's name is a button.** A click, Enter or Space on
   it opens a menu: Rename… (F2), then the same seven colours, and No
   colour on an input's strip; the arrow keys, Home and End move, Enter
   or Space chooses, Escape or Tab closes it and gives the focus back to
   the name. F2 or a double click on the name, or Rename…, puts a text
   field in its place with the name selected: Enter renames, Escape
   leaves it, a name the routing would refuse (blank, longer than 64
   characters, a control character) keeps the field open with the
   reason. The name is a new Tab stop before the strip's effects button.
6. **The matrix renames a track from its header.** F2 on the grid
   renames the cursor's track, and a double click on a track's name
   along the top renames that track. The field opens under the grid
   (a header cell is 60 pixels wide, too narrow for a name being
   typed), with the same checks; Enter or Escape gives the focus back to
   the grid. While it is open, the grid's own keys (Space, `+`, `-`,
   `0`) are typed into the field and change no crosspoint.
7. **Every rename and recolour goes through the routing service** as one
   undo step, on the background executor, in order; the view shows the
   change and reads the routing again once it is through. Undo from the
   mixer or the grid takes it back.
8. **Labels in recordings are reused, not rewritten.** The next
   recording reads the applied routing when it starts, so a renamed
   track is named in the file of every recording started after the
   rename; a recording already running keeps the names it started with,
   as it keeps its layouts (ADR-0138).

## Options considered

### A colour that is always set on inputs and processors (rejected)

- Pros: the same type as buses and tracks.
- Cons: every existing input and processor would need a colour chosen
  at load, which would change how they look, and the neutral look of an
  input (no colour of its own) could not be chosen again.

### Separate colour and rename buttons on the strip (rejected)

- Pros: one click less to rename.
- Cons: a strip is 108 pixels wide and its header already holds the
  effects and monitoring buttons; two more Tab stops per strip. F2 and
  a double click give the direct way.

### The rename field inside the matrix's header cell (rejected)

- Pros: the field where the name is.
- Cons: 60 pixels show a few characters; the header pane scrolls with
  the grid and clips what overflows it.

## Consequences

- Every routing node can be recoloured from the patchbay, inputs also
  from their mixer strip; buses and tracks also from theirs. Any strip's
  node and any track can be renamed from the mixer, and any track from
  the matrix, without the patchbay.
- An older build refuses a routing file written by this one (version 8)
  instead of losing colours.
- New strings are English literals, as the patchbay's and the
  monitoring menu's are, outside the localization catalog (ADR-0118):
  Rename…, Colour, No colour, the seven colour names, "Name and colour",
  "<name>: rename or change the colour", "Track name", "Name of <name>",
  "Rename <name>", the refused-name sentences and the matrix hint's
  "F2 renames the track".
- Evidence: domain tests (every node kind recoloured and undone, a bus
  or a track refusing no colour), storage tests (format 8 round trip
  with colours and none, version 7 files and presets read without
  colours, malformed colours corrupt, version 9 refused), an application
  test (a renamed track is the name the recording plan gives its
  container track, kept after a restart; a colour leaves the engine
  plan unchanged), and headless GPUI tests of the patchbay's menu, the
  mixer strip (rename by pointer, F2 and double click, refused blank
  name, recolour by keys and pointer, No colour, undo, restart) and the
  matrix (F2 and double click, grid keys typed into the field, undo,
  restart). Not looked at on screen; no recording was made to look at
  a renamed track in a player.

## Compliance and license notes

No dependency is added.

## References

- ADR-0021, ADR-0022, ADR-0118, ADR-0135, ADR-0138, ADR-0151,
  ADR-0169.
