# ADR-0254: The monitor output owned by the app, behind a feedback guard

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.1i (separate monitoring), 6.5 (per-strip
  monitoring), 6.6 (the Monitor bus), 6.10b (monitoring latency and
  feedback prevention); ADR-0113 (monitor buffers, path latency and
  feedback prevention), ADR-0136 (monitoring kept apart from the
  outputs), ADR-0154 (per-input monitoring), ADR-0199 (the monitor
  playback output).
- **Code:** `crates/application/src/services/audio_routing/plan_guard.rs`,
  `crates/application/src/services/monitor_output.rs` and its `guard.rs`
  and `devices.rs`, `PlaybackDevices` in
  `crates/application/src/ports/audio_device_settings.rs`,
  `AudioEngine::running_graph` in `crates/audio/src/engine.rs`,
  `apps/desktop/src/sound.rs`, `apps/desktop/src/sound_monitor_tests.rs`,
  `crates/ui/src/views/settings/monitor_device.rs`.

## Context

Since ADR-0199 the engine can play the Monitor bus on a render device,
and refuses to open it when a source the bus hears records that device.
But nothing in the app opened it, so per-input monitoring was heard
nowhere. Opening it raises three questions:

- the engine checks feedback only when the output opens; every plan the
  routing sends afterwards (an edit, a new input) could route a loopback
  of the monitor's device, or a microphone on the same physical device,
  into the bus while it plays;
- what feeds back depends on what default selectors resolve to, so it
  changes when the user changes the default device, without any edit of
  the routing;
- the app must stay light at startup: no playback device may be opened
  unless the user asked for monitoring.

## Decision

### 1. A guard on every plan the routing sends

`AudioRoutingService::set_plan_guard` installs a `PlanGuard` that
changes each plan just before the engine gets it: on `attach_engine`,
after each applied edit, and on `resend`, which sends the applied
routing again without a change views see. The guard runs under the
service's lock and must not call the service. `plan()` still reports
the routing's own plan.

`MonitorGuard` is that guard. When the routing has a monitoring bus, it
computes the feedback risks (`feedback_risks`, ADR-0113) for the
routing's monitoring device **and** for the device the output plays on
now, and mutes on the Monitor bus every connection carrying one
(`guard_monitor_bus`). Recording and streaming connections are never
touched. Guarding for both devices keeps the running plan safe in the
moment between a change of monitoring device (the edit sends a plan at
once) and the reopen of the output on the new device. When the devices
cannot be read, every connection into the Monitor bus is muted: none
can be shown to be safe. A source counts on the device its selector
names and on the one the engine records for it now
(`feedback_risks_recording`): the engine keeps the former stream while a
switch to another device fails (ADR-0019). The verdict is cached per
monitoring device, playing device, source list and recorded devices, and
dropped on any device event, so a fader drag does not list the devices.

### 2. Monitoring is on when the monitoring bus hears an input

There is no separate switch: the user turns monitoring on by monitoring
an input from a mixer strip (ADR-0154) or by routing one into the
Monitor bus. The output is wanted when `monitor_output_request` gives a
request and `heard_on_monitor` holds at least one input. A Monitor bus
that hears nothing opens nothing. No new setting is stored.

### 3. One owner, one watcher thread

`MonitorOutputs::attach(routing, engine, backend)` sets the guard,
attaches the engine, and starts a watcher thread. The thread registers
for device notifications (which opens no device), looks at the
routing's revision every 200 ms, and reconciles:

- the output is closed when monitoring turns off, the request changes
  (another monitoring device), the stream ended on its own (device
  lost, format change), or, after a device event, its device no longer
  resolves to the endpoint it plays on;
- it is opened in this order: resolve the device, tell the guard it is
  the playing device, resend the routing (now guarded for it), then ask
  the engine to open it. An output the engine opened on another
  endpoint than the guard checked is closed at once;
- after a device event the running plan is guarded again even when the
  output stays, and so it is once the engine records another device than
  it did, which can come later;
- an open refused for feedback is not tried again before the routing
  or the devices change; any other failure is tried again every 2 s.

`MonitorOutputs::stop` ends the watcher and closes the output. The
desktop's `AppAudio::stop` calls it before the engine shuts down, since
the engine's shutdown does not stop an output (ADR-0199).

### 4. The choice of the device

Settings > Audio starts its Devices panel with the choice of the
monitoring device: the default playback device, then each active
playback device `PlaybackDevices` lists (the backend's render
endpoints, read without opening any), and a chosen device that is not
connected, under its remembered name. A choice is stored with
`AudioRoutingService::set_monitoring_device`, which refuses a device a
monitored input records; the refusal is shown in words. The list is read
with the Devices panel's report, once a second while the page is shown.

## Consequences

- Per-input monitoring is heard in the app on Windows, on the device the
  user chose, and follows default-device changes and device loss.
- With monitoring off, nothing new opens at startup: a composition test
  on the fake backend shows no render stream opened.
- A residual window remains: when the default device changes to the
  monitor's device, the engine's control thread reopens a loopback of
  it on its own, and the watcher guards the plan again only once it has
  handled the same event. During that window the loopback can reach the
  Monitor bus. The engine checks feedback only when the output opens
  (ADR-0199), not when it reopens a source.
- The guard's verdict is not reported to Settings: the Devices panel's
  report (`AudioDeviceSettings`) still has no implementation in the
  app.

## Not verified

- No real playback device was opened: every test runs on the fake
  backends. The WASAPI render path (`wasapi_render_live`) has never run.
- The buffer size chosen in Settings (6.10b) and application capture
  (6.2c) are not passed through `SourcePlan` yet.
