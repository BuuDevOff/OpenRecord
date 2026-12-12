# Real screenshots of the Glass UI shell

These are **real screenshots** of `openrecord-desktop` (debug build) running
on Windows 11 Pro 10.0.26300, NVIDIA RTX 3090 Ti, 100 % display scale,
window 1440×900 logical, taken on 2026-12-12. The window-only captures come
from commit `8e6f5d9`; the backdrop captures from `8e6f5d9` (first three)
and `c4fb6ba` (the rest, after the Mica fix). They are not mockups: the
Higgsfield mockups were only references for the visual direction.

Nothing here shows Linux or macOS. Those platforms have not been run.

**These images predate the graphite palette, the blur slider and the
redesigned glass controls of 2026-12-12** (commits `41d993f`, `f2bae4d`
and the controls commit after them). They show the earlier near-black
violet palette and the previous blur levels and controls. New captures
are pending.

## Window content only

Captured with `PrintWindow` (`PW_RENDERFULLCONTENT`), which renders only
the app's own window. Translucent areas are flattened onto black, so these
images do **not** show the see-through effect.

| File | What it shows |
| --- | --- |
| `production-dark-glass.png` | Production tab, default settings (Dark Glass, opacity 70 %, Frosted, glow 45 %). Canvases, lists, chat and mixer are placeholders or labeled sample data; transport buttons are disabled. |
| `display-dark-glass.png` | Display tab with the default settings. |
| `settings.png` | Settings tab: category list, not implemented. |
| `marketplace.png` | Marketplace tab: not implemented. |

## Translucency over a known backdrop

To check the see-through effect without capturing anything else on the
desktop, a borderless test window with coloured stripes and the words
"TEST BACKDROP" was placed behind the app, and only the app's rectangle
was captured from the screen. Settings were changed at runtime from the
Display tab.

| File | Settings | Window backdrop | What it shows |
| --- | --- | --- | --- |
| `backdrop-frosted.jpg` | Dark, 50 %, Frosted, glow 100 % | `Blurred` (acrylic) | The stripes behind are blurred; text behind is unreadable. |
| `backdrop-none.png` | Dark, 50 %, None, glow 100 % | `Transparent` | The stripes and text behind show through, crisp. Over busy content this hurts readability. |
| `backdrop-opaque.png` | Dark, opaque mode on | `Opaque` | Nothing shows through. |
| `backdrop-mica-inactive.png` | Dark, 70 %, Mica, glow 45 % | `MicaBackdrop` | The windows behind no longer show. Under the 70 % tint, the window sits on a neutral layer of about RGB (34, 33, 33): Windows' dark fallback for Mica on an unfocused window (#202020), distinct from Opaque (RGB 11, 6, 20 at the same spot). The active Mica wallpaper tint was not observed. |
| `backdrop-dark-production-frosted.jpg` | Dark, 20 %, Frosted, glow 20 % | `Blurred` | Production tab, strongly see-through. |
| `backdrop-light-production-frosted.jpg` | Light, 20 %, Frosted, glow 20 % | `Blurred` | Production tab in Light Glass. |
| `backdrop-light-display-frosted.jpg` | Light, 20 %, Frosted, glow 20 % | `Blurred` | Display tab in Light Glass. |
| `backdrop-light-opaque.png` | Light, opaque mode on | `Opaque` | Solid white surfaces. |

The 20 % opacity and glow values in the last four were already set in the
window when they were captured; the test script did not set them.

At low opacity, text drawn directly on the window tint (header, tab
labels, page headings and descriptions) loses contrast over bright
content, for example the Marketplace tab label over the yellow stripe.
Panels keep a minimum density, the bare tint does not. Contrast was not
measured.

Input was sent as window messages to the app's own window (no other
application was driven), because desktop control was not available in
this session.
