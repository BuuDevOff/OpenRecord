# ADR-0285: Audio buffer sizes applied in the app

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.10b (buffer size configuration, monitoring
  latency and feedback prevention); ADR-0019 (the engine and its
  hotplug state machine), ADR-0113 (buffer ranges, path latency and the
  feedback guard), ADR-0183 (audio devices in Settings), ADR-0201
  (WASAPI device periods), ADR-0254 (the monitor output in the app).
- **Code:** `crates/audio/src/device_settings.rs`,
  `crates/audio/src/control.rs` (`set_stream_request`),
  `crates/application/src/ports/audio_device_settings/buffer_sizes.rs`,
  `crates/storage/src/audio_buffers.rs`, `apps/desktop/src/sound.rs`.
- **Supersedes / superseded by:** none

## Context

ADR-0183 gave Settings > Audio a Devices panel over the
`AudioDeviceSettings` port, and left the adapter to later: the app kept
`NoAudioDeviceSettings`, so the panel said the devices could not be
read. ADR-0201 let WASAPI open a capture stream at a chosen device
period (`open_stream` with a `StreamRequest`), but the engine opened
every stream with `open_capture` or `open_loopback`, so no chosen size
reached a device.

## Decision

### 1. The engine asks each source's device for its request

`AudioEnginePort::set_stream_request(source, request)` is a new port
method with a default that ignores it. The engine keeps one
`StreamRequest` per source, apart from the plan, and opens every stream
of that source through `open_stream` with it. A source that streams
when its request changes has its stream closed first, then opened again
with the new request, so the source is silent for that open. It cannot
switch over as on a device format change (ADR-0019): while one stream
holds a WASAPI engine period, a second stream asking another one is
refused (`AUDCLNT_E_ENGINE_PERIODICITY_LOCKED`) and would fall back to
the device's default period (ADR-0201). A failed open is retried as a
failed switch is. A source not open yet, or not in the plan yet, gets
the request at its next open; the request outlives the source leaving the
plan. The same request again opens nothing. `SourcePlan` is not
changed: a field there would touch every plan literal of the workspace,
and a buffer size is a device setting, not part of the mix.

### 2. The sizes are kept apart from the routing

A chosen size is kept per input by the input's stable identifier, as
frames at the device's rate (`BufferSize`), in a `BufferSizeStore`. The
app's store is `audio-buffers.json` in the per-user config directory
(`openrecord.audio-buffers`, version 1, written atomically; a missing
file keeps no size, a corrupt or other-version file is refused and left
as it was). Choosing a size is therefore not a routing edit: it is not
undone with the routing, and the routing's format does not change. A
size the store cannot write still applies for the run, with a warning.
Choosing the device's default removes the entry.

### 3. One adapter over the running engine

`EngineDeviceSettings` (in `openrecord-audio`, which knows the engine's
effect latencies) is the app's `AudioDeviceSettings`:

- **Report.** Each input of the applied routing, in order: its state
  from the engine's source status and the endpoint list
  (`input_device_state`), the sizes its device takes within the
  engine's latency (`buffer_choice`), and its latency to the monitor
  (`AudioEngine::monitor_latencies`) on the plan the feedback guard
  leaves; then the monitor's device and buffer, or why it cannot be
  used, with the feeds the guard keeps off it (`guard_monitoring`).
- **Set.** A size is checked against the device's range and the
  engine's latency (`validate_buffer_size`), kept, then asked of the
  engine.
- **Loopback.** A loopback stream runs at the period of the device it
  records (ADR-0201): such an input is offered its device's default
  alone, and a size asked for it is neither kept nor sent.

### 4. The monitor latency counts the compensation delays

Latency compensation delays every path into the Monitor bus to meet the
slowest one (ADR-0200), so a dry input beside a limited one is heard a
lookahead late. `AudioEngine::monitor_latencies`, which the report
uses, raises each path's effect latency to the Monitor bus's
compensated latency (`path_latency`); ADR-0200 had left Settings
counting only the chains on each input's own route.

### 5. Startup stays light

Creating the adapter reads nothing. `AppAudio::start_keeping` attaches
it on the engine's start thread, after the engine starts and before the
routing is applied: it reads the store (one small file) and asks the
engine for each kept size, so each input's first stream opens at its
size and no stream opens twice. The report lists devices only when the
Audio page asks for it, off the UI thread (ADR-0183). Without a saved
routing (safe mode, or a routing that did not load) the app keeps
`NoAudioDeviceSettings`.

Logs carry source keys and frame counts, never a device's name or an
input's label.

## Consequences

- The Devices panel shows the real devices, and a buffer size chosen
  there is applied to the input's stream and kept between runs.
- `audio-buffers.json` is not in the settings archive (ADR-0159) yet; a
  restored archive keeps each device at the sizes of this computer.
- A size chosen for a source whose device does not take it exactly is
  given the closest period the device takes (ADR-0201); the panel shows
  the size chosen, the stream's format the period obtained.
- Changing a running input's size leaves it silent while its stream
  opens again.
- Nothing has been run on a real device: the WASAPI period path is
  covered only by its ignored live test (ADR-0201), and the report
  reads `endpoint_details` of real endpoints every second while the
  Audio page is shown, which has not run on hardware either.

## Evidence

- `crates/audio/tests/stream_requests.rs`: a request made before the
  plan opens the first stream with it; a new request reopens a running
  stream and stops the old one, the same one opens nothing, the default
  comes back; the old stream is closed before the new one opens and a
  failed open is retried; a request survives the source leaving the
  plan.
- `crates/audio/tests/monitor_latency_aligned.rs`: a dry input beside a
  limited one on the Monitor bus is reported one lookahead late.
- `crates/audio/src/device_settings/tests.rs`: nothing is listed before
  the report and no report comes before the engine; each input's state
  and sizes (one size for a loopback); a chosen size reopens the input,
  is kept and opens it once at the next start; refused sizes change
  nothing; a store that cannot be written still applies the size; the
  monitor's buffer, the feed kept off it for a microphone of the same
  device, and the path latency of one on another device.
- `crates/storage/src/audio_buffers/tests.rs`: round trip, a missing
  file, refused files left byte for byte, the size limit.
- `apps/desktop/src/sound_devices_tests.rs`: the app's engine opens a
  microphone once at its kept size and reports it; a size chosen through
  `AppAudio::device_settings` reopens the microphone and is kept;
  without a saved routing or an engine the devices cannot be read.

## Alternatives considered

- **A buffer field in `SourcePlan`**: every plan literal of the
  workspace would change, and a routing edit (a fader) would carry a
  device setting it does not own.
- **The size in the routing document**: a routing format change, and
  undo would revert a device setting.
- **Keep the sizes in the preferences**: a preferences format bump for a
  per-input map that only the audio engine reads.
