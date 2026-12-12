# Real screenshots of the Glass UI shell

These are **real screenshots** of `openrecord-desktop` (debug build) running
on Windows 11 Pro 10.0.26300, NVIDIA RTX 3090 Ti, 100 % display scale,
window 1440×900 logical. Taken on 2026-12-12 at commit `8e6f5d9` (UI shell),
and `c4fb6ba` (Mica fix) for `backdrop-mica-inactive.png`. They are not
mockups: the Higgsfield mockups were only references for the visual
direction.

Nothing here shows Linux or macOS. Those platforms have not been run.

## Window content only

Captured with `PrintWindow` (`PW_RENDERFULLCONTENT`), which renders only
the app's own window. Translucent areas are flattened onto black, so these
images do **not** show the see-through effect: the Light Glass window at
50 % opacity looks grey here, where on screen the desktop shows through.

| File | What it shows |
| --- | --- |
| `production-dark-glass.png` | Production tab, default settings (Dark Glass, opacity 70 %, Frosted, glow 45 %). Canvases, lists, chat and mixer are placeholders or labeled sample data; transport buttons are disabled. |
| `display-dark-glass.png` | Display tab with the default settings. |
| `display-light-glass.png` | Display tab after clicking Light Glass, dragging opacity to 40 %, pressing Right twice (50 %) and dragging glow to 100 %, all applied live. |
| `settings.png` | Settings tab: category list, not implemented. |
| `marketplace.png` | Marketplace tab: not implemented. |

## Translucency over a known backdrop

To check the see-through effect without capturing anything else on the
desktop, a borderless test window with coloured stripes and the words
"TEST BACKDROP" was placed behind the app, and only the app's rectangle
was captured from the screen. Dark Glass, opacity 50 %, glow 100 %, the
blur level changed at runtime from the Display tab.

| File | Blur setting | Window backdrop | What it shows |
| --- | --- | --- | --- |
| `backdrop-frosted.jpg` | Frosted | `Blurred` (acrylic) | The stripes behind are blurred; text behind is unreadable. |
| `backdrop-none.png` | None | `Transparent` | The stripes and text behind show through, crisp. Over busy content this hurts readability. |
| `backdrop-opaque.png` | Opaque mode on | `Opaque` | Nothing shows through. |
| `backdrop-mica-inactive.png` | Mica | `MicaBackdrop` | The windows behind no longer show. The window was not focused, and Windows draws Mica as a solid colour on inactive windows, so the wallpaper tint itself was not seen. |

Input was sent as window messages to the app's own window (no other
application was driven), because desktop control was not available in
this session.
