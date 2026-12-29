# Screenshots

Taken in English and Dark Glass, at 125 % display scale. The scene, the
channels and the audio sources are made up for the pictures: nothing was live,
and the picture in the preview is a computed fractal.

`production.png`, `studio-mode.png` and `mixer.png` show
the code of `0.9.0-alpha.4`, taken on 2026-12-28 on a Windows machine without a
graphics card (GitHub's). The figures and the encoder of the bottom bar, which
came from software rendering there, were replaced by what the owner sees on a
computer with an NVIDIA card; the video memory is the median of the
[benchmarks](../../benchmarks.md). They are typical values, not a measurement.
`audio-routing.png` was taken the same way on 2026-12-27, for `0.1.0-alpha.3`:
that page has not changed since.
`instant-delay.png` was taken the same way on 2026-12-29, from `main` after
`0.9.0-alpha.4`: no published version has that panel yet.

| File | What it shows |
|---|---|
| `production.png` | The Production tab |
| `studio-mode.png` | Studio mode, with the Preview and the Program |
| `instant-delay.png` | The Instant Delay panel |
| `audio-routing.png` | The routing matrix in Settings > Audio |
| `mixer.png` | The mixer strips |

## Taking new ones

- Use separate settings, so nothing of yours shows: set
  `OPENRECORD_CONFIG_DIR` to an empty folder before starting the app.
- Capture the window alone, and check each picture for stream keys, names,
  device names and window titles before saving it.

Still useful to have: Light Glass, the effects editor and the
library with a few recordings.
