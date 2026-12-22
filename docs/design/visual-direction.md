# Visual direction

Owner decision, 2026-12-12. This is the reference for `TASK.md` §11
(themes, design tokens, Display settings). The theme ADR that implements
it must follow it or record why it cannot.

## Look

- **Glass UI.** The window is translucent: the desktop behind it shows
  through. Panels are slightly denser glass layers with thin light
  borders and rounded corners.
- **Two themes**, each with an opaque fallback:
  - **Dark Glass** (the "Darker" theme): black-tinted glass. The window
    background is RGB 10, 8, 10 (`#0A080A`) at every opacity, so a
    see-through window reads as a pane of tinted black glass; panels
    stay graphite (`#27272E`). On 2026-12-12 the owner first asked for a
    greyer background, then for something darker, close to Discord's
    near-black greys (`#1E1E24`); on 2026-12-13 for this black tint.
  - **Light Glass**: frosted white glass with dark text.
- **Palette: black and violet**, from the logo. The brand accent is
  violet (`#7C3AED` to `#A78BFA`), used for the active tab, primary
  buttons (Go Live, Record), toggles, slider thumbs and focus. Red is not
  a brand color; it stays a functional signal only (errors, audio
  clipping).

## User settings (Settings, Appearance page)

| Setting | Range | Applies to |
|---|---|---|
| Theme | Dark Glass, Light Glass | the whole UI |
| Window opacity | 0–100 % | alpha of the window background tint |
| Background blur | 0–100 % | 0: crisp see-through; above 0: the system blur (fixed radius) plus a frost veil that thickens with the value |
| Blur material | Acrylic, Mica | what the system blurs: the windows behind (Acrylic) or the wallpaper only (Mica, Windows 11) |
| Ambient light | 0–100 %, default 50 % | two coloured lights behind the glass, and the specular rim and sheen on glass surfaces |
| Glow intensity | 0–100 %, default 20 % | the violet halo around active controls; light and steady by default |
| Opaque fallback | on / off | used when transparency is unavailable or disabled |
| Pointer light | on / off, default off | a light on the Production tab's glass panels from where the pointer is (see "Glass surfaces and controls") |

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
  tint. In Dark Glass the veil is the black tint itself, so a higher
  value makes the glass denser, never greyer. The veil lowers the
  contrast of what shows through; it does not change the system blur
  radius.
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
- **Pointer light (opt-in).** Added on 2026-12-13 from the owner's
  brief, which asked for a sheen that follows the pointer. It departs
  from the static lights above, so it is off by default and stays an
  option until the owner decides whether to keep it (Settings >
  Appearance, "Pointer light"). When it is on, with glass surfaces and
  GPUI's reduce-motion flag clear, each glass panel of the Production
  tab catches a light from where the pointer is: a linear gradient on
  the panel's rounded rectangle, under its content, brightest on the
  side facing the pointer and gone by the middle of the panel. It is
  strongest with the pointer on the panel's edge and gone 160 px away or
  at the panel's centre, never stronger than the fixed sheen and in its
  colour, so Ambient light scales both. The preview stage never catches
  it. A view is drawn again only for a pointer move of 2 px or more
  within 160 px of one of its panels; the stage is never drawn again for
  it (`crates/ui/tests/pointer_light.rs`). Open Record does not yet set
  the reduce-motion flag from the system setting. Not looked at on
  screen.
- **What this is not.** GPUI 0.3 cannot run custom shaders or sample the
  desktop behind the window, so the lights and reflections do not react
  to what is actually behind the window. Only the system blur does. The
  effect is drawn, not computed from the backdrop.
