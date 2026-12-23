# ADR-0106: Preview device loss recovery and throttling under load

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-21
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 4.9 (frame pacing, dropped-frame accounting, GPU
  device loss recovery and preview throttling); ADR-0050 (canvas pacing);
  ADR-0060 section 4 (device loss policy); ADR-0028 and ADR-0030 (the
  program preview on the CPU and on Direct3D 11); ADR-0034 (the preview
  stops while it cannot be seen); ADR-0088 (media pipeline metrics, whose
  `lost_frames` defines a lost frame).
- **Code:** `crates/gpu/src/device_loss.rs` (`DeviceSupervisor`),
  `crates/compositor/src/recovering_preview.rs`
  (`RecoveringPreviewRenderer`, `D3d11PreviewFactory`),
  `crates/compositor/src/preview_throttle.rs` (`PreviewThrottle`,
  `ThrottledPreviewRenderer`, `PressureGauge`), `apps/desktop/src/preview.rs`
  (the preview's renderer stack).
- **Supersedes / superseded by:** none

## Context

Item 4.9 groups four concerns. Two were already met before this ADR:

- **Frame pacing** onto a constant-rate grid, with superseded, late,
  repeated and skipped frames counted, is the canvas pacer of ADR-0012 and
  ADR-0050 (`CanvasPacer`, tested over phases and jitter).
- **Dropped-frame accounting** after a recording or a program pipeline
  stops is `lost_frames` (ADR-0088): capture queue drops, late frames,
  skipped slots and frames a busy encoder skipped.

Two were not:

- **Device loss.** ADR-0060 says a lost device ends a pipeline that writes
  files, and that the preview, which writes nothing durable, makes a new
  device. The desktop's preview renderer instead switched to the CPU for
  the rest of the session at the first loss: a driver update or a TDR
  left the preview on the CPU until the app restarted.
- **Throttling.** A hidden, covered or minimised preview is not drawn
  (ADR-0034). A seen preview drew at its full rate however long a frame
  took, competing with the recording for the CPU or the GPU.

The program preview's loop (`services/program_preview`) is being changed
on another branch, so this decision works through the `PreviewRenderer`
port the loop already calls.

## Decision

1. **`DeviceSupervisor`** (GPU interop crate, every platform) owns one
   device made by a `DeviceFactory`.
   - A failed call is reported with `observe_failure`. The device is lost
     when the error is a device-lost code or its `DeviceHealth` check (the
     Direct3D 11 removed reason) fails. Other failures keep it.
   - One loss gives one `DeviceEvent::Lost`. The device, and everything
     the factory made with it, is dropped at once.
   - A new device is made on the first use after a retry delay: 500 ms,
     doubling after each failed attempt up to 8 s, at most six failed
     attempts in a row (`RecoveryPolicy::DEFAULT`, about 24 s), then
     `GaveUp`. `reset` tries again at once.
   - Time is an argument: tests use fake devices and a fake clock.
2. **`RecoveringPreviewRenderer`** draws with what the factory makes (on
   Windows `D3d11PreviewFactory`: a device and a `D3d11PreviewRenderer`)
   and with the CPU renderer whenever it cannot: a failed frame, a lost
   device until the next one, no device at all. The loss is logged once.
   This replaces the desktop's "CPU from now on" with the recovery
   ADR-0060 asked for, without waiting for the preview to be hidden and
   shown again.
3. **`ThrottledPreviewRenderer`** with **`PreviewThrottle`** draws one
   request in a stride of 1 to 4:
   - it rises by one when the smoothed render time (exponential, one
     quarter weight) stays over 75 % of the time between drawn frames for
     three renders;
   - it falls by one when the smoothed time would stay under 50 % of the
     shorter spacing for two seconds;
   - a skipped request returns the frame drawn last, which is kept only
     while the stride is above 1;
   - a changed scene or size is always drawn, so edits show at once;
   - a `PreviewPressure` (Normal, High, Critical) set from outside raises
     the floor of the stride to 1, 2 or 4.
4. **`PressureGauge`** turns a pipeline's running totals of delivered and
   lost frames into a pressure: over a two-second window, High from 1 %
   lost, Critical from 5 %, rising at once, falling one level after three
   calm seconds.
5. **The desktop's stack** is
   `Throttled(Timed(Recovering(Direct3D 11, CPU)))`: the timing summary
   counts only frames actually drawn.

6. **The captures of a scene** (amended 2026-12-22). A display or window
   captured for the preview runs on a device of its own, which the same
   reset takes away: the preview drew again, without them, until the user
   pressed Reconnect. A capture that reports its device lost now opens
   again by itself, after 500 ms doubling up to 8 s, at most six times
   without a picture (`scene_sources/inputs/recovery.rs`). A source that
   was closed or that the system refuses is not opened again. On the
   program canvas, whose captures share its device, the tries fail and the
   pipeline ends with that device, as ADR-0060 decides.

7. **The preview asks before it draws** (added 2026-12-23, proposed: the
   owner has not read it yet). A request skipped by point 3 was
   recorded as drawn, so the last change of a source that then stayed
   still was never shown, and its filters had run for nothing.
   `PreviewRenderer::admits`, asked once the scene is laid out and before
   it is filtered, says whether the frame is due; one put off is asked
   about again at every tick. The rules of point 3 hold, an edited scene
   or a changed layout being drawn at once. A frame put off copies and
   publishes nothing. A caller that does not ask is answered as before.

## Options considered

- **Throttle inside the preview loop** (longer tick interval). Cleaner,
  since a skipped tick would not copy the last frame or wake the
  subscribers, but the loop is reserved for another branch. The policy is
  separate from the decorator so the loop can call it later.
- **Recreate the device only when the preview is shown again**, as
  ADR-0060 worded it. A preview left on screen would stay on the CPU.
  Retrying with a bounded backoff covers both; `retry_now` keeps the
  "shown again" path.
- **Recover the recording's device too.** Refused by ADR-0060: a device
  switch in the middle of a file is not done.

## Consequences

- After a GPU reset the preview draws on the CPU for about half a second,
  then on the GPU again.
- A heavy preview draws at 15, 10 or 7.5 frames a second instead of 30
  while its render takes most of the interval; recordings and streams are
  not affected by the throttle.
- A skipped request costs one copy of the preview frame, and the preview
  publishes that frame again (no longer, since point 7).
- Nothing sets the pressure or feeds the gauge yet: the recording
  pipeline that would is on another branch.

## What is not verified

- A real device removal: Direct3D 11 offers no way to remove a device on
  demand, so loss is tested with fakes; WARP shows the factory and the
  renderer work on a real device.
- The throttle in the running app: unit tests with a fake renderer and a
  manual clock only.
- Linux and macOS: the supervisor and the throttle are platform
  independent but were not compiled there.
