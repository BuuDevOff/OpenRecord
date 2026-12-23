# Section 4, capture and GPU pipeline: where it stands

Read at `bcc56c22` on `main`, 2026-12-23. The rows say what the app does, the
decision record or the commit behind it, and what is left. They rest on
the notes of `TASK.md` section 4 and on the commits; no test was run again
for this page. Open boxes and what they wait for are in
[`release-review.md`](release-review.md), what only the owner can do in
[`../owner-checks.md`](../owner-checks.md).

The item by item audit that stood here until 2026-12-22, with its test
counts, stays in Git: `git show 4fd3d107:docs/progress/capture-status.md`.

On Windows the section is written and in the app. Two boxes stay open and
wait for the owner's machine: a real game, and protected content. Linux
and macOS are under "After V1".

## Capture

| Item | State | Evidence | Left |
|---|---|---|---|
| 4.1a, 4.1b, 4.1d Displays and windows | Windows.Graphics.Capture, or Desktop Duplication where it is missing, with the pointer in both | ADR-0008, ADR-0076, ADR-0077, ADR-0140, `e22c8677` | nothing on Windows |
| 4.1e, 4.1f Choosing a window | listed by title in the source's menu, found again after a restart | ADR-0140, `60cf9c30`, `6529c0fd` | nothing on Windows |
| 4.1c Game capture | follows the full-screen game in front through the same consent as a window; nothing is injected | `bc89bfa4` | a real game, and what an anti-cheat answers |
| Displays and windows on NVENC and in the virtual camera | they were missing from Record, Go Live and the camera while the preview drew them; repaired | `6c3a8b7b`, tested on WARP | the same on NVENC |
| 4.5 Resize, regions, loss | a lost source says so and opens again with Reconnect; after a graphics reset it opens by itself, six tries at most | ADR-0107, ADR-0196, `bcac80b9`, `813b4a42` | nothing on Windows |
| Is capture offered at all | the question could crash the program; it is asked on one thread that stays | `d642f822`: 14 crashes in 50 runs before, none in 50 after | nothing on Windows |
| Protected content | a refused permission opens nothing; a protected picture is captured black; a window this version of Windows refuses to capture says so | `4d4d2c82`, `0fce997f` | a window with a display affinity, a DRM video |

## Cameras and capture cards

| Item | State | Evidence | Left |
|---|---|---|---|
| 4.4 Devices, formats, unplug and replug | one session per device and mode, shared by the previews, Record, Go Live and the virtual camera | ADR-0108, ADR-0271 | a real device |
| Two views, two formats | the format on air wins and the other view says so; in one scene the source added first has its format, and a format the device refuses no longer takes the picture away | ADR-0296, `1b4334c9`, `39212708`, `fca555ef`, `88b4a49c` | a real device |
| A device that stops sending | opened again instead of staying black, also after another format had it; its formats are read again once plugged back | `69dfa053`, `82f20d2f`, `612b77ae` | a real device |

## GPU

| Item | State | Evidence | Left |
|---|---|---|---|
| 4.6 Shared textures | one Direct3D 11 device from capture to NVENC; copies and uploads counted; a picture is uploaded when it changes only | ADR-0017, ADR-0018, ADR-0128, `da28541d` | nothing on Windows |
| 4.7 Compositor | transforms, mirror, crop, scale filters, rotation, opacity, blend modes, masks, chroma key and colour, the same in the previews and the outputs | ADR-0103, ADR-0127, ADR-0163, ADR-0284, ADR-0293 | nothing on Windows |
| 4.8 HDR | PQ and HLG displays, files and capture card modes are brought down to SDR; the program itself is SDR | ADR-0303, `60f14322`, `0a6f86af`, `a6bbfb48` | an HDR display; an HDR program is not written |
| Pacing and lost frames | counted by stage and shown in the Performance panel | ADR-0050, ADR-0088, ADR-0240, ADR-0267 | nothing on Windows |
| Which card | the first that encodes, or the one chosen in Settings > Advanced | ADR-0330, ADR-0345, `4210caa1` | a computer with two cards |
| Graphics driver reset | the preview, its captures, Record and Go Live get a new device | ADR-0106, `813b4a42`, `22e08fcf` | a real reset |

## Never run

- A real game, camera, capture card or HDR display.
- The repair of displays and windows on NVENC (`6c3a8b7b`): the tests ran
  on WARP.
- Linux and macOS captures.
