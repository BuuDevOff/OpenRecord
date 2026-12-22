# ADR-0199: The monitor playback output

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.1i (separate monitoring), 6.5 (per-strip
  monitoring), 6.6 (the Monitor bus), 6.10b (monitoring latency and
  feedback prevention); ADR-0019 (the real-time engine and its device
  port), ADR-0113 (monitor buffers, path latency, feedback prevention),
  ADR-0136 (monitoring kept apart from the outputs), ADR-0154
  (per-input monitoring).
- **Code:** `crates/application/src/ports/audio/render.rs`,
  `AudioDeviceBackend::open_render` in
  `crates/application/src/ports/audio.rs`,
  `crates/application/src/ports/audio_engine/monitor_output.rs`,
  `AudioEnginePort::open_monitor_output`,
  `crates/application/src/services/audio_plan/monitoring.rs`
  (`monitoring_device`, `monitor_output_request`),
  `RoutingDocument::monitoring_device_command` in
  `crates/domain/src/audio_routing/monitoring.rs`,
  `AudioRoutingService::set_monitoring_device`,
  `crates/audio/src/engine/monitor_output.rs`,
  `crates/audio/src/testing/fake_backend.rs` (`FakeRender`),
  `crates/audio-devices/src/wasapi/render.rs`,
  `crates/audio-devices/src/format.rs` (`float_extensible`),
  `crates/audio/tests/monitor_output.rs`,
  `crates/audio/tests/monitor_output_no_alloc.rs`,
  `crates/audio-devices/tests/wasapi_render_live.rs`.

## Context

The routing has a Monitor bus and names the device it plays on
(`Routes::monitoring`), the engine mixes and meters it, and ADR-0113
computes its latency and keeps feedback off it. But the device port
opened capture and loopback streams only: the Monitor bus played on no
device, and per-input monitoring (ADR-0154) was heard nowhere.

Three things had to be settled: how the port plays, how the engine's
mixer, which runs on the media clock, feeds a device that runs on its
own clock, and how the monitoring device is chosen.

## Decision

### 1. Render streams in the device port

`AudioDeviceBackend::open_render(endpoint, RenderFormat)` negotiates a
shared-mode playback stream that takes the format the engine writes:
interleaved `f32`, a rate and a channel count. It returns a
`PendingAudioRender` that reports the stream format; `start` hands it an
`AudioOutputSource` and returns an `AudioRenderHandle` (`metrics`,
`has_ended`, `stop`, which returns the source so it is dropped off the
device thread), the mirror of the capture side.

The backend's device thread calls `AudioOutputSource::on_render` with a
buffer of silence and the frames the device has room for; the source
fills what it can and returns how many frames it filled. The rest plays
as silence and is counted as an underrun (`AudioRenderMetrics`). The
source follows the capture sink's real-time contract: no allocation,
lock, log, I/O or blocking call.

The method has a default that fails with `Unsupported`, so every
backend keeps compiling; the fake backend, the audio file backend
(which refuses its own pseudo-endpoints) and WASAPI implement it.

### 2. WASAPI

The render thread finds the endpoint and checks that it is an active
render endpoint before activating anything, then initialises an
event-driven shared-mode `IAudioClient` in the engine's format, as a
`WAVEFORMATEXTENSIBLE` of 32-bit float, with `AUTOCONVERTPCM` and
`SRC_DEFAULT_QUALITY`: the Windows audio engine converts the rate and
the channels to the endpoint's mix format, so the engine never depends
on the device's. The buffer asked for is 20 ms, because a render buffer
is delay. The thread fills the whole buffer with silence before
`Start`, then on each event asks the source for `buffer - padding`
frames, writes them through a scratch buffer sized once, and releases
them. It joins MMCSS "Pro Audio" as the capture threads do, and maps a
lost device to `StreamEnd::DeviceLost`.

Nothing changes a system setting. The live test
(`wasapi_render_live`) is ignored by default and has not been run.

### 3. The engine's monitor output

`AudioEngine::open_monitor(MonitorOutputRequest)` (and
`AudioEnginePort::open_monitor_output`, whose default refuses) plays a
bus on a render device:

- the device is resolved now; a capture endpoint is refused before
  anything opens;
- the bus is read through a tap ring the mixer writes, as any tap, so
  recording and streaming are unchanged; the ring is read on the render
  thread by a `MonitorSource` instead of the tap pump;
