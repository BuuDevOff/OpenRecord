# Section 5, scenes, sources and multi-canvas: where it stands

Read at `bcc56c22` on `main`, 2026-12-23. The rows say what the app does, the
decision record or the commit behind it, and what is left. They rest on
the notes of `TASK.md` section 5 and on the commits; no test was run again
for this page. Open boxes and what they wait for are in
[`release-review.md`](release-review.md), what only the owner can do in
[`../owner-checks.md`](../owner-checks.md).

The item by item audit that stood here until 2026-12-22, with its test
counts, stays in Git: `git show 4fd3d107:docs/progress/scenes-status.md`.

Every kind of source of the section is in the app, and so are studio
mode, its transitions and canvases of their own with or without NVENC.
The boxes left wait for a look on screen, a device or a hardware encoder.

## Scenes and sources

| Item | State | Evidence | Left |
|---|---|---|---|
| 5.1 Collections, nested scenes, groups, undo, import and export | in the app; items and filters are copied between scenes, a scene can be shown from the keyboard, an import names the files it lacks | ADR-0026, ADR-0129, `e51bbd31`, `bcc56c22`, `49c486c1`, `6d8ecbae` | a look on screen |
| Display, window, image, colour, text | in the previews and every output; photos follow their EXIF rotation and right-to-left text its order | ADR-0028, ADR-0139, `796191e1`, `e1c963d8` | nothing on Windows |
| Camera, capture card, game | see [`capture-status.md`](capture-status.md) | ADR-0271, `bc89bfa4` | a real device, a real game |
| Slideshow, video file, playlist | drawn on the program's clock; the sound of videos is heard, recorded and streamed, in time with files whose tracks start apart | ADR-0165, ADR-0193, ADR-0333, `7f25a64a`, `b757f0d5`, `f568252a`, `3bb65c54` | a real playback device |
| Audio file | the formats Windows decodes; the item's menu says why a file is not heard | ADR-0333, `4bfa973e`, `0bd87a4d` | a real playback device |
| Chat and alert widgets | on every canvas, animated, with a place of their own on tall canvases; long messages wrap, and what a moderator removes leaves the alerts | ADR-0305, ADR-0331, `988cb389`, `5ccca7f9`, `049a9084`, `8708dae9`, `e4e38d4b` | a look on screen |
| Network source | a video read over http or https, without its sound | ADR-0304, `40a2c7a4` | a server that is not on this computer |
| Plugin source | pictures or text a plugin sends | ADR-0306, `80b2da44` | a plugin written by someone else |
| 5.3 Browser source | the system's WebView2 in a process of its own, with one switch that turns every page off | ADR-0313, `952363d4`, `526d912f`, `b359141f`, `806fe9b1` | WebView2 itself: the ignored test `browser_source` has never been run |
| A source edited on air | stays on air until its new picture is ready | ADR-0295, `98312bd6`, `aa2f6792` | nothing on Windows |

## Arranging

| Item | State | Evidence | Left |
|---|---|---|---|
| 5.4 Inspector, filters, snapping, guides, transform editor | in the app; items can be mirrored, made transparent and scaled with a filter of their own | ADR-0272, ADR-0284, ADR-0293, `ac5e72cf` | a look on screen |

## Canvases and studio mode

| Item | State | Evidence | Left |
|---|---|---|---|
| 5.5 PC, mobile, dual and custom canvases | each canvas has its pipeline, its encoder and its colour, with or without NVENC, and draws the whole stage at any size | ADR-0276, ADR-0321, `6b548722`, `d26accf0`, `bfb8160f` | two canvases on a hardware encoder |
| 5.6 One capture for every canvas | one set of scene inputs serves them all | ADR-0194, ADR-0332, `7150b1ca` | a real display and a real camera shared |
| 5.7 Preview switches, projectors | each preview can be turned off; the Preview, the Program or a scene fullscreen on a display | ADR-0291, ADR-0334, `766625d3`, `d33f9ad1` | a look on two displays |
| 5.7a Studio mode | a Preview and a Program for each canvas, the Mobile one in the stage | ADR-0291, `99d7637b`, `87d1033e`, `205b84e9` | a look on screen |
| 5.7b Transitions | cut, fade, wipe with its direction and a stinger from a folder, per canvas, in the outputs and the virtual camera | ADR-0260, ADR-0291, `c052a430`, `f2b1af2e` | their time on an idle graphics card, a look in a recording |
| 5.8 Canvases side by side | pipelines side by side are tested with rav1e and Microsoft's encoder; a canvas nothing reads stays idle | `6b548722`, `61ed6cf6`, `ccbd1d7f` | two hardware sessions |

## Never run

- A web page drawn by WebView2.
- A real camera, capture card, game or playback device.
- Two canvases on hardware encoders at once.
- Nothing of this section was looked at in a window since the first
  rounds of the scenes rail and the PC canvas.
