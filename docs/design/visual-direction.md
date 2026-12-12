# Visual direction

Owner decision, 2026-12-12. This is the reference for `TASK.md` §11
(themes, design tokens, Display settings). The theme ADR that implements
it must follow it or record why it cannot.

## Look

- **Glass UI.** The window is translucent: the desktop behind it shows
  through. Panels are slightly denser glass layers with thin light
  borders and rounded corners.
- **Two themes**, each with an opaque fallback:
  - **Dark Glass** (the "Darker" theme): graphite glass, black lifted
    slightly towards grey (`#1E1E24` base, panels `#27272E`). On
    2026-12-12 the owner first asked for a greyer background, then for
    something darker, close to Discord's near-black greys.
  - **Light Glass**: frosted white glass with dark text.
- **Palette: black and violet**, from the logo. The brand accent is
  violet (`#7C3AED` to `#A78BFA`), used for the active tab, primary
  buttons (Go Live, Record), toggles, slider thumbs and focus. Red is not
  a brand color; it stays a functional signal only (errors, audio
  clipping).

## User settings (Display tab)

| Setting | Range | Applies to |
|---|---|---|
| Theme | Dark Glass, Light Glass | the whole UI |
| Window opacity | 0–100 % | alpha of the window background tint |
| Background blur | 0–100 % | 0: crisp see-through; above 0: the system blur (fixed radius) plus a frost veil that thickens with the value |
| Blur material | Acrylic, Mica | what the system blurs: the windows behind (Acrylic) or the wallpaper only (Mica, Windows 11) |
| Ambient light | 0–100 %, default 50 % | two coloured lights behind the glass, and the specular rim and sheen on glass surfaces |
| Glow intensity | 0–100 %, default 20 % | the violet halo around active controls; light and steady by default |
| Opaque fallback | on / off | used when transparency is unavailable or disabled |

## What each platform allows

GPUI 0.3 exposes the window backdrop as `WindowBackgroundAppearance`
(`Opaque`, `Transparent`, `Blurred`, and on Windows 11 `MicaBackdrop` and
`MicaAltBackdrop`). The operating system draws the blur; applications
cannot set its radius.

- **Windows 11.** `Transparent` gives a crisp see-through window;
  `Blurred` gives the acrylic blur; `MicaBackdrop` gives Mica. Opacity is
  continuous through the background tint. **The blur radius is fixed by
  Windows.** The blur setting is still continuous: 0 asks for
  `Transparent`, anything above asks for the chosen material, and Open
  Record composites a frost veil (up to 35 % alpha) into the window
  tint. In Dark Glass the veil (`#3A3A42`) is a little lighter than the
  base, so a higher value evens out the backdrop: bright areas darken,
  dark areas lift, and the glass stays dark. The veil lowers the contrast of what shows through;
  it does not change the system blur radius.
- **macOS.** Translucent materials with a few system-defined blur
  strengths; steps map to those materials.
- **Linux.** Depends on the compositor. Some (KDE Plasma, Hyprland) blur
  behind windows, many do not. Where blur is unavailable the setting is
  disabled and explained; transparency without blur still works where
  the compositor supports alpha.
- **Glow and ambient light** are drawn by Open Record itself, so they are
  fully adjustable everywhere.

A continuous blur radius would require Open Record to capture and blur
the desktop behind its own window, which costs GPU time and conflicts
with the capture pipeline. It is out of scope unless the owner asks for
it explicitly.

## Glass surfaces and controls

Added on 2026-12-12 after the owner asked for glassmorphism with small
reflections and glows, lit by the light behind the glass, and for new
sliders, switches and buttons.

- **Light behind the glass.** Two soft coloured lights (violet at the top
  left, indigo at the bottom right; violet and orchid in Light Glass) sit
  under every panel and show through its translucency. Each is the
  blurred shadow of an ellipse, one GPU quad. They are **static**: no
  animation and no pointer tracking, so the window does not redraw
  between interactions while a recording or a stream runs.
