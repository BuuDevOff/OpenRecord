# ADR-0161: Interface scale and motion in the display settings

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 11.8 (Display settings: themes, layout, preview
  quality, UI scaling and animation preferences), 11.8e (Motion, Full or
  Reduced), 11.10 (layouts at four displays and scales); ADR-0002 (the UI
  sees ports only), ADR-0015 (`unsafe` in FFI modules only), ADR-0040
  (headless UI tests), ADR-0041 (the layout in `workspace.json`),
  ADR-0095 (preview quality), ADR-0157 (the same shape for the system's
  contrast); `docs/design/visual-direction.md` (Motion).
- **Code:** `crates/application/src/ports/preferences.rs`
  (`DisplaySettings`, `MotionChoice`, `PreviewDetail`, `UI_SCALE_STEPS`,
  `PreferencesStore::display_settings`), `ports/system_motion.rs`
  (`SystemMotion`, `FixedMotion`), `crates/platform/src/motion.rs` and
  `motion/win32.rs` (`SystemAnimations`), `crates/storage/src/preferences.rs`
  (format 12), `crates/ui/src/tokens.rs` (`px`, `design`, `ui_scale`),
  `crates/ui/src/views/shell/display_settings.rs`,
  `crates/ui/src/views/settings/appearance.rs`,
  `crates/ui/src/views/shell.rs`, `shell/ui_scale_tests.rs`,
  `crates/ui/src/views/production/stage/mod.rs` and `stage/overlay.rs`.

## Context

The Display section of Settings > Appearance offered Motion (Full or
Reduced, kept in `workspace.json`), the preview quality (kept for the
session only, ADR-0095) and layout presets. Two display settings of
11.8 were missing: an interface scale of Open Record's own, and motion
that follows the system's animation setting. GPUI 0.3.0 follows the
system's display scale (DPI) but has no zoom of its own: its window
scale factor can only be overridden in tests, and its `rem` size reaches
only sizes written in `rems`, while the views draw design sizes in
logical pixels through `tokens::px`. GPUI reads no system motion
setting either; its springs and animations check one switch,
`App::reduce_motion`. The workspace port is frozen, so its `Motion` and
`DisplayPreferences` stay as they are.

## Decision

1. **The display settings are preferences.** `DisplaySettings` holds the
   interface scale in percent, one of `UI_SCALE_STEPS` (80, 90, 100, 110,
   125 and 150), the `MotionChoice` (System, the default, Full or
   Reduced) and the `PreviewDetail` (Full, Balanced or Low).
   `PreferencesStore` gains `display_settings` and
   `save_display_settings` with defaults: a store that does not keep
   them reads none and refuses a save. `preferences.json` format 12 adds
   a `display` section; a version 11 file reads without it, and a scale
   between the steps or an unknown name makes the file corrupt.
2. **The scale multiplies the design sizes.** `tokens::px` multiplies
   every size by the interface scale, held per thread (GPUI draws on one
   foreground thread; each test's thread starts at 100 %). The type
   scale, spacing, radii, control heights and icons follow it, with
   every other size a view draws through `tokens::px`. Sizes GPUI
   measures (bounds, the window, the pointer) are logical pixels already:
   they are compared with sizes from `tokens::px`, and turned back into
   design pixels with `tokens::design` where a view stores or arranges
   them: the splitter's pointer, the Production arrangement, the
   preview stage's canvases and the routing matrix's culling. The
   slider maps the pointer with the thumb at its drawn size, and the
   stage overlay maps the canvas to the screen in logical pixels. GPUI's display scale still applies on top.
3. **A small window lowers a large scale.** The shell sets the scale
   first thing in each frame (`display_settings::fit`): a step above 100 % is
   lowered, never under 100 %, while the window would give the layout
   less than its smallest room, 960 x 600 design pixels (the window's
   smallest size at 100 %). 1920 x 1080 has room for every step; 1280 x
   720 for 120 % at most; the smallest window draws at 100 %.
4. **Motion follows the system unless overridden.** `SystemMotion`
   answers whether the user turned the system's animations off, or that
   it cannot tell. On Windows `SystemAnimations` reads
   `SPI_GETCLIENTAREAANIMATION` (Settings > Accessibility > Visual
   effects > Animation effects) in its own FFI module, through a
   `windows` feature the platform crate already enables. macOS and Linux
   answer that they cannot tell, so System is Full there. The display
   settings set `App::reduce_motion` from the choice and the answer, and
   every animated component already checks that one switch and draws its
   end state. The system is asked at start and whenever the window is
   activated. Choosing Full or Reduced also keeps it in `workspace.json`
   for builds before format 12; without saved display settings, a
   Reduced kept there stays Reduced and Full becomes System.
5. **One place applies them.** `display_settings` keeps the settings in a
   GPUI global, applies a change to every window at once (redrawing
   cached views too) and saves it 400 ms after the last change on the
   background executor, or when the app quits; a failed read or save is
   shown on the Appearance page.

## Consequences

- Users can enlarge or shrink text and controls without changing the
  system's display scale, and get reduced motion from the setting they
  already chose in Windows.
- Below 100 % controls fall under the 24 px target of WCAG 2.5.8; it is
  the user's choice, as a browser's zoom is.
- A view that feeds a measured size back through `tokens::px` draws it
  scaled twice at a scale other than 100 %. The layout tests at every
  step catch it for the parts they see; canvases that draw with GPUI's
  own `px` (the patchbay, the meters) keep their size and stay right.
- The preview quality is now kept between sessions.

## Not done

- The system's reduce-transparency setting changes the window's backdrop,
  which this decision does not touch.
- macOS ("Reduce motion") and Linux (the desktop's animation setting) are
  not read.
- The preview stage's canvases are fitted in design pixels, and its
  overlay maps the canvas to the screen in logical pixels, only once the
  change waiting in `stage/mod.rs` and `stage/overlay.rs` lands (those
  files held other work when this was written); until then, at a scale
  other than 100 %, the canvases are drawn at the scale twice.
- The system's animation setting is not watched: a change while the
  window stays in front shows at its next activation.
- Not looked at in a real window at any scale; the headless tests use
  GPUI's stand-in text system, so a label may be a few pixels longer on
  screen.
