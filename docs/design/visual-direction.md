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

## Production workspace

Decided on 2026-12-12 for the Production tab (`TASK.md` 11.4 to 11.6).
The preview dominates; everything else is either always visible and
compact, or opened on demand.

### Anatomy

At the default 1440×900 window, inside the shell's 16 px padding, with
12 px gaps:

| Region | Size | Holds |
|---|---|---|
| Left rail | 232 px | Scenes (content height), Sources (the rest) |
| Centre | flexible | Preview stage (all remaining height), mixer dock below it |
| Right rail | 296 px | Channels, plus at most one drawer below them |
| Transport bar | full width, 60 px | output controls, status line, resource readout, chat toggle |

Surfaces dock in the right rail instead of floating, so nothing ever
covers the program preview. The PC 16:9 and Mobile 9:16 canvases sit side
by side, 16 px apart, as large as the stage allows (its laid-out size
comes from `container_query`); each is a sunken well labelled in its
corner. They show no resolution or frame rate: no canvas configuration
exists yet.

Every panel header is a 28 px row: the title (12 px), optional metadata
(11 px) and quiet buttons share a 20 px line box, so they sit on one
baseline. GPUI's default line box for 12 px text is 19 px, which centres
on a half pixel and put 12 px text 1 px above 11 px text on the same row.
An empty panel shows its empty state directly under its header, the chat
drawer included.

### Always visible and on demand

| Always visible | On demand |
|---|---|
| Preview stage | Chat drawer |
| Scenes and sources | Performance panel (detailed figures) |
| Channels with a go-live switch and status per channel | Mixer body (the dock collapses to a 54 px bar holding its header) |
| Mixer dock, expanded or collapsed | Live and recording timers, and a Dropped chip in the readout, while live or recording (designed, not built: no such state exists yet) |
| Transport bar | Source properties in the right dock (designed, not built: there is no source selection yet) |

One drawer is open at a time: opening the chat replaces the performance
panel and the other way round. The mixer collapses independently.

### Shortcuts

They work while the Production tab is shown; the view takes keyboard
focus whenever it is shown without holding it.

| Action | Windows and Linux | macOS | Also |
|---|---|---|---|
| Open or close the chat | Ctrl+Shift+C | Cmd+Shift+C | the Chat toggle in the transport bar |
| Open or close the performance panel | Ctrl+Shift+P | Cmd+Shift+P | clicking the resource readout |
| Collapse or expand the mixer | Ctrl+Shift+M | Cmd+Shift+M | Hide / Show in the mixer header |
| Close the open drawer | Esc | Esc | the × in the drawer header |

### Channels

The panel lists the user's destinations in their order: platform badge
(a neutral "?" tile for a platform missing from the catalog), channel
name, a status line ("Offline · platform · protocol") and a go-live
switch. Rows are 44 px tall and 4 px apart, so two channels switched on
keep their rims apart. A switch on means the channel goes live with the
next stream; a channel switched on gets a faint accent rim. The status
reads Offline until a streaming service reports connection states.
Production never shows an ingest URL or anything from the credential
store.

With no channel, the panel shows "No channels yet" and an **Add a
channel** button; it and the header's **Manage** button open Settings.
Opening the Destinations category directly needs a Settings API that
does not exist yet.

### Disabled controls say why

A control without a pipeline behind it stays visible, dimmed, and names
what is missing. The status line between the controls and the readout
says "Live, recording, replay and screenshots are not wired yet." and,
while the pointer is over a control, that control's own reason or
shortcut. The same text is the control's accessible description. There
is no tooltip component yet (`TASK.md` 11.3b); visible text comes first.
Every fixed text of the status line fits it at 1280×720, where it is
288 px wide: 58 characters at most, which a unit test checks. Reasons
reported by a port, and errors, may still be cut off there.

### Status tones

| Tone | Colour | States |
|---|---|---|
| Neutral | faint text | offline, idle, stopping |
| Accent | violet, faint glow | live |
| Warning | meter amber | connecting, reconnecting |
| Danger | meter red | failed, errors |

Red stays a signal for failures, as everywhere else.

### Resource figures

- Percentages are whole numbers, clamped to 0–100: "42 %".
- Memory uses binary units: "< 1 MiB", whole MiB below 1 GiB, one
  decimal of GiB below 100 GiB, whole GiB above. System memory reads
  "12.0 GiB of 64.0 GiB".
- Anything not measured is a dash. Nothing is estimated.
- The compact readout (CPU, GPU, RAM, VRAM of Open Record) gives each
  value a fixed-width slot in tabular digits, so changing digits never
  move the bar: 36 px for a percentage and 56 px for memory (the widest
  strings, "100 %" and "1023 MiB", measure 29 and 46 px in Segoe UI). The
  value starts its slot, next to its own label; right-aligned, a dash sat
  closer to the next label than to its own.
- In the performance panel, the Output section carries a "Not wired yet"
  pill until the stream and recording pipeline reports figures.

The figures are sampled about once a second while the Production tab is
shown and the window is not minimised. The view cannot ask the shell
which tab is shown: it notices it was hidden when a redraw it asked for
gets no render, and sampling stops at the second tick after that, so
one more sample can follow a tab switch (seen on Windows: one sample
0.3 s after the switch, stopped 1.3 s after it). Minimising stops it at
the next tick. Showing the tab again, or restoring the window, restarts
it. On Windows a window fully covered by others still counts as visible.
The first sample after a pause keeps memory figures but shows
percentages as dashes, because they would average over the pause.

### Redraws

No animation and no continuous repaint. The view redraws only when what
it shows changes: a formatted figure, the channel list, the virtual
camera status, an open surface, or the control under the pointer.

### Debug demo switch

Debug builds read `OPENRECORD_UI_DEMO`, a comma list: `channels` (or
`1`) seeds four sample channels into an empty repository, `chat` or
`performance` opens that drawer, `mixer-collapsed` collapses the mixer.
Release builds do not contain it.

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
