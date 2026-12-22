# ADR-0160: Changeable shortcuts of the Production tab

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 11.7 (the Hotkeys category of Settings) and
  11.7g (the Hotkeys page listing the shortcuts). Port in
  `crates/application/src/ports/preferences.rs` (`HotkeyOverrides`,
  `hotkey_overrides`, `save_hotkey_overrides`), the in-memory store in
  `crates/application/src/in_memory.rs`, the file in
  `crates/storage/src/preferences.rs` (format 13), the rules in
  `crates/ui/src/views/production/hotkeys/custom.rs`, the keymap in
  `crates/ui/src/views/production/hotkeys/keymap.rs`, the editor in
  `crates/ui/src/views/settings/hotkeys/editor.rs`. Builds on ADR-0026
  (keys of the scenes rail), ADR-0029 (keys of the preview), ADR-0168
  (the item shortcuts of the rail and the preview, checked the same way)
  and ADR-0149 (how a preference is added to the file).
- **Supersedes / superseded by:** none.

## Context

The Hotkeys page listed every shortcut the build binds, read from the
binding tables, and none could be changed. Users of streaming software
expect to put Record, the studio transition and the panels on keys of
their own choosing.

Constraints:

- GPUI 0.3 dispatches key bindings before key-down listeners
  (`window.rs`, `dispatch_key_event`). A binding in the `Production` key
  context therefore wins over a text field, a slider or the mixer inside
  the tab, which handle their keys in listeners.
- The keymap only grows. `App::clear_key_bindings` drops every binding of
  every view (the scenes rail, the preview, the mixer, the inspector),
  which are bound as each view is made.
- `KeyBinding::new` takes `&'static str` and panics on keys it cannot
  parse; `KeyBinding::load` takes any string, returns an error, and reads
  keys through the system's keyboard mapper.
- Each Production view binds the tab's defaults again as it is made.
- The preferences port is used by the interface: only additive items.

## Decision

1. **What may change.** The shortcuts of the Production tab, every
   binding of `actions::bindings()`. Their identifier, kept in the
   preferences, is the GPUI name of the action
   (`production::ToggleRecord`). The keys of the scenes rail, the
   preview, the mixer, text fields, sliders and Settings stay as they
   are and are listed only.
2. **One keystroke.** Keys are recorded in a field that takes the place of
   the key cap after Change. A modifier alone waits for the key; Escape
   alone stops recording; Tab and Shift+Tab stop recording and move the
   focus on. Anything else is the candidate, written
   `fn-ctrl-alt-cmd-shift-<key>`, modifiers in that order. No chords.
3. **The rules**, in this order. Keys equal to the action's own default
   are always allowed unless another action of the tab holds them. Other
   keys are refused when they are:
   - Tab, Enter, Space, Escape, Backspace, Delete, Insert, an arrow, Home,
     End, Page Up, Page Down or Menu, with any modifier: the controls and
     text fields need them;
   - held with the Windows or Super key, except on macOS: the system keeps
     them;
   - held with no Ctrl or Alt (on macOS no Cmd or Control) and not F1 to
     F24: they would catch typing;
   - the secondary key with A, C, X or V: select all, copy, cut and paste
     of text fields;
   - the keys of another shortcut of the tab, then of a row of the scenes
     rail or the preview on the Hotkeys page, compared as the user reads
     them. The refusal names that action:
     `Ctrl+Shift+C is taken by "Open or close the chat". Choose other
     keys, or change that shortcut first.`
4. **Reset.** Reset gives one action its default back, refused the same
   way when another action took that default meanwhile. Reset all gives
   every default back and is always allowed.
5. **Saving.** A change is saved first, off the UI thread, through
   `PreferencesStore::save_hotkey_overrides`, and bound only once saved;
   a failed save changes no shortcut and says why. `HotkeyOverrides`
   holds the changed actions only, each with its keys: at most 64, plain
   ASCII identifiers (letters, digits, `:`, `_`, `.`, up to 96 bytes) and
   keystrokes (visible characters, up to 48 bytes), no keystroke given to
   two actions. The port's default methods read none and refuse to save,
   so older adapters keep compiling.
6. **The file.** `preferences.json` goes to format 13 with a top-level
   `hotkeys` object, action identifier to keys. Version 12 and older files
   read as `{}` and are rewritten as version 13 at the next save. A set
   that is not valid makes the file corrupt, as other invalid values do.
   At start, a saved change for an action the build does not have, or
   that now conflicts with a default, is left out and the action keeps
   its default; it is dropped from the file at the next save.
7. **The keymap.** A change is added on top of the keymap: `Unbind` of the
   action on the keys it had, in the tab's key context, then the action
   on its new keys, both built with `KeyBinding::load` from the binding
   being replaced (its action and context). The keymap ranks a later
   binding above an earlier one at the same context depth, so the newest
   choice wins. `actions::bind_keys`, which each Production view calls,
   binds the defaults and then the saved changes again, so a new view
   never brings a default back. `Unbind` compares keystrokes: for the
   defaults' keys (letters with Ctrl and Shift, Escape), `load` and `new`
   give the same keystroke on every system.

## Consequences

- Every shortcut of the Production tab can be moved, and the move
  outlives a restart. Tests drive it headlessly: the rules and the
  table, keystrokes sent to a window in the tab's key context before and
  after a change, a reset and a reset of all, and the editor recording
  keys, refusing taken ones with the holder's name, saving through the
  port and failing without a change.
- The tooltips and `aria-keyshortcuts` of the transport bar, the mixer,
  the studio bar and the layout buttons are written from the default
  keys (`actions::Shortcut`, constants) and still name the defaults after
  a change. Routing them through the table is left for later.
- Keys with Shift and a digit or punctuation go through the Windows
  keyboard mapper of `KeyBinding::load`, which rewrites them to the
  shifted character; a real keyboard was not used to check that such a
  recorded shortcut fires. The headless tests use GPUI's test keyboard,
  which does not rewrite.
- Ctrl+Alt is AltGr on many keyboard layouts; a shortcut on Ctrl+Alt and
  a letter can take a character those layouts type with AltGr. The rules
  do not refuse it.
- The page's strings are English literals, as the Hotkeys page was; the
  catalog of ADR-0118 does not cover it yet.
- Global hotkeys, which work while Open Record is in the background, and
  other keys for the rail, the preview and the controls are not part of
  this decision.