- **Reflections.** Every glass surface catches a 1 px specular line along
  its top edge (an inset shadow, so it follows the rounded corners) and a
  faint diagonal sheen from the upper left. Both scale with Ambient
  light; a faint rim stays at 0.
- **What this is not.** GPUI 0.3 cannot run custom shaders or sample the
  desktop behind the window, so the lights and reflections do not react
  to what is actually behind the window. Only the system blur does. The
  effect is drawn, not computed from the backdrop.
- **Controls.** Sliders have one continuous sunken rail, a fill lit from
  deep to light violet, a pearl thumb with a violet core, a fixed-width
  readout and a visible focus ring. Switches have a sunken track and a
  pearl knob 3 px from every edge; when on, the track fills with lit
  violet glass. Segmented controls are a sunken well whose corners are
  concentric with the raised selected option. Primary buttons are lit
  violet glass with a specular top edge; secondary buttons are raised
  clear glass. Labels keep one weight in every state, so selecting never
  shifts the layout.
- **Type.** Panel titles are in sentence case, not capitals.

## Settings

Added on 2026-12-12 with the Settings pages (`TASK.md` 11.7). These
sizes come from the code; they have not been checked on screen yet.

- **Rail and page.** A 208 px glass rail of 32 px category rows on the
  left; the selected row is raised and carries a 2 px vertical violet
  streak, the active tab's underline turned upright. The page column is
  at most 720 px wide, scrolls on its own, and starts with a 20 px
  semibold title and a one-line summary in muted text.
- **Fields.** A caption label (11 px, medium, muted), the control, then
  one line of help in faint text, which an error replaces in the error
  colour so the field keeps its height. Text fields are sunken wells as
  high as a button (34 px) with a steady 2 px violet caret and the violet
  focus ring and glow of the other controls; an invalid field gets an
  error-coloured border.
- **Error colour.** `Palette::error_text`: `#F87171` on Dark Glass
  (5.4:1 on the graphite panel) and `#B91C1C` on Light Glass (6.5:1 on
  white), because the meter red reaches only 2.8:1 on white. Red stays a
  functional signal.
- **Stream keys.** Key fields show one bullet per character until the
  user presses Show inside the field, hide again as soon as focus leaves
  the field, and never copy or cut: GPUI 0.3 cannot mark clipboard
  content as excluded from the Windows clipboard history, so secrets are
  not put on the clipboard at all.
- **Destinations.** 56 px rows with a 32 px platform badge, the channel,
  one caption line (platform, protocol, server, cut with an ellipsis), an
  on/off switch, Edit and Remove. Removing asks inline, under the row,
  with Keep first. Adding is two steps: a grid of 224 × 72 px platform
  tiles (40 px badge, 8 px gaps, three across the widest page) with a
  search field and a category filter, then a form at most 560 px wide.
  Platforms that only offer sign-in are dimmed; the custom server is
  always the last tile.
- **No pretend controls.** Accounts lists the platforms that offer
  sign-in with a disabled Connect button and the reason written under
  it, "OAuth sign-in is not available yet"; the categories that have no
  settings yet say what is true of this build and what will come, with
  no control that would do nothing.
- **Keyboard.** Tab and Shift+Tab move between the controls of the tab;
  focused buttons, tiles and rows show a violet border and take Enter
  and Space; Escape leaves the picker, the form or a removal question.

## Accessibility

- Text over glass must keep WCAG AA contrast. Panels that hold text keep
  a minimum density whatever the opacity setting, or the theme raises it
  automatically.
- The system "transparency effects off" (Windows) and "reduce
  transparency" (macOS) settings switch to the opaque fallback.
- High-contrast mode uses opaque surfaces only.

## Mockups

Mockups of both themes and of the Display settings were generated with
Higgsfield (GPT Image 2.6) on 2026-12-12. They are illustrations of the
intended look, not screenshots of the product, and must be labeled as
mockups wherever they appear (`TASK.md` 1.2).
