# ADR-0168: Item shortcuts in the item menu, and the overlay's cursors

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 5.4 (source inspector, snapping, guides, safe
  areas, transform handles, context menus and keyboard shortcuts);
  ADR-0026 (keyboard shortcuts of the scenes rail), ADR-0029 (arranging
  items on the canvas), ADR-0119 (rotation knob, safe areas and canvas
  menus).
- **Code:** `crates/ui/src/views/production/scenes/keys.rs`
  (`VISIBILITY_KEYS`, `LOCK_KEYS`, `FIT_KEYS`, `RESET_TRANSFORM_KEYS`),
  `scenes/item_keys.rs`, `scenes/menus.rs` (`item_menu`),
  `stage/keys.rs`, `stage/mod.rs` (`item_shortcut`),
  `stage/overlay.rs` (`Overlay::plan`, `Overlay::prepare`, `Painted`),
  `hotkeys.rs`.
- **Supersedes / superseded by:** none

## Context

The item menu of the scenes rail and of the PC canvas already offered
every source action the scene service has: rename, duplicate, show or
hide, lock or unlock, the Transform section (Fit, Stretch, Center,
Reset), group, move up and down, remove. Only rename, duplicate (not on
Windows), the moves and remove had keys, and the menu listed only
those. Show or hide, lock and the Transform entries could be reached
only through the menu.

ADR-0119 noted that what the overlay paints was not checked by a test.
Writing that test showed how the overlay chose its cursor: once per
paint, from where the pointer was at that paint, for the overlay's one
hitbox. GPUI resolves the cursor at every pointer event from the
cursors asked for during the last paint (`Window::reset_cursor_style`,
`Frame::cursor_style` in GPUI 0.3), so a pointer moved onto a handle or
the knob with no repaint kept the cursor of the last paint.

## Decision

1. **Four item keys.** Shift+Ctrl+H shows or hides an item (Figma's
   key); Ctrl+L locks or unlocks it; Ctrl+F fits it to the canvas and
   Ctrl+R resets its transform (OBS Studio's "Fit to screen" and
   "Reset Transform"). macOS uses Cmd for Ctrl. They were chosen
   because streamers know them from those applications; they were
   recalled, not checked against those applications' current
   documentation. None of them is a Production tab shortcut, which a
   test checks. Changeable Production shortcuts that read the Hotkeys
   page's rail and preview rows (ADR-0160) would refuse them; that is
   not tested here.
2. **Stretch and Center have no key.** OBS Studio gives them Ctrl+S,
   which means Save everywhere, and Ctrl+D, which Microsoft lists as
   delete and which is Duplicate on macOS here.
3. **Where they work.** In the rail, under the editing predicate of
   ADR-0026 (not in a text field, a menu or a removal question), on the
   item the keyboard is on in the Sources list; in the Scenes list the
   key goes on to the views around. On the PC canvas, after a click on
   it, on the one selected item, as the arrow keys do (ADR-0029), and
   not during a drag. Both run the code the menu entries run, so a
   locked item keeps its transform and the Sources list says why, and
   Fit leaves a group alone, as the menu does not offer it for one.
   Each press is one undo entry.
4. **The menu lists them.** The item menu shows each entry's first key
   on this system beside it and gives all of them to
   `aria-keyshortcuts`, as for the rail's other keys; the Hotkeys page
   lists them in the Scenes and sources and the Preview groups.
5. **Cursors by hitbox.** The overlay now lays out a hitbox for the
   reach of each handle and of each knob (a square 12 screen pixels
   wide around it) and asks for its cursor there: the resize cursor of
   the handle's direction, the crosshair for the knob. The knobs' come
   last, so a knob wins where it overlaps a handle, as it does for a
   press, and a later outline's handles win over an earlier one's.
   GPUI then follows the pointer between paints. During a drag the
   cursor of the drag is still asked for over the whole window.
6. **What the overlay paints is recorded for tests.** `Overlay::plan`
   computes, in window pixels, the safe-area rectangles, the guides,
   the outlines, each knob's stem and knob, and the handles; the paint
   draws that plan. Test builds keep the last plan on the stage.

## Options considered

### Keep one cursor per paint, and repaint on every pointer move

- Pros: no extra hitboxes.
- Cons: a repaint of the stage per pointer move over the canvas, which
  the preview's latency work (ADR-0029) avoids.

### OBS Studio's keys for all four Transform entries

- Pros: one source for every key.
- Cons: Ctrl+S and Ctrl+D mean Save and delete or Duplicate elsewhere.

### Ctrl+Shift+L for lock, as in Figma

- Cons: Ctrl+Shift+L opens the recordings library in the Production
  tab; the rail's deeper key context would hide it there.

## Consequences

- Verified, in headless GPUI windows (`stage::overlay_tests`): the
  canvas is drawn inside the 1440 x 900 test window at 16:9; a selected
  box has its outline, eight 7 px handles and a 9 px knob 20 screen
  pixels above the middle of its top edge on a stem from that edge; a
  locked one has only its outline; the safe areas are two centred
  rectangles of 93 % and 90 % while shown; GPUI's own hit test finds the
  crosshair on the knob and each handle's resize cursor, none inside
  the box, and the crosshair again with no paint between; a turn keeps
  the crosshair over the window until the release; a move that snaps to
  the canvas's centre draws its guide from edge to edge. In
  `stage::item_keys_tests`: the four keys fit, reset, hide, show, lock
  and unlock the selected item from the canvas and from the Sources
  list, one undo entry each; a locked item keeps its transform; with no
  item, two items or no focus nothing changes. `scenes::menus::tests`
  checks that the item menu lists each action's keys.
- Not verified: the platform cursor itself (GPUI's test platform keeps
  it private), the menu and the keys on a screen, at any scale, with a
  screen reader, and on macOS and Linux, whose keys were not compiled.
- The item menu has still no entry that opens the inspector
  (ADR-0144): the inspector belongs to the Production view, which the
  rail cannot reach without an event the view subscribes to.

## Compliance and license notes

No dependency was added. The keys follow conventions of Figma and OBS
Studio; no code or text was taken from them.

## References

- ADR-0026, "Keyboard shortcuts"; ADR-0029, decision 8; ADR-0119.
- GPUI 0.3.0, `Window::set_cursor_style`, `Window::insert_hitbox`.
