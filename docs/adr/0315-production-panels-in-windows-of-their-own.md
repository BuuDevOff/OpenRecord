# ADR-0315: Production panels in windows of their own

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 11.5, 11.5e and 10.4; ADR-0041 (the Production
  workspace and `workspace.json`), ADR-0232 (the chat panel), ADR-0255
  (no chat is joined at startup), ADR-0206 (where the main window
  opens), ADR-0166 (projector windows), ADR-0032 (the backdrop while a
  window changes size), ADR-0034 (what can be seen), ADR-0161 (interface
  scale), ADR-0219 and ADR-0265 (safe mode).
- **Code:** `crates/ui/src/views/production/panels/` (`Panels`, the
  windows, the buttons and the headless tests),
  `crates/application/src/ports/panel_windows.rs` (`PanelKind`,
  `PanelWindows`), `WorkspaceStore::panel_windows` and
  `save_panel_windows`, `crates/storage/src/workspace.rs` (version 3).
- **Supersedes / superseded by:** none. Changes point 1 of ADR-0232,
  which kept the chat in the main window, and the last consequence but
  one of ADR-0041.

## Context

With two displays, a streamer keeps the preview on one and the chat, the
mixer or the resource figures on the other. Everything was in one window:
the rails and the mixer take room from the preview, and the chat is
hidden when the window is minimised for a game. The owner allowed code
that opens windows for this on 2026-12-22, on the user's click only.

## Decision

1. **Six panels can leave**: the scenes and sources rail, the channels,
   the mixer, the chat, the Performance panel and the recordings library.
   The preview has its projectors (ADR-0166), and the transport bar stays
   in the main window. A button in each panel's header opens its window.
2. **It is the same panel, not a copy.** The window draws the entities
   the dock draws, or asks the Production view for the panels it draws
   itself, over the same services. While a panel is out, the main window
   does not draw it and gives its room to the preview; the layout asked
   for is not changed.
3. **A panel comes back to its dock** when its window closes, from the
   window's own button, when the layout is reset, and when the display it
   was on is no longer connected. A drawer opens in the dock again, and a
   chat that was pinned comes back pinned. While a panel is out, its
   button and shortcut bring its window forward, or bring the panel back
   when its window is in front already.
4. **Its place is kept beside the layout**, in `workspace.json`, through
   two methods added to `WorkspaceStore` with default bodies, so that the
   frozen `WorkspaceState` does not change. A panel that came back keeps
   its place with `open` off. The file becomes version 3 only once a
   panel has left, so an older build still reads the layout of a user who
   never moved one. The display identifier is compared only, never shown
   or logged.
5. **At the next start** the panels that were out open in their windows,
   behind the main one, which keeps the focus. One whose display is gone
   stays in its dock. A chat window opened that way joins no chat: it
   says so and has a button that does, since starting contacts no server.
   Back in its dock, for whatever reason, it still waits: until that
   button is pressed or the user opens the chat drawer.
6. **The main window's end is theirs.** GPUI tells of a closed window
   before it counts the ones left; the panels' windows are removed at
   that point, so on Windows and Linux the app quits as before.
7. **In safe mode no panel leaves**: the buttons are not drawn and the
   saved windows are neither opened nor changed.
8. **A panel's window follows the app**: the theme and the backdrop
   (GPUI's window background, and the resize animation of ADR-0032 through
   the existing port), the interface scale the main window has, the
   language (its title included) and the tab's shortcuts, custom keys
   too. The source inspector, the transform
   editor and Settings open over the main window, which comes forward.
   The PC canvas opens its menu over itself wherever the scenes are; a
   command that goes on in the rail (a name, a question, the display
   picker) brings the scenes' window forward, or unfolds the rail.
9. **What a panel shows keeps running while it is seen**, whatever the
   main window shows: the once-a-second sampling for the Performance
   panel and the channels, the meters for the mixer. It stops once nothing
   that needs it can be seen.

## Options considered

- **A window per panel with its own views.** Two chats or two mixers
  would each keep their own fields, scroll and gestures, and disagree.
- **Always-on-top windows** (`WindowKind::Floating`). They would sit over
  the game or the main window; a normal window can go behind.
- **`PanelWindows` inside `WorkspaceState`.** One save instead of two,
  but the port is frozen, and moving a window would write the whole
  layout state from another path. The adapter merges both under one lock.
- **Panel windows in the saved layouts.** A saved layout is applied with
  a click; opening and closing windows on it is a larger change of what
  the user sees than the rest. Left out.

## Consequences

- Each window has its own GPUI renderer, so a panel that is out costs
  what a second window costs. Not measured.
- `Surfaces` knows which drawers are out, so every button that says
  whether a drawer is open stays right.
- A text field follows the window that draws it: its focus observer is
  installed again when the window changes.
- The chat's width follows the rail's splitter in the dock; its height
  there is shared with the channels. In its window both are free.
- Applying a saved layout leaves the panels' windows as they are; only
  the reset brings them back.
- Toasts stay in the main window. While only a panel's window is in
  front, notices are told to the system too, as when the app is behind.
- The windows were tested on GPUI's test platform only. How they look,
  the snapping and dragging of their title bar, their backdrop, a display
  really unplugged and Linux and macOS are not verified.
