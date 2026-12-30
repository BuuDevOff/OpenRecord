# ADR-0441: The driver gives back what it keeps of textures that are gone

- **Status:** Proposed
- **Date:** 2026-12-30
- **Authors:** BuuDevOff
- **Related:** ADR-0017 (sharing the context), ADR-0440.
- **Code:** `Spare` in `crates/gpu/src/d3d11/device.rs`.

## Context

Releasing a texture does not give its memory back. Measured on an RTX 3090 Ti
(driver 621.40) with an otherwise empty device: four 1080p render targets take
33.8 MiB; released, the process still has the 33.8 MiB five seconds and 600
submitted frames later. `IDXGIDevice3::Trim` gives all of it back in 2.3 to
3.9 ms, and the frames drawn right after take no longer than before.

The recorder's device was already trimmed after an output. The device of the
previews and the captures never was.

## Decision

1. A device notes when textures are made on it and when a pool or a fade lets
   go of some.
2. Two seconds after the last such change, whoever next takes the context
   trims the device first, once.
3. Window resizes and other runs of changes only push that moment back.

## Consequences

- One frame takes some 2 to 4 ms longer two seconds after a change: less than
  a quarter of a frame at 60 fps.
- `Trim` resets nothing of ours, but the context is cleared first so that no
  binding holds a texture. Every pass already binds all it needs (ADR-0017).
