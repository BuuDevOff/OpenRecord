# ADR-0372: Previews as fast as their canvas and their display

- **Status:** Proposed
- **Date:** 2026-12-27
- **Authors:** BuuDevOff
- **Related:** ADR-0028 and ADR-0030 (the program preview), ADR-0034 (what
  can be seen), ADR-0106 (load protection), ADR-0194 (shared captures),
  ADR-0276 (canvases on their own pipelines), ADR-0321 (software
  encoding), ADR-0355 (one graphics device for the previews), ADR-0358
  (sleeping until the GPU has finished).
- **Code:** `crates/application/src/services/program_preview.rs` and its
  `rate.rs`, `services/scene_sources/inputs.rs`, `ports/exposure.rs`,
  `crates/platform/src/exposure/windows/refresh.rs`,
  `crates/compositor/src/preview_throttle.rs`,
  `crates/gpu/src/d3d11/done.rs`, `apps/desktop/src/preview/rate.rs`,
  `crates/ui/src/views/projector.rs`.
- **Tests:** `program_preview/tests/rate.rs`, `preview/rate_tests.rs`, the
  unit tests of the throttle, the exposure port and `refresh.rs`, the
  stage's, the Program view's and the projector's.
- **Supersedes / superseded by:** none; it replaces the fixed 30 pictures
  a second of ADR-0028.

## Context

Every preview drew 30 pictures a second and asked its captures for as
many, whatever the canvas was recorded at. A projector looked for a new
picture 60 times a second. The owner's rule: no fixed number limits a
preview. It shows what the encoder is given, and no more than the display
its window is on can show.

## Decision

1. A preview draws at the lower of two rates: that of its canvas's encoder
   and that of the display its own window is on.
2. **The canvas.** The rate is the frame rate of the canvas in Settings >
   Video, which the program is composed, paced and encoded at. The
   software AV1 encoder takes fewer pictures than a fast canvas has
   (ADR-0321): once the program has chosen it, its lower rate counts. The
   choice is read, never waited for nor started. A stream with an encode
   of its own may be slower still and does not count: the canvas is
   recorded at its own rate all the same.
3. **The display.** It is the one that holds most of the window the
   preview is in, as `MonitorFromWindow` says of that window: a projector
   has the limit of its display, not the main window's. The pointer, the
   focus and the primary display play no part. The rate is the exact one
   of the mode (60000/1001).
4. The rate comes through the exposure port, which already follows each
   window from Windows' own events. A window that moves is looked up again
   at the check its move causes, a changed mode or an unplugged display
   after `WM_DISPLAYCHANGE`. Nothing is asked for a window nobody sees.
5. A rate that cannot be known (Linux and macOS today, a window on no
   display) limits nothing: the canvas's counts alone.
6. A canvas up to 2 % faster than the display counts as equal: 60 on
   59.94, which Windows may also call 59.
7. A running preview reads both rates every 100 ms and follows a change
   without a restart. Captures of displays and windows are opened again
   at the new rate, their last picture shown meanwhile.
8. Captures run at the rate of the fastest canvas on, limited by the same
   display, so that the previews of one window share a capture whatever
   their own rates.
9. Load protection counts in frames of the preview's real rate. Lost
   frames cost it half or three quarters of that rate. Drawing that takes
   too long may space it as far as 133 ms, as it could at 30 a second, and
   it comes back to the full rate by itself.
10. The end of each wait is slept, not waited for on a channel: Windows may
    end the latter 15.6 ms late, longer than a frame at 120 a second.
11. A preview sleeps on the event of ADR-0358 until the GPU has finished,
    but only as long as that event can be trusted. When a wait of 50 ms
    ends without it and the picture was ready, that preview looks every
    200 µs from then on.
12. Pictures that show no canvas keep their rate: the display picker's
    still picture. The delay's fillers already ran at their encoder's.

Recording and streaming read none of this.

## Options considered

- **The display alone.** A canvas recorded at 30 would look smoother in
  the preview than in its file.
- **The highest or lowest rate of all displays.** Too much work for a
  window on the slow one, or a slow preview on the fast one.
- **A port of its own for the refresh rate.** It would follow the same
  windows with the same events a second time.
- **Captures always at the fastest canvas's rate.** One session even for
  windows on two displays, but a 240 canvas would be captured 240 times a
  second for a display of 60.

## Consequences

Measured on 2026-12-27 on a GeForce RTX 3090 Ti with driver 621.40, in
use by other programs (23 % busy, another Open Record open), with
`on_the_card_at_each_rate`: 10 s at each rate, three previews of a
3440×1440 picture drawn one after the other. The time is that of the
three together.

| Rate asked | Reached | A picture | Slowest | Reached before point 11 | A picture before |
| ---------- | ------- | --------- | ------- | ----------------------- | ---------------- |
| 30         | 30.1    | 6.11 ms   | 167 ms  | 6.4                     | 156 ms           |
| 60         | 60.1    | 5.64 ms   | 162 ms  | 6.4                     | 156 ms           |
| 120        | 120.0   | 5.24 ms   | 164 ms  | 6.4                     | 156 ms           |
| 144        | 144.0   | 5.07 ms   | 162 ms  | 6.4                     | 156 ms           |
| 240        | 201.1   | 4.97 ms   | 165 ms  | not measured            | not measured     |

- Without point 11 no rate above 6 was reached here, 30 included: the
  event came late or not at all, though the GPU had finished in about
  0.3 ms. ADR-0355 had measured 2.4 ms a picture before the event existed.
- The slowest picture is about three waits of 50 ms, one for each preview
  that learns not to trust the event. Why the event fails is not known.
- At 240, three previews in a row take longer than the 4.2 ms there are.
  In the app each has its own thread; that was not measured.
- The service itself, with a renderer that draws nothing, asked for 30.0,
  60.0, 120.0, 144.0 and 240.3 pictures a second (`the_rate_reached`).
- The processor's share was not measured.

- Previews cost more than at 30 a second, in proportion to the rate. A
  hidden or switched-off preview costs what it did: nothing is drawn or
  captured.
- With the same source in windows on displays of different rates, and a
  canvas faster than the slower one, the source is captured once for each.
- Each preview feeds one view. Two views never share one, so none has to
  serve two displays; the panels with windows of their own hold no canvas.
- A canvas takes at most 240 pictures a second, so 244 cannot be set.

## Not done

- Not looked at on screen, nor with a window moved between two real
  displays or a real change of mode.
- Windows documents `WM_DISPLAYCHANGE` for a change of resolution only. A
  rate is therefore read again, at the next window event, once it is 2 s
  old.
- A stopped preview closes its captures but keeps its renderer: its
  targets, its three read-back textures and its last uploads stay in
  graphics memory until the app closes, or the projector does. Starting
  again is quick for it. Letting them go is left for later.