- **Controls.** Redesigned on 2026-12-13 (`TASK.md` 11.3, 11.3b). The
  sizes below come from `crates/ui/src/tokens.rs` and are checked by
  headless GPUI tests (bounds of the laid-out elements); they were not
  captured on screen.
  - *Sizes.* Three control heights: 24 px (switches, slider bands,
    tooltips), 28 px (quiet and icon buttons, segmented options), 34 px
    (buttons, the segmented well, text fields). Icons are 12, 16 or
    20 px, one per height. Every pointer target is at least 24 × 24 px
    (WCAG 2.2, 2.5.8). Type: 11, 12, 13, 15 and 20 px on line boxes of
    16, 16, 20, 24 and 28 px, on a 4 px grid, so text centres on a whole
    pixel in an even control. Labels keep one weight in every state, so
    selecting never shifts the layout.
  - *Outlines.* The outline of every control (rails, tracks, wells,
    secondary buttons, the thumb, the bubbles) is
    `Palette::control_border`, 3:1 against its surface over any backdrop
    (below); `Palette::border` stays for decorative hairlines.
  - *Buttons.* Primary: violet 600 to 700 glass with a 1 px specular top
    edge, a faint inner rim, the control drop shadow (1 px down, 2 px
    blur, 40 % black) and the fixed violet glow at its resting level;
    under the pointer the fill turns flat violet 600, pressed violet 700.
    Danger: red 600 to 700, pressed red 800, no glow; it confirms a
    removal (scene, destination, original recording). White text keeps
    4.5:1 on every stop (lowest: red 600, 4.83). Secondary: raised clear
    glass with the control outline. Quiet: no fill until the pointer is
    over it (Cancel). Icon button: a 28 px square quiet button with a
    16 px icon, an accessible name and a tooltip. Disabled: 45 %
    opacity; Enter and Space never click it, even focused, and callers
    give it no click handler.
  - *Switch.* A 44 × 24 px track and an 18 px knob, 3 px from every
    edge (20 px of travel), on the snap spring. Off: a sunken well with
    the control outline and a flat knob at the left end (pale grey in
    Dark, slate in Light). On: violet 700 to 500 with the resting glow,
    a pearl knob with a specular highlight at the right end, and the lit
    outline (`lit_edge`: violet 200 in Dark, 800 in Light); under the
    pointer the edge takes the muted (off) or primary (on) text colour.
    The violet alone falls to about 1:1 against a Dark panel over a
    white backdrop, so the state is carried by the knob's end of a
    track whose outline keeps 3:1 on every panel.
  - *Slider.* A 24 px band holds a 6 px rail with the control outline, a
    fill from violet 700 to 400 with the resting glow and the lit outline
    (so the rail is outlined end to end at 3:1), and an 18 px pearl
    thumb with a specular highlight, the outline, the knob shadow and the
    glow, brighter while dragged. The thumb travels the band width less
    one thumb. While the thumb is dragged, a 48 × 24 px bubble 6 px above
    it shows the value. The readout is 56 px wide. Drawing a slider
    formats nothing: "0 %" to "100 %" come from a table built at compile
    time.
  - *Segmented control.* A 34 px well (1 px outline, 2 px inset) of 28 px
    options. One violet 600 to 700 glass thumb slides between options on
    the glide spring (stiffness 900, damping 60, mass 1: critically
    damped), painted from the bounds the options were laid out at, so
    each option keeps the width of its label. One Tab stop: Left and Up,
    Right and Down, Home and End.
  - *Tab bar.* One Tab stop: Left and Right (round the ends), Home and
    End move a ringed cursor; Enter or Space opens the tab under it; Tab
    and Shift+Tab leave it.
  - *Tooltip.* A 24 px bubble (`panel_strong`, the control outline, the
    overlay shadow of 6 px down and 16 px blur at 45 %, 12 px text), 6 px
    under its control. It shows after the pointer rests 500 ms, at once
    on keyboard focus, and Escape hides it (WCAG 2.2, 1.4.13).
  - *Motion.* Springs run only while something moves: a settled control
    asks for no frame, and with reduced motion none animates (measured,
    `docs/benchmarks.md`).
