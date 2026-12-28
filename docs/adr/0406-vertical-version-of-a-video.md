# ADR-0406: A vertical version of a video

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 18.4c; ADR-0405 (edits that encode pictures again),
  ADR-0354 (the Library tab), ADR-0389 (the kinds of files), ADR-0392 (clips
  of the Mobile canvas).
- **Code:** `RemuxService::tall` in
  `crates/application/src/services/remux/edit.rs`; `TallFrame` in
  `crates/application/src/ports/remux/edit.rs`;
  `crates/ui/src/views/library/framing.rs`, `tall.rs`.

## Context

Short videos are watched on phones, held upright. A clip of the PC canvas is
16:9; what matters in it may be anywhere across the picture. The Mobile canvas
has clips of its own (ADR-0392), but only when it ran at that moment.

## Decision

1. **The user frames it.** Vertical version lays a 9:16 frame over the picture
   of the player, as high as the picture. It moves from the left edge to the
   right one: with a drag, a press, the arrows, Page Up and Page Down, Home and
   End. It is a slider for a screen reader. What it leaves out is darkened. The
   video can be played meanwhile, to see what passes in the frame.
2. **The picture is cut, not scaled.** A 1080p video gives 606 × 1080, its
   sides even. Enlarging would add no detail, and sites do it themselves.
3. **One frame for the whole video.** Its place is kept in thousandths of the
   way, so the screen's size changes nothing.
4. **It holds the part chosen** with Start here and End here, to the exact
   frame, or the whole video.
5. **Every picture is encoded again** by the program's encoder at the constant
   quality of a recording, one picture at a time: the length of the video does
   not change the memory used. The sound is copied. The new file has its own
   description of the video, so the configuration need not match.
6. **A new file**, `<name>.vertical.mp4` (`.mov` for a MOV), written as in
   ADR-0405. The library lists it with the kind and the game of the first.
7. **Refused in words:** a video that is not wider than the frame, one that
   shows no picture, and a system that has no reader of video files.

## Alternatives considered

- **The whole picture between blurred bands:** nothing is lost, but the picture
  is small. It can be a choice later.
- **Follow the action by itself:** needs to know what matters in the picture.
- **Always 1080 × 1920:** four times the pixels of the same picture.

## Consequences

- An HDR video gives an SDR version: its pictures are read so.
- On Linux and macOS the button is disabled and says so, until they have a
  reader of video files.
- While it is written, the library says Saving and offers Cancel, without how
  far it is.

## Compliance and license notes

No dependency.
