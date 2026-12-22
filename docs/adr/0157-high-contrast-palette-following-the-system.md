# ADR-0157: High-contrast palette following the system

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 11.2c (follow the system high-contrast setting),
  11.3b (accessible contrast); ADR-0002 (the UI sees ports only), ADR-0015
  (`unsafe` in FFI modules only), ADR-0040 (headless UI tests), ADR-0118
  (the same shape for the system's languages);
  `docs/design/visual-direction.md` (Accessibility).
- **Code:** `crates/application/src/ports/system_contrast.rs`
  (`SystemContrast`, `FixedContrast`), `crates/platform/src/contrast.rs`
  and `contrast/win32.rs` (`SystemHighContrast`),
  `crates/ui/src/theme.rs` (`Contrast`, `ThemeSettings::contrast`, the
  high-contrast palette), `crates/ui/src/tokens/contrast.rs`,
  `crates/ui/src/services.rs` (`UiServices::system_contrast`),
  `crates/ui/src/views/shell.rs` and `shell/appearance_tests.rs`.

## Context

The visual direction says high-contrast mode uses opaque surfaces only.
Open Record's Glass palette lets part of the desktop show through its
panels and holds text to WCAG AA (4.5:1) over any backdrop, which is not
what a user who turned a contrast theme on in the system asked for. The
UI may not ask the operating system itself (ADR-0002), and the
window's backdrop (the material the compositor blurs) belongs to other
work: changing it is out of scope here.

## Decision

1. **A port for the setting.** `SystemContrast::high_contrast()` answers
   whether the user turned high contrast on; `false` when the system has
   none or cannot be asked. It is quick and may be called on the UI
   thread. `FixedContrast` answers off for builds that cannot ask, and a
   test can switch it.
2. **Windows reads `SPI_GETHIGHCONTRAST`.** `SystemHighContrast` in
   `openrecord-platform` reads the `HCF_HIGHCONTRASTON` flag through the
   `windows` crate features the crate already enables, in its own FFI
   module (`contrast/win32.rs`, ADR-0015 policy). macOS ("Increase
   contrast") and Linux (the desktop's high-contrast theme) are not read
   yet: they answer off.
3. **A palette variant, not a theme.** `ThemeSettings` gains a
   `contrast` field (`Standard` or `High`). It is the system's state, not
   a choice of the Appearance page: `to_preferences` leaves it out,
   `from_preferences` starts at `Standard`, and the preferences format is
   unchanged. In `High`, `palette()` draws the high-contrast variant of
   the chosen theme (dark stays dark, light stays light): window, panels
   and menus opaque whatever the window opacity and blur, no coloured
   lights, sheen, specular line or glow, one colour for primary text and
   one for muted and faint text. The backdrop the window asks for
   (`background_appearance`) does not change; the opaque window covers
   it.
4. **Held higher than AA.** Every text colour reaches 7:1 (WCAG 2.2
   1.4.6, AAA) and every outline, the lit edge, the knob of a switch and
   the focus ring 4.5:1, on every surface the views draw them on, the
   bare window included, at every window opacity and blur step over the
   517 sampled backdrops. White text on the accent and Danger fills
   reaches 7:1. `tokens::contrast` tests all of it.
5. **The shell follows it.** `Shell::new` reads the port before it sets
   the `Appearance` global, so the first frame is already in the right
   contrast. A contrast theme is switched in the system's settings, away
   from Open Record, so the shell reads the port again when its window is
   activated and when the window is told its appearance changed; a change
   redraws every view through the global and is never saved.

## Consequences

- Users of a Windows contrast theme get an opaque, unlit palette that
  meets AAA text contrast, without touching Open Record's settings, and
  their saved glass settings come back when they turn it off.
- The system's own contrast colours (a Windows contrast theme's chosen
  text, background and highlight colours) are not used: the palette keeps
  Open Record's black and violet, held to the ratios above.
- Status pill tones that reuse the meter colours as text are not part of
  the check, in either contrast.
- The setting is not polled: a change while the window stays in front
  and is not told of an appearance change shows at the next activation.

## Not done

- The system's reduce-transparency setting ("Transparency effects" off on
  Windows, "Reduce transparency" on macOS) changes the window's backdrop,
  which this decision does not touch.
- macOS and Linux detection; the Appearance page does not say yet that
  the system's high contrast is in force.
- No check in a real window, with a real contrast theme, or with a
  screen reader.
