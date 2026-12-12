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
| Background blur | 0–100 % | 0: crisp see-through; above 0: the system blur plus a frost veil that thickens with the value |
| Blur material | Acrylic, Mica | what the system blurs: the windows behind (Acrylic) or the wallpaper only (Mica, Windows 11) |
| Glow intensity | 0–100 % | the violet glow on active elements and the window edge |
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
  Record composites a frost veil (up to 45 % alpha) into the window
  tint, so a higher value diffuses the backdrop further. In Dark Glass
  the veil is one step above the base, so the glass stays dark. The veil lowers the contrast of what shows through;
  it does not change the system blur radius.
- **macOS.** Translucent materials with a few system-defined blur
  strengths; steps map to those materials.
- **Linux.** Depends on the compositor. Some (KDE Plasma, Hyprland) blur
  behind windows, many do not. Where blur is unavailable the setting is
  disabled and explained; transparency without blur still works where
  the compositor supports alpha.
- **Glow** is drawn by Open Record itself, so its intensity is fully
  adjustable everywhere.

A continuous blur radius would require Open Record to capture and blur
the desktop behind its own window, which costs GPU time and conflicts
with the capture pipeline. It is out of scope unless the owner asks for
it explicitly.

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