- **Contrast over any backdrop.** Computed, not captured. Panels never
  get thinner than 80 % (`MIN_TEXT_PANEL_ALPHA`), and where the window
  tint is thin (under 35 % opacity without blur, under 18 % at the
  default blur) they thicken until at most 13 % of the backdrop shows
  through (`MAX_BACKDROP_SHARE`: 87 % panels on a clear window; the
  default settings let 4.3 % through and keep their 82 % panels). Faint
  text keeps its token up to 5 % (Dark) or 7 % (Light) of the backdrop,
  then moves to the muted colour, reached at 13 %; primary and muted
  text always keep their tokens. At the default settings all three are
  their tokens.
  Tests (`tokens::contrast`) composite 517 backdrops (an 8 × 8 × 8 RGB
  grid, black, white and saturated primaries) under the window tint at
  window opacity every 5 points and blur every 10, and the 27 backdrops
  whose channels are 0, 50 % or 100 % at every whole opacity and blur,
  on every panel surface (panel, panel_strong, raised and hovered glass,
  a selected row on a panel and in a menu, a well on a panel and in a
  menu), in both themes. Both sweeps give the same lowest ratios, Dark /
  Light: text 6.80 / 9.93, muted text 4.57 / 5.05, faint text
  4.57 / 4.55, accent text 5.26 / 4.88, error text 5.05 / 5.44, control
  outline 3.17 / 3.44, focus ring 3.96 / 3.86, the knob of a switch that
  is off 5.61 / 3.36, the lit outline 5.26 / 4.88.
  `theme::tests::contrast_sweep_over_any_backdrop` keeps the narrower
  sweep (panel, panel_strong and well at the clearest window, blur off
  and at the frost limit).
- **Lit controls.** The violet of a switch that is on and of a slider's
  fill falls under 3:1 against a panel over some backdrops (lowest
  1.03:1 Dark over white, 1.48:1 Light over black). Both carry the lit
  outline (`lit_edge`: violet 200 in Dark, 800 in Light, at least 3:1 on
  every panel), so the switch's state shows by its knob's end of an
  outlined track and the slider's rail is outlined end to end, with the
  thumb and the readout giving the value.
