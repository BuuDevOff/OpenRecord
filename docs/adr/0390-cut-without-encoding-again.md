# ADR-0390: Cut a video without encoding it again

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 18.4b; ADR-0070 (classic MP4), ADR-0122 and ADR-0177
  (the remuxes), ADR-0261 (free space while a file is written), ADR-0264
  (recordings finished in place), ADR-0354 (the Library tab).
- **Code:** `crates/muxing/src/remux_cut.rs`, `remux_file.rs`;
  `Remuxer::plan_cut` and `cut` in `crates/application/src/ports/remux.rs`;
  `crates/ui/src/views/library/trim.rs`.

## Context

The moment worth keeping is a part of a clip. Encoding that part again takes
time, a graphics card that may be busy, and loses quality.

## Decision

1. **Samples are copied.** The cut reuses the remux: the same reading of a
   file, the same writer, the same free-space checks and cancellation. It also
   reads the sample tables of a classic MP4 or MOV, since recordings and clips
   are finished as such.
2. **It starts at a keyframe**, the last one shown at or before the start
   chosen. The control says that the part may start a few seconds earlier.
3. **It ends to the frame**, but for pictures decoded early: those shown
   before them are kept too, so nothing is missing in between.
4. **The sound follows the picture.** The packet an AAC decoder needs first,
   or 80 ms of Opus, is kept and hidden by the edit list.
5. **A new file**, `<name>.cut.mp4` beside the first (`.cut.mov` for a MOV),
   which is never changed or removed. It has the same kind and game in the
   Library. The space limit of clips (ADR-0389) leaves it alone.

## Alternatives considered

- **Hide the pictures before the start with the edit list:** exact in players
  that follow it, but others show them, and a person who cut something out
  would not know it is still in the file.
- **Encode the first group of pictures only:** exact and quick, but needs the
  same encoder settings as the rest of the file. It can come later.
- **Replace the clip:** a wrong cut would lose it.

## Consequences

- A part of a Matroska or WebM file is an MP4; a codec MP4 does not hold is
  refused.
- A cut to the exact frame is another button (ADR-0405).
- A classic file with several edits, such as one from an editor, is refused.

## Compliance and license notes

No dependency.
