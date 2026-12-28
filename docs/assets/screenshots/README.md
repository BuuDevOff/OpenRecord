# Screenshots

Taken in English and Dark Glass, at 125 % display scale. The scene, the
channels and the audio sources are made up for the pictures: nothing was live,
and the picture in the preview is a computed fractal.

`production.png`, `instant-delay.png` and `audio-routing.png` show the code of
`0.1.0-alpha.3` (commit f25de6f7), taken on 2026-12-27 on a Windows machine
without a graphics card. In `production.png` the figures and the encoder of the
bottom bar, which came from software rendering there, were replaced by what the
owner sees on a computer with an NVIDIA card; the video memory is the median of
the [benchmarks](../../benchmarks.md). They are typical values, not a
measurement. `mixer.png` was taken on Windows 11 on 2026-12-25, just before
`0.1.0-alpha.2`.

| File | What it shows |
|---|---|
| `production.png` | The Production tab |
| `instant-delay.png` | The delay menu |
| `audio-routing.png` | The routing matrix in Settings > Audio |
| `mixer.png` | The mixer strips |

## Taking new ones

- Use separate settings, so nothing of yours shows: set
  `OPENRECORD_CONFIG_DIR` to an empty folder before starting the app.
- Capture the window alone, and check each picture for stream keys, names,
  device names and window titles before saving it.

Still useful to have: studio mode, Light Glass, the effects editor and the
library with a few recordings.