- **Contrast of every token pair.** The same test computes each pair
  on every surface it is drawn on, the bare window included, in both
  themes, opaque and as glass at the default settings over 27
  backdrops. Text, muted, faint, accent and error text keep 4.5:1 (no
  text is large enough for 3:1); control outlines, the focus ring, the
  knob of a switch that is off and the lit outline keep 3:1. Faint and
  accent text are measured on panels only: the bare window carries the
  title bar, page headers and page notes in primary and muted text
  (Settings notes outside a panel use `page_note`, in muted text), and
  the errors of a Settings page. Lowest ratios, Dark / Light: text
  9.13 / 8.93, muted 6.19 / 4.55, faint 4.78 / 4.65, accent 7.29 / 5.58,
  error 6.84 / 4.89, control outline 3.83 / 3.31, focus ring
  5.36 / 3.47, knob off 6.60 / 3.90, lit outline 7.29 / 5.58. Faint text
  was lightened in Dark (#B3B0C2) and darkened in Light (#57516D) to get
  there, and the off knob of a Light switch is slate (#6E6884): a white
  knob vanished on its light well (1.15:1). Text on the bare window is
  held over every backdrop by its plate (Accessibility, below).
- **Type.** Panel titles are in sentence case, not capitals.

## Production workspace

Decided on 2026-12-12 for the Production tab (`TASK.md` 11.4 to 11.6).
The preview dominates; everything else is either always visible and
compact, or opened on demand.

### Anatomy

At the default 1440×900 window, inside the shell's 16 px padding, with
12 px gaps, in the default layout:

| Region | Size | Holds |
|---|---|---|
| Left rail | 232 px (200 to 360) | Scenes (content height), Sources (the rest) |
| Centre | flexible | Preview stage (all remaining height), mixer dock below it |
| Right rail | 296 px (200 to 360) | Channels, plus at most one drawer below them, and the mixer when it is docked there |
| Mixer | 160 px high (120 to half its column), or its 54 px header when folded | under the preview, or at the foot of the right rail |
| Transport bar | full width, 60 px | output controls, status line, resource readout, chat toggle, layout buttons |

The layout is the user's (ADR-0041, `TASK.md` 11.5):

- **Splitters.** The 12 px gaps beside the rails and above the mixer are
  splitters: drag them, or Tab to one and use the arrows (8 px), Shift
  and an arrow (32 px), Home (the default size). The grip is a 2×32 px
  line, in the outline colour at rest and in the lit outline while
  dragged or focused by keyboard, at least 3:1 either way;
  the pointer shows the resize cursor.
- **The preview keeps the most room.** From 1280 px of room up, the
  rails and their gaps take at most 40 % of the width; under it at most
  512 px, and never so much that the preview is under 480 px. Rails that
  do not fit shrink in proportion, then the right rail, then the left
  one, are left out until the window is wider again; what the user set
  is kept.
- **Layout buttons** at the end of the transport bar: the left rail, the
  right rail, preview only and the Layout menu. Under 1200 px of window
  only preview only and the menu stay; the menu has the rails too.
- **Preview only** (Ctrl+Shift+F, Cmd+Shift+F on macOS) shows the stage
  alone over the transport bar; Esc or the same button brings the layout
  back.
- **The Layout menu** resets the layout, saves it as "Layout N" (8 at
  most; a ninth replaces the oldest), shows a saved one, shows or hides
  each rail and moves the mixer. The mixer's header has the same dock
  button (Dock right, Dock below).
- The layout is saved 400 ms after the last change, so a drag writes
  `workspace.json` once.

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
| Mixer dock, expanded or collapsed (hidden in preview only, and with the right rail when docked there) | Live and recording timers, and the Drop and Disk figures in the readout, while live or recording and the outputs report them (ADR-0162) |
| Transport bar | Source properties in the right dock (designed, not built: there is no source inspector yet) |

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
| Show the preview only, or the whole layout again | Ctrl+Shift+F | Cmd+Shift+F | the preview-only button in the transport bar; Esc leaves it |

Esc closes the Layout menu first, then leaves preview only, then closes
the open drawer.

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

### Scenes and sources

The left rail edits the scene collection through `SceneService`
([ADR-0026](../adr/0026-scene-model-collections-undo-and-persistence.md)).
Every edit is one undoable step; the rail draws the service's snapshot
and keeps no copy of its own.

- **Scenes.** Rows are 32 px tall and 2 px apart, as in the Settings
  rail. The active scene is the selected row: violet fill, streak and
  medium weight. The header holds the count, **Add** (adds "Scene",
  makes it active and opens its name for editing) and **…** (Import
  scenes…, Export scenes…, and Undo and Redo named after the edit, such
  as "Undo hide item").
- **Renaming.** A double click, F2 (Return on macOS) or Rename opens a
  field in place with the whole name selected. It is a button's height,
  34 px, and reaches 1 px into the gaps, so no row moves. Enter or
  moving the focus away keeps the name; Esc restores it. A refused name
  keeps the field open with the reason under it after Enter; after a
  blur the field closes and the panel says the name was not changed.
- **Sources.** The tree of the active scene, front-most first, in 40 px
  rows: the name over a caption giving the kind and what it is set to
  ("Color · 1920×1080", "Display · not chosen", "Nested scene"). Members
  sit under their group behind a chevron, with a 1 px guide down from
  it. Each row has an eye and a lock, both switches with their own
  accessible names. A hidden group dims its members, which keep their own
  flag. Click selects, Ctrl+click (Cmd+click on macOS) toggles,
  Shift+click and Shift+arrows extend; Right and Left expand, collapse or
  move between a group and its members.
- **Adding.** The Sources **Add** menu lists the six source kinds, then
  the scenes that can be nested; a scene that would make a cycle or nest
  too deep stays listed, disabled, with the reason. Its caption says
  nothing is captured or drawn until the compositor is wired.
- **Removing asks first.** Delete or Remove… puts a question under the
  row (under a removed group's last member) naming what goes, the members
  a group takes included. Keep comes first and has the focus; Esc keeps.
- **Menus.** A right click opens the row's menu at the pointer; Shift+F10
  or the Menu key opens it under the row. Menus are opaque, 248 px wide,
  with 28 px entries; a disabled entry stays readable and says why under
  its label ("Already first"). Opened from the keyboard, the first
  available entry is highlighted; opened with the pointer, nothing is
  until hovered. Arrows, Home and End move, Enter or Space runs, Esc or
  Tab closes and gives the focus back.
- **Drag and drop.** Scenes reorder by dragging. Items move by dragging
  onto a row: onto a group or a member moves into the group, onto a root
  row out of it. A group never lands in a group.
- **Focus.** Tab goes through the Scenes buttons, the scene list, the
  Sources Add button and the tree. The list and the tree are one stop
  each, and the arrows move inside them. A 2 px ring 1 px outside shows
  keyboard focus only, as in Settings.
- **Saving.** A saved collection is written 500 ms after the last edit,
  off the UI thread; a failed save shows its reason above the scene list.
  When scenes are kept in memory (the demo switch, or a file that could
  not be used), the Sources panel says "Scenes are kept in memory and
  lost when Open Record closes."

Shortcuts, while the rail has focus and no field, menu or question does:

| Action | Windows | Linux | macOS |
|---|---|---|---|
| Undo | Ctrl+Z | Ctrl+Z | Cmd+Z |
| Redo | Ctrl+Y, Ctrl+Shift+Z | Ctrl+Shift+Z, Ctrl+Y | Cmd+Shift+Z |
| Rename | F2 | F2 | Return |
| Remove (asks first) | Delete | Delete | Delete, Cmd+Delete, forward delete |
| Duplicate | none | Ctrl+U | Cmd+D |
| Context menu | Shift+F10, Menu | Shift+F10, Menu | Shift+F10 |
| Move up or down | Alt+Up, Alt+Down | Alt+Up, Alt+Down | Alt+Up, Alt+Down |
| Cancel (rename, menu, question) | Esc | Esc | Esc |

Group and ungroup have no shortcut; the menus offer them.

### Disabled controls say why

A control without a pipeline behind it stays visible, dimmed, and names
what is missing. The status line between the controls and the readout
says what the recorder has to say (what a recording captures, the file
being or last written, by name only, or why the last start or stop
failed; ADR-0027), or else "Live, recording, replay, screenshots: not
available yet." While the pointer is over a control it says that
control's own reason or shortcut. The same text is the control's
accessible description. There is no tooltip component yet (`TASK.md`
11.3b); visible text comes first.

Record reads "Record", "Starting…", "Stop · m:ss" with a square mark
while a recording runs, or "Stopping…"; it is disabled while starting or
stopping.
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
  move the bar: 36 px for a percentage and 56 px for memory and disk
  space (the widest strings, "100 %" and "1023 MiB", measure 29 and 46
  px in Segoe UI), 32 px for a count of dropped frames, four characters
  at most ("9999", then "10k"; not measured in Segoe UI yet). The
  value starts its slot, next to its own label; right-aligned, a dash sat
  closer to the next label than to its own.
- It keeps four figures at most (ADR-0162): CPU, GPU, RAM and VRAM; while
  the outputs report, Drop (frames the program lost since the outputs
  started) and Disk (free space where the recording is written) take the
  places of VRAM and GPU, and Enc (the encoder's load, when a port gives
  it) comes before GPU where a place is left. Under 1200 px of window it
  keeps CPU and RAM.
- A figure that is high is in full text over a 2 px amber line; very
  high, in error text over a red line. CPU and GPU follow how busy the
  whole computer is (85 % and 95 %), RAM the share of its memory in use
  (90 % and 95 %), Enc its load (85 % and 95 %), Drop whether it rose
  since the last second (more than 1 % of that second's frames is very
  high), Disk the recorder's low and stop levels. Each figure explains
  itself in a tooltip; a figure left out that is high is marked by a dot
  on the readout's top right corner, whose tooltip names it with its
  figure ("Also high: GPU 100 %.").
- In the performance panel, the Output section carries a "Not available
  yet" pill until the stream and recording pipeline reports figures.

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
The scenes rail, the stage and the layout buttons are cached views: a
preview frame redraws the stage and the views above it, never the
scenes rail or the layout buttons (ADR-0041).

### Debug demo switch

Debug builds read `OPENRECORD_UI_DEMO`, a comma list: `channels` (or
`1`) seeds four sample channels into an empty repository, `chat` or
`performance` opens that drawer, `mixer-collapsed` collapses the mixer.
`scenes` seeds four sample scenes into an empty in-memory collection
(a group holding a locked item, a hidden item, a nested scene, a long
name). `scene-rename`, `scene-remove`, `scene-menu` and `scene-more`
open that state on the active scene; `source-add`, `source-menu`,
`source-remove` and `source-rename` open it on the active scene's
front-most item. Release builds do not contain it, and while it is set
the desktop app keeps destinations and scenes in memory, so the user's
files are never touched.

## Settings

Added on 2026-12-12 with the Settings pages (`TASK.md` 11.7). Sizes,
colours and contrast ratios below were then measured on screen the same
day: PrintWindow captures of a debug build on Windows 11 at 100 % scale,
in a 1440 × 900 window, read pixel by pixel. Translucent glass was
captured over black, so colours over glass are the opaque fallback's or
close to it; Light Glass was captured opaque only. Behaviour that no
capture exercised is marked as following from the code; the last item
lists it. Other scales, macOS and Linux are not checked.

- **Rail and page.** A 208 px glass rail of 32 px category rows, 2 px
  apart, on the left, 16 px from the page; the selected row is filled
  with `Palette::selected` and carries a 2 px vertical violet streak, the
  active tab's underline turned upright. The page column is at most
  720 px wide, scrolls on its own, and starts with a 20 px semibold title
  and a one-line summary in muted text. The scroller reaches 3 px past
  the column on every side and pads it back, so a focus ring at its edge
  is never cut; while scrolling, its clip edge sits 3 px above the
  rail's top.
- **Selection.** `Palette::selected` is violet 600 at 22 % in both
  themes, as in Production's scene list: raised white glass vanished on
  the white Light Glass panel (#FEFDFF on #FFFFFF). Text on it is `text`
  or `text_muted`, and a selected row's caption turns muted (6.3:1
  light, 5.7:1 dark, measured); faint text keeps 4.5:1 on it too since
  its tokens changed (`tokens::contrast`).
- **Fields.** A caption label (11 px, medium, muted), the control, then
  one line of help in faint text, which an error replaces in the error
  colour so the field keeps its height. Text fields are sunken wells as
  high as a button (34 px) with a steady 2 px violet caret. Any focus
  lights the glow and leaves the border its colour; when the keyboard
  moved focus there, the field also draws the shared focus ring, like
  the other controls. An invalid field keeps its error-coloured border,
  focused or not.
- **Error colour.** `Palette::error_text`: `#FECACA` (red 200) on Dark
  Glass and `#7F1D1D` (red 900) on Light Glass since 2026-12-13, the
  lightest and darkest reds that keep 4.5:1 over any backdrop in the
  contrast sweep (5.35 and 5.46 at worst, computed). The earlier
  `#F87171` and `#B91C1C`, measured here at 5.4:1 and 6.5:1 over black
  and white, fell under it over some backdrops. Red stays a functional
  signal.
- **Stream keys.** Key fields show one bullet per character (captured)
  until the user presses Show inside the field. By the code, they hide
  again as soon as focus leaves the field (including when the window or
  the tab is left, as GPUI 0.3 reports it), and never copy or cut: GPUI
  0.3 cannot mark clipboard content as excluded from the Windows
  clipboard history, so secrets are not put on the clipboard at all.
- **Destinations.** 56 px rows with a 32 px platform badge, the channel,
  one caption line (platform, protocol, server, cut with an ellipsis), an
  on/off switch, Edit and Remove. Removing asks inline, under the row,
  with Keep first, on the selection fill. Adding is two steps: a grid of
  226 × 72 px platform tiles (40 px badge, 8 px gaps, three filling the
  widest page's panel edge to edge) with a search field and a category
  filter, then a form at most 560 px wide, whose header is as wide as the
  form so "Back to platforms" lines up with the panel's right edge.
  Platforms that only offer sign-in are dimmed; the custom server is
  always the last tile.
- **No pretend controls.** Accounts lists the platforms that offer
  sign-in with a disabled Connect button and the reason written under
  it, "OAuth sign-in is not available yet"; the categories that have no
  settings yet say what is true of this build and what will come, with
  no control that would do nothing.
- **Keyboard.** Tab moves between the controls of the tab; the protocol
  choice, the category filter and the blur material are segmented
  controls, one Tab stop each, moved with the arrow keys like a radio
  group (captured before the redesign), and since 2026-12-13 with Home
  and End too (headless tests). By the code: the rail
  moves with Up, Down, Home and End, Shift+Tab moves back, Escape leaves
  the picker, the form or a removal question, and buttons, switches,
  tiles and rows take Enter and Space (GPUI 0.3 turns them into a click
  on a focused element).
- **Focus ring.** When the keyboard moved focus, the control gets a 2 px
  ring in `Palette::focus_ring`, 1 px outside its border and concentric
  with its corners: violet 300 on Dark Glass and violet 700 on Light
  Glass since 2026-12-13, 4.19:1 and 3.87:1 at worst over any backdrop
  in the contrast sweep (computed; it was violet 400 and 600, measured
  at 6.0:1 and 4.5:1 on the window over black). A
  violet border alone was not enough: on the primary button the focused
  border moved from #936AF1 to #A78BFA, 1.4:1. The ring is an element
  drawn over the control, not a spread shadow, which showed through the
  translucent rail. Mouse focus draws no ring, as with `:focus-visible`.
- **Not exercised on screen.** Enter, Space, Escape, Shift+Tab and the
  rail's arrow keys;
  hiding a revealed key when focus leaves; the protocol and category
  rings in Light Glass; Light Glass with translucency on; hover states;
  input methods; screen readers.

## Accessibility

- Text over glass must keep WCAG AA contrast. Panels that hold text keep
  a minimum density whatever the opacity setting, or the theme raises it
  automatically.
- The system "transparency effects off" (Windows) and "reduce
  transparency" (macOS) settings switch to the opaque fallback.
- High-contrast mode uses opaque surfaces only. When the system's high
  contrast is on (read on Windows; macOS and Linux not read yet), the
  palette switches to the high-contrast variant of the theme: opaque
  window, panels and menus whatever the opacity and blur, no lights,
  sheen or glow, text at 7:1 or more and outlines and the focus ring at
  4.5:1 or more on every surface (`tokens::contrast`, ADR-0157). It is
  never saved. Not checked in a real window or with a real contrast
  theme.
- With the transparency effects of Windows turned off, the window opens
  with an opaque backdrop and draws the opaque fallback, whatever the
  opacity and blur, until they are turned on again (ADR-0157). It is
  never saved. Not checked in a real window; macOS is not read yet.
- Text on the bare window (the title bar, the pages of Settings, the
  Marketplace) and the splitters' grips sit on a plate of the window's
  own colour where the tint lets more than 24 % (Light Glass: 20.5 %) of
  the backdrop through. At the default settings (23.7 %) the plate is
  clear in Dark Glass and 14 % in Light Glass; on a clear window it
  reaches 76 % and 80 %, so that text keeps 4.5:1 and the grips 3:1 at any
  opacity and blur (`tokens::contrast`).

## Mockups

Mockups of both themes and of the Display settings were generated with
Higgsfield (GPT Image 2.6) on 2026-12-12. They are illustrations of the
intended look, not screenshots of the product, and must be labeled as
mockups wherever they appear (`TASK.md` 1.2).
