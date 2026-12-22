# ADR-0248: Shortcut hints that follow the user's keys, and shortcuts that work in the background

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 3.3 (shortcuts, global shortcuts), 11.7 (the
  Hotkeys category of Settings) and 17.10d (Instant Delay shortcuts,
  "global shortcuts with an OS adapter"); ADR-0065 (the global hotkeys
  port and the Windows adapter it describes), ADR-0160 (changeable
  shortcuts of the Production tab), ADR-0149 (how a preference is added
  to the file).
- **Code:** `crates/ui/src/views/production/hotkeys/keymap.rs`
  (`shown`, `observe`, `on_change`), `hotkeys/background.rs`
  (`BackgroundShortcuts`, `chord`, `offered`, `Standing`),
  `crates/ui/src/views/settings/hotkeys/editor.rs` (the switch),
  `crates/application/src/ports/global_hotkeys.rs` (`press_channel`,
  `HotkeyPresses`), `crates/application/src/stand_ins/platform.rs`
  (`InMemoryGlobalHotkeys::hold_elsewhere`),
  `crates/application/src/ports/preferences.rs` (`BackgroundHotkeys`),
  `crates/storage/src/preferences.rs` (format 21),
  `crates/platform/src/hotkeys.rs` and `hotkeys/win32.rs`
  (`SystemGlobalHotkeys`).
- **Supersedes / superseded by:** none. Settles the two items ADR-0160
  left open: the hints that named the default keys, and global hotkeys.

## Context

After ADR-0160 a user could move Record from Ctrl+Shift+R to other keys,
but the transport bar's status line, Record's description and every
`aria-keyshortcuts` of the tab were written from the default keys
(`actions::Shortcut` constants), so they named keys that no longer did
anything. Some of those controls are drawn from a view cache
(`screen_reader::cached`), which redraws only when the view is notified.

Streamers start a recording or a studio transition from a game in front
of Open Record. The port for that existed since ADR-0065 with an
in-memory stand-in only; nothing registered a key with the system, and
the stand-in could not say that another program holds a key.

Constraints: the preferences port and the ports `crates/ui` uses take
additive items only; no new dependency (the platform crate has no
`crossbeam-channel`, which `HotkeyRegistration::new` takes); no window
may be opened; a test never registers a real hotkey.

## Decision

1. **Hints read the keys bound now.** The keymap's global (`Bound`)
   keeps, for every shortcut of the tab, the label and `aria` text of the
   keys it is bound to in the keymap, by its default keys. `shown(cx,
   shortcut)` returns them, or the written-out default before anything
   is bound. The status line's hints (`HintKeys`), Record's description,
   and the `aria-keyshortcuts` of Record, the chat, the library, the
   performance readout, the mixer, the drawers' close buttons, preview
   only, studio mode, the canvas choice, Swap and Transition read it.
   Views drawn from a cache (`StudioBar`, `LayoutBar`) redraw through
   `observe(cx)` when a change is bound; the Production view itself is
   not cached and redraws with its window.
2. **The port gets a press queue for adapters outside the crate.**
   `press_channel(bound)` returns a `HotkeyPresses` sender, whose
   `press` is a `try_send`, and the receiver a `HotkeyRegistration`
   takes. Nothing existing changes. The stand-in gets
   `hold_elsewhere(chord)`, which makes a chord read as `Taken`, and
   `registrations()`.
3. **The Windows adapter, `SystemGlobalHotkeys`,** follows ADR-0065:
   one thread per registration named `openrecord-hotkeys`, which makes
   its message queue (`PeekMessageW`), calls `RegisterHotKey(NULL, id,
   modifiers | MOD_NOREPEAT, vk)` for each chord, reports the states,
   then waits in `GetMessageW`. No window is created, not even a
   message-only one: hot keys registered with no window post
   `WM_HOTKEY` to the registering thread. A chord with the Windows key,
   F12 or an identifier above `0xBFFF` is `Refused` without a call; a
   call that fails is `Taken`. Dropping the registration posts `WM_QUIT`
   and joins the thread, which unregisters each chord first, so the
   next registration never meets its own chords. Letters and digits are
   their ASCII codes, F1 to F24 are `0x70` to `0x87`. One registration at
   a time (`Busy`). Other systems answer `Unavailable`.
