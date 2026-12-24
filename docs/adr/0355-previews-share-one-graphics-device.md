# ADR-0355: The previews share one graphics device, and captures stay on it

- **Status:** Proposed
- **Date:** 2026-12-24
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 13 (memory and GPU use); ADR-0017 (device
  ownership), ADR-0030 (preview drawn on the GPU), ADR-0127 (filters).
- **Code:** `D3d11Device::shared` in `crates/gpu/src/d3d11/device.rs`;
  `WindowsCapturePort::on_shared_device` in
  `crates/capture/src/windows/mod.rs`;
  `crates/compositor/src/on_the_card.rs`,
  `crates/compositor/src/recovering_preview.rs`;
  `apps/desktop/src/preview.rs`.
- **Tests:** `crates/compositor/tests/previews_on_the_card.rs`, the unit
  tests of `device.rs` and of `scene_sources/inputs/recovery_tests.rs`.
- **Supersedes / superseded by:** changes ADR-0030 on two points: a
  preview no longer has a device of its own, and a capture no longer goes
  through memory to reach it.

## Context

Every preview (the program, each projector, the studio's transitions, the
picker of a region) made its own Direct3D 11 device. A capture lives on
the device that captures it, so each picture was read back into memory,
then uploaded once per preview. At 3440×1440 that is 20 MB a picture, each
way, 30 times a second. The app had 12 to 13 devices open on the computer
where it was looked at, each with its threads and buffers of the driver.

## Decision

1. `D3d11Device::shared(preference)` gives everyone in the process the
   same device per adapter preference, as long as someone holds it. A lost
   device is replaced for the next one who asks.
2. The previews, their filters and transitions, and the captures shown in
   them use it. A capture stays a texture of the card up to the preview's
   own small picture, the only thing read back.
3. Where there is no device, captures are delivered in memory and the
   previews draw on the CPU, as before. A preview that lost the card draws
   on the CPU meanwhile, and leaves out a picture it cannot read back.
4. A capture on a display that does not change sends nothing, so nothing
   would say that its device is gone. A session answers
   `is_device_lost()`, and the previews' inputs ask at each pass.
5. Record and Go Live keep the devices of their own that they had: a
   problem in a preview must not reach what is recorded.

## Options considered

- **A shared handle per capture, opened on each device.** No readback, but
  a keyed mutex per picture and per preview, and as many devices.
- **One device for the whole app.** Fewer still, but a lost or busy
  preview would hold the recording's context.
- **Devices without the driver's worker threads.** Tried: two threads
  fewer and the same memory.

## Consequences

Measured by `previews_on_the_card_measure.rs` with the renderers of the
app: three previews of a 3440×1440 capture, 30 a second for 10 s, on an
RTX 3090 Ti (`docs/benchmarks.md`):

| | Through memory | On the card |
|---|---|---|
| A picture in the three previews | 20.9 ms | 2.4 ms |
| Slowest | 35.9 ms | 10.2 ms |
| Moved over the bus, a picture | 82 MiB | 6 MiB |
| Processor | 59 % of a core | 10 % of a core |
| Private memory | 274 MiB | 191 MiB |
| Working set | 202 MiB | 80 MiB |

- The previews take turns on one context. A slow one makes the others
  wait.

## Not done

- These are figures of a test, not of the app, which holds much more than
  its previews. It was not measured again as a whole.
- The camera's canvas, the encoder and desktop duplication still make
  devices of their own.
- A real card was not taken away while it ran: the tests do it on the
  software adapter.
