# ADR-0361: Several monitoring devices, and the audio devices in the mixer

- **Status:** Proposed
- **Date:** 2026-12-25
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.5a and 6.10b; ADR-0021 (buses and solo),
  ADR-0074 (mixer strips), ADR-0113 and ADR-0154 (feedback routes),
  ADR-0183 (the Devices panel).
- **Code:** `Monitoring` in `crates/domain/src/audio_routing/routes.rs`;
  `crates/application/src/services/monitor_output.rs` and
  `audio_routing/{inputs,monitoring}.rs`;
  `crates/storage/src/audio_routing/schema.rs`;
  `crates/ui/src/views/settings/{audio_inputs,audio_outputs,devices_dialog,monitor_device,page_grid}.rs`.
- **Tests:** beside each of them, and
  `crates/audio/tests/device_outputs.rs`, over fake devices.
- **Supersedes / superseded by:** replaces the single monitoring device of
  ADR-0254; its feedback guard stays, for each device.

## Context

The Monitor bus played on one device. Two people listening on two headsets
needed something outside Open Record. The devices were chosen in Settings
only, as rows of buttons, while the sound is mixed in the Production tab.

## Decision

1. **The Monitor bus plays on up to four devices**, each once. The first
   stays the monitoring device; the others are a list beside it, stored
   from version 13 of the routing file. Older files read as before.
2. **Each device has an output and a guard of its own.** A device that is
   lost or refused does not silence the others. A feedback route through
   any of them keeps its source off the Monitor bus, on all of them.
3. **The mixer has a Devices button**, in its panel and in its own window.
   It opens the sources, the monitoring devices and the outputs, with the
   same panels as Settings > Audio, so the two cannot differ.
4. **A source can be given another device** and keeps its strip, routes,
   effects and delay. Two sources cannot capture the same device.
5. **Choosing in a list opens nothing.** A device is added by the button
   beside the list. A microphone is so never opened by looking at a list.
6. **Settings lay out their panels in as many columns as fit**, in order.
   Where that would leave a hole of 120 pixels or more, the panels are
   packed instead, the first staying first.

## Consequences

- Each device runs at its own clock through its own resampler; two
  headsets are not aligned to the sample.
- The packing depends on the drawn heights, so a panel may change column
  when the window or its content does.
- **Not verified:** two real headsets, a real microphone, and hearing any
  of it. The fake devices receive the same samples.

## Alternatives considered

- **One Monitor bus per headset:** already possible in the matrix, but
  each source must then be routed twice.
- **A Windows device that joins the headsets:** needs a driver.