4. **Which shortcuts may work in the background.** Those the tab runs
   without its window: Record, studio mode, Transition, Swap and the
   canvas choice, and the seven Instant Delay shortcuts (TASK.md
   17.10d). The panels and preview only change a window that is
   behind. A delay shortcut pressed in the background sends the same
   command as in the window; a large drop is never confirmed for the
   user, and a refusal or the question waits in the quick control's
   menu, drawn when the window is seen again
   (`production/hotkeys/background_delay_tests.rs`).
5. **The switch.** Each of those rows on the Hotkeys page has an "In
   background" switch. A change is saved first, off the UI thread,
   through `PreferencesStore::save_background_hotkeys`
   (`BackgroundHotkeys`: action identifiers, at most 64, the same rules
   as `HotkeyOverrides`; the port's default methods read none and refuse
   to save); a failed save changes nothing and says why.
6. **One registration for every switch on.** `BackgroundShortcuts`, one
   entity per app, turns the keys of each shortcut switched on into a
   `Chord` (a letter, a digit or F1 to F24, with the port's guard; Shift
   alone, punctuation, `fn`, the Windows key and F12 cannot), drops the
   old registration and registers the set on the background executor,
   under a lock that makes changes in a row take their turns; a change a
   newer one overtook registers nothing. It registers again when the
   keys change (the keymap's global), and not when the same chords are
   bound again. While a registration is alive its queue is read every
   40 ms on a timer and each press reaches the Production view as an
   event, which runs the same code as the key binding; Record reads the
   recorder's status first, as the window behind others may not have
   read it for a while. While a shortcut
   is registered, Windows takes its keys before the window, so a press
   in Open Record arrives once, through the port.
7. **Said in words.** Under the row, the page says why a shortcut does
   not work in the background. Keys another program registered reach
   neither the background nor Open Record while that program runs:
   "Another program uses Ctrl+Alt+R, so Open Record does not get these
   keys, in front or behind, while that program runs. Choose other keys,
   or close that program." The other sentences end that the shortcut
   works only while Open Record is in front: keys that cannot (with what
   can), the Windows key, F12, a refusal by the system and a
   registration that failed.

## Consequences

- After a change on the Hotkeys page, the tooltips, Record's
  description and every `aria-keyshortcuts` of the tab name the new
  keys; a headless test moves every shortcut and checks each control
  that named a default.
- Record and the studio commands can run from a game. Tests drive it
  with the stand-in: saved, registered, pressed, released when switched
  off, registered again on new keys (also twice in a row), pressed with
  no frame drawn, refused in words when another program holds the keys
  or the keys cannot.
- `SystemGlobalHotkeys` is tested for its pure parts only (flags,
  virtual keys, refusals, trigger text); the registration with the real
  system is an ignored test that was not run, and no real keyboard was
  used. The adapter takes effect only once the composition root installs
  it in `UiServices::global_hotkeys`.
- The preferences file keeps the switches (`background_hotkeys`, format
  21 of `crates/storage/src/preferences.rs`); a version 20 file reads
  with none switched on.
- macOS and Linux register nothing (ADR-0065 leaves them for later); the
  switch there says global shortcuts are not available, or, for keys
  with the Command or Super key, that the system keeps that key.
- The page's new strings are English literals, as the rest of the
  Hotkeys page is.
- The composition root installs `SystemGlobalHotkeys` from
  `with_system_ports` (`apps/desktop/src/notices.rs`, `99ab0487`). It
  registers nothing until a switch is on: with none saved, a start asks
  the adapter for nothing
  (`background_tests::with_no_switch_on_the_start_asks_the_system_for_nothing`).
  The Instant Delay menu's Return to live and Emergency protection name
  their keys bound now (`107bebb3`), and Settings search finds the first
  "In background" switch (`a51ba239`).
