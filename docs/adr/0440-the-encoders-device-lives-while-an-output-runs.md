# ADR-0440: The encoder's device lives while an output runs

- **Status:** Proposed
- **Date:** 2026-12-30
- **Authors:** BuuDevOff
- **Related:** ADR-0060 section 4 (what a launcher keeps), ADR-0321,
  ADR-0345.
- **Code:** `KeptDevice` in `apps/desktop/src/recording/system/prepared.rs`.

## Context

The recorder looks for its encoder when the window opens and kept the
graphics device it found it on. Nothing runs on it until Record or Go Live.
On the development computer (RTX 3090 Ti) an empty Direct3D 11 device takes
8.4 MiB of the card's memory, and making one takes 22 to 27 ms once the
process has another.

## Decision

1. What was found, the encoder, its card and its abilities, is kept. The
   device is given back after that look, and two seconds after the last output
   ended.
2. Record and Go Live make it again, on the same card. While anyone holds it,
   an output, a clip being saved, everyone gets the same one.
3. A card that makes no device any more counts as a lost one: the start looks
   for an encoder again.

## Consequences

- The first output after a rest starts about 25 ms later.
- At rest the app has two devices: that of the previews and that of the
  interface.
