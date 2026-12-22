# Screenshots of the README and the user guide

The pictures are taken by the owner, on their own machine: nobody else has
opened the app's window. About 20 minutes for all of them. Then replace
the note under "Screenshots" in the main [README](../../../README.md) with
the block at the end of this page.

## Before the first one

- Build the commit to show: `cargo run -p openrecord-desktop --release`.
  Write its short hash in the captions.
- Use settings of their own, so no destination, name or scene of yours
  shows: in PowerShell, `$env:OPENRECORD_CONFIG_DIR = "$env:TEMP\openrecord-shots"`
  before starting it.
- Language English, theme Dark Glass unless the table says otherwise, a
  plain wallpaper, the window at 1600 × 900 and Windows' scale at 100 %.
- Capture the window alone with Alt+Print Screen, paste it in Paint and
  save it as PNG under the name in the table, in this folder.
- **Look at each one before saving it:** no stream key, no real name, no
  other window behind the glass, no private title in a window list.

## The eight pictures

| File | What it shows | How to get there |
|---|---|---|
| `production.png` | Production with a scene that has a display, a text and an image, the mixer moving | Add the display showing any picture you may publish, a text `Open Record`, `docs/assets/logo.png`; play some music |
| `production-light.png` | The same scene in Light Glass | Settings > Appearance |
| `studio-mode.png` | Studio mode: Preview and Program side by side, with different scenes | Ctrl+Shift+S, then click a second scene |
| `mobile-canvas.png` | The PC and Mobile canvases of one scene | Settings > Video, the standard set of canvases, then Production |
| `audio-routing.png` | The routing matrix, with two buses and three tracks | Settings > Audio, Advanced |
| `effects.png` | The effects editor of an input, with an equaliser and a compressor | The effects button of a mixer strip |
| `go-live.png` | Settings > Destinations with three platforms and no key showing | Add Twitch, YouTube and a custom server with invented names and no key |
| `library.png` | The library with three short recordings of the logo | Record three times, then Ctrl+Shift+L |

One more for the user guide's page on recovery, only if it is easy:
`recovery.png`, the report at start after a recording was cut. Record for a
minute, end `openrecord.exe` in Task Manager, start it again.

## The block for the README

```markdown
Taken on Windows 11 at commit `<hash>`.

![Production: a scene with a display, a text and an image, and the mixer](docs/assets/screenshots/production.png)

| | |
|---|---|
| ![Studio mode: the Preview and the Program](docs/assets/screenshots/studio-mode.png) | ![The PC and Mobile canvases](docs/assets/screenshots/mobile-canvas.png) |
| ![The routing matrix](docs/assets/screenshots/audio-routing.png) | ![The effects of an input](docs/assets/screenshots/effects.png) |
| ![Three destinations in Settings](docs/assets/screenshots/go-live.png) | ![The library of recordings](docs/assets/screenshots/library.png) |
| ![Light Glass](docs/assets/screenshots/production-light.png) | |
```