- the stream is opened at 48 kHz with the bus's channels; a stream that
  opens in another format is refused;
- a device that a source of the running plan records (its loopback, or
  a microphone of the same physical device, ADR-0113) is refused with
  `AudioEngineError::Feedback` when that source reaches the bus through
  unmuted connections (`feedback_reaching`); the owner mutes those
  feeds with `guard_monitoring` first. Only the plan running at open is
  checked: the owner guards every plan it applies while the output
  plays;
- the returned `MonitorOutput` stops the stream and closes the tap when
  it is closed or dropped; it reports `has_ended` when the device is
  lost, and its owner opens a new output (a default selector is
  resolved again then). It must be dropped before the engine: shutting
  the engine down does not stop it (its stream then plays silence).

The mixer runs on the media clock and the device on its own, so the
ring is kept near a target fill:

| Case | What happens | Counted as |
|---|---|---|
| fewer than `prime_frames` buffered at start or after an underrun | the device plays silence | `priming_frames` |
| the ring runs dry after priming | what it has plays, the rest is silence, priming starts again | `underruns`, `underrun_frames` |
| more than `prime_frames + slack_frames` buffered | the oldest frames are skipped down to `prime_frames` | `skipped_frames` |
| the ring is full | the mixer drops the block | `overflow_blocks` |

The defaults are 960 frames of priming (20 ms) and 2 400 of slack
(50 ms). The ring holds the target, the slack and three blocks. The
output's delay is the priming plus the device's buffer; ADR-0113's
latency report (`AudioEngine::monitor_latencies`) counts the device's
buffer only and so understates it by the priming,
`MonitorOutputRequest::ring_latency`.

### 4. The monitoring device

`RoutingDocument::monitoring_device_command(Option<DeviceRef>)` sets the
device of the monitoring route, `None` for the default playback device,
as one undo step; it refuses a device that a monitored input records
(`MonitorError::Feedback`), the case the document can tell.
`AudioRoutingService::set_monitoring_device` stores it as any edit. The
device is saved with the routing (it already was a field of the saved
routes).

`monitor_output_request(document)` gives the output the routing asks
for: its monitoring bus on `monitoring_device(document)`. Before opening
it, the owner resolves that device with `resolve_monitor_output` and
runs `guard_monitoring` (ADR-0113) on the plan, so a loopback of the
chosen device, or a microphone on the same physical device, is muted on
the Monitor bus.

## Options considered

- **Drive the mixer from the render device's clock.** Sample-exact
  playback with no ring policy, but every capture source and every tap
  is stamped on the media clock (ADR-0007), and the monitor device may
  be lost or changed while recording: the media clock must stay the
  master. Rejected.
- **Resample the ring to follow the device's drift.** Glitch-free over
  hours, but it needs a drift estimate of the render clock, which WASAPI
  gives only through `IAudioClock` positions read on the render thread.
  Left for later; skips and priming bound the delay meanwhile.
- **Open the device in its mix format and convert in the engine.** It
  would need a resampler and a channel mixer on the render thread.
  `AUTOCONVERTPCM` does both in the Windows audio engine. Rejected.
- **Read the bus through the existing tap channel.** Its frames are
  `Arc` buffers built by the tap pump; dropping one on the render thread
  frees memory. Rejected for a ring read in place.

## Consequences

- The Monitor bus can play on any render endpoint, and per-input
  monitoring is heard there, with no change to what is recorded or
  streamed (the tap reads the bus only).
- Offline tests with the fake backend show the bus reaching the sink
  sample for sample, in uneven requests that cross block boundaries;
  underruns, priming, skips and overflows counted; the stream stopped
  and the tap freed on close and on drop; a lost device ending the
  output; refusals that leave no tap; feedback checked against the
  chosen device, and a device that the bus hears recorded refused until
  the guard mutes the feed. A counting allocator shows the mixer and the
  render path allocate nothing.
- Over a long session the two clocks drift: at 100 ppm the ring gains
  or loses a block about every 100 s, which the output absorbs with a
  skip or a priming gap (an audible glitch on the monitor only).
- Not done here: the app opening the output from the routing and
  reopening it when the default device changes or the device is lost;
  a device picker in the routing editor; the WASAPI render stream run
  on real hardware.
