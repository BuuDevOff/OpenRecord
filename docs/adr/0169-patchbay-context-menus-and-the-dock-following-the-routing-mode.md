# ADR-0169: Patchbay context menus, and the dock following the routing mode

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.1y (native GPUI node editor) and 6.1z (Simple
  and Advanced modes); ADR-0135 and ADR-0151 (the patchbay and its dock
  tab), ADR-0153 (the routing modes), ADR-0021 (the routing document and
  its undo history).
- **Code:** `crates/ui/src/views/production/mixer/patchbay/menu.rs`,
  `crates/ui/src/views/production/mixer/dock.rs`,
  `SessionRoutingMode` and `routing_mode` in
  `crates/ui/src/views/routing_modes/mod.rs`,
  `rename_node_command` and `node_mute_command` in
  `crates/domain/src/audio_routing/node_editor/edit.rs`.
- **Amended by:** ADR-0182 (replaces decision 4's "Inputs and processors
  have no colour field and the menu says so": every node has a colour).

## Context

The patchbay could do most of its editing from keys only: F2 renamed a
group, M muted links, `[`, `]` and 0 changed their gain, Ctrl+G grouped,
Delete removed. Nothing showed these actions, a node could not be
renamed or muted from the graph, and the colours the routing document
keeps for buses, tracks and groups could not be changed there. ADR-0153
also left the mixer dock's Patchbay tab on screen in Simple mode,
although Simple mode is meant to keep the graph out of the way.

The mode is a preference saved on the background executor, and a store
that cannot keep it still switches for the session, so the store is not
a reliable source of the mode in use.

## Decision

1. **A context menu per thing under the pointer.** A right click opens
   a menu of what it lands on; a thing not yet selected is selected
   alone first, so the menu acts on what it shows.
   - *Node:* Rename (F2), Mute or Unmute its fader, Group the selection
     (Ctrl+G), Remove the selection (Delete), and a Colour section.
   - *Group* (a collapsed box or a frame's title band): Rename (F2),
     Collapse or Expand (C), Ungroup (Ctrl+Shift+G), and a Colour
     section.
   - *Link:* Reset gain to 0 dB (0), Mute or Unmute (M), Remove
     (Delete), on every selected link.
   - *Background:* Add a node… (Shift+A) at the grid point under the
     pointer, Paste (Ctrl+V), Fit to view (F).
   An entry that cannot run stays in the menu, disabled, and says why:
   a processor has no fader to mute, an input or a processor has no
   colour of its own, nothing was copied, the graph is empty, the links
   are already at 0 dB.
2. **Keyboard access.** Shift+F10 or the Menu key opens the menu of the
   selection (its first box, else its links, else the background at the
   centre of the view), with the first available entry highlighted. Up,
   Down, Home and End move over the available entries, Enter or Space
   runs one, Escape or Tab closes the menu and gives the focus back to
   the graph. The menu takes the focus while it is open and stops the
   keys it handles. GPUI dispatches key bindings before key-down
   listeners, so Escape is bound in the menu's own key context
   (`PatchbayMenu`) to close it: the deeper context wins over
   Production's `CloseDrawer`, and an open drawer stays open.
3. **One undo step per entry, through the routing service.** Each entry
   sends the same command its key sends, on the patchbay's queue to the
   routing service (ADR-0151). Two commands are new in the domain:
   `rename_node_command` (`UpdateInput`, `UpdateBus`, `UpdateTrack` or
   `UpdateProcessor` with the trimmed, checked name) and
   `node_mute_command` (`SetStrip` with the fader, solo and pan read
   from the draft). F2 renames the one node selected, and a group as
   before otherwise.
4. **Colours are the document's.** A colour is a bus's or a track's own
   (`node_color_command`) or a group's (`group_color_command`), kept in
   `audio-routing.json` and back after a restart. The menu offers seven
   named colours: the six default track colours and the Master bus's
   silver; the one in use is marked Current. Inputs and processors have
   no colour field and the menu says so; giving them one would change
   the routing format, which this change does not do.
5. **The dock follows the session's mode.** The routing modes' switch
   sets a GPUI global, `SessionRoutingMode`, as it moves, before the
   save. `routing_mode` reads that global, else the preference, else
   Advanced. The mixer dock offers its tabs in Advanced mode only; in
   Simple mode it has no tab bar and shows the strips, and the Patchbay
   tab asked for anyway does nothing. Production observes the global
   once the dock is drawn: a patchbay on show when the mode turns
   Simple gives way to the strips as its tab would (its viewport kept at
   once, the strips read again, the meters moved to them), and the same
   patchbay comes back where it was when the mode turns Advanced and its
   tab is chosen again.

## Options considered

### The mode read from the preferences store each time (rejected)

- Pros: no global.
- Cons: the save is asynchronous and may fail; the dock would disagree
  with the switch until the save lands, and for the whole session when
  it cannot.

### A colour field for inputs and processors (rejected for now)

- Pros: every box could be recoloured.
- Cons: a new routing format version, a migration and a change of the
  model other lanes edit; the colour of a link already follows its
  source where the source has one.

### A sub-menu of colours (rejected)

- Pros: a shorter menu.
- Cons: GPUI 0.3 has no menu widget; a nested menu needs its own focus,
  keys and placement for seven entries.

## Consequences

- The actions on a node, a group, a link and the background have
  visible entries with their keys, readable by assistive technology
  (`Role::Menu`, `Role::MenuItem`, `aria-keyshortcuts`, a disabled
  entry's reason as its description). Copy, cut, duplicate, undo, redo,
  find, layout, alignment and the minimap stay on keys only.
- The menu of an expanded group opens from its frame's title band with
  the pointer; from the keyboard, Shift+F10 on its members opens the
  first member's node menu. F2 on the one node selected now renames the
  node, also when it is the only member of a group.
- The headless tests open each menu from the pointer and from the keys:
  mute, recolour, rename, group and remove a bus, each one undo step,
  the colour and the name kept after a restart; a group's collapse,
  expand, colour, rename and ungroup from its frame and its collapsed
  box, each one undo step, kept after a restart; an input's and a
  processor's disabled entries and their reasons; a link's gain reset,
  mute and removal; the background's add, paste and fit; a press
  elsewhere closing or moving the menu, and a menu whose node is
  removed elsewhere closing. Mounted in Production with a drawer open,
  the menu is driven from the keys only and Escape closes the menu, not
  the drawer. The dock's tests switch the mode with the
  routing modes' own switch: no tab in Simple mode, the patchbay giving
  way and coming back as it was, and a store that cannot keep the mode.
- Not done: the menus' strings are English only and do not use the
  localization catalog (ADR-0118); inputs and processors cannot be
  recoloured; nothing was looked at on screen.

## Compliance and license notes

No dependency is added.

## References

- ADR-0021, ADR-0118, ADR-0135, ADR-0151, ADR-0153.
- WAI-ARIA Authoring Practices, Menu and Menubar pattern (keyboard
  interaction).
