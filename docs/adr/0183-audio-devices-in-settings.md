# ADR-0183: Audio devices in Settings

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.10b (buffer size configuration, monitoring
  latency and feedback prevention); ADR-0019 (the engine and its
  hotplug state machine), ADR-0113 (buffer ranges, path latency and the
  feedback guard), ADR-0118 (localization).
- **Code:** `crates/application/src/ports/audio_device_settings.rs`,
  `crates/ui/src/views/settings/audio_devices.rs`,
  `UiServices::audio_devices` in `crates/ui/src/services.rs`.

## Context

ADR-0113 gave the parts: the buffer sizes an endpoint accepts, a check
of a size against them, the latency of every path to the Monitor bus
and a guard that mutes the connections that would feed back. The engine
reports each source as starting, running or reconnecting (ADR-0019).
Nothing showed any of it to the user, and nothing let the user choose a
buffer size.

## Decision

### 1. A port that reports, not one that runs

`AudioDeviceSettings` has two methods: `report()` gives an
`AudioDeviceReport` (every input with its state, its buffer choice and
its `PathLatency`, and the monitor with its buffer and the feedback
guard's `MutedMonitorFeed`s, or why it cannot be used), and
`set_buffer_size(source, frames)` stores a size or says why not
(`BufferChangeError`). Both may list devices, so the UI calls them on
the background executor. `NoAudioDeviceSettings` answers without
devices and is what `UiServices::in_memory` holds.

A buffer size set here is a setting; applying it to a running stream is
the adapter's business, as is reading the report from the running
engine.

The latency is `monitor_path_latencies` (ADR-0113), what is heard on the
monitor now; the latency compensation planner of ADR-0156 aligns paths
and says nothing about the monitor. The refusals are the guard's
`MutedMonitorFeed`s: per-source monitor sends (ADR-0154) are ordinary
connections into the Monitor bus that the guard mutes like any other,
and the modes refused from the document alone are refused in the
mixer when they are chosen, so the report needs no other kind.

### 2. Present, reconnecting, gone

The engine says only that a source is reconnecting. Whether its device
is still listed and enabled decides what the user is told
(`input_device_state`): listed and active is **Reconnecting** (the
stream was lost, a reopen is due), anything else (unplugged, disabled,
not present, not listed) is **Gone** (used again as soon as it comes
back). Running is **Present**, starting is **Opening**.

### 3. The buffer choice

`buffer_choice` offers every size `validate_buffer_size` accepts: within
the device's range and, for an input, no longer than the engine's fixed
latency. The accepted sizes are a prefix of the range, found by halving,
so a range of many small steps costs a few checks. More than 8 sizes are
thinned to 8 evenly spaced ones, shortest and longest included, plus the
default and the current size. A remembered size the device no longer
accepts gives way to the default, or to the shortest size when the
default does not fit. A device that reports no range, a range that
cannot be used, or an input whose shortest period is too long is
refused with the `BufferSizeError` that says why; no size is guessed.

### 4. The panel

Settings > Audio gets a Devices panel under the routing: the monitor's
buffer or why nothing is monitored, then one row per input (its name
and state, what the state means, its buffer, its latency to the
monitor, a segmented buffer choice when there are at least two sizes),
then, under "Kept off the monitor", one sentence per source the guard
refused and one naming the sources that shared a mixed bus with it.

The report is read when the page is drawn and again every second while
the Audio page stays shown, so a device that goes and comes back is
seen. Choosing another page or hiding the Settings tab stops the poll
before its next read (a poll carries a number that `stop` moves on);
the next draw of the page starts it again. The view is notified only
when the report changed.

The panel's words are English literals in a file outside the catalog's
coverage until the localization lane moves them onto keys (ADR-0118).

## Consequences

- The user sees each input's state and why a buffer size cannot be
  chosen, and the feedback guard's refusals in words.
- The app does not yet provide a real `AudioDeviceSettings`: it keeps
  `NoAudioDeviceSettings`, and the panel says the devices cannot be
  read. The adapter must build the report from the engine's metrics,
  the backend's endpoint list and details, `monitor_path_latencies` and
  `guard_monitoring`, and persist the chosen sizes. ADR-0285 provides
  it: `EngineDeviceSettings`, with the sizes kept in
  `audio-buffers.json` and applied to the streams.
- One more background read per second while the Audio page is shown.

## Evidence

- `crates/application/src/ports/audio_device_settings_tests.rs`: the
  state matrix, refused ranges, an input bounded by the engine latency,
  stale choices, thinning, and a range of a million sizes.
- `crates/ui/src/views/settings/audio_devices_tests.rs`: the words of
  every line, and the page in a headless GPUI window over a fake: the
  report shown, a size chosen with the keyboard and read back, a
  refused size said with the reason, a device gone, reconnecting and
  back seen by the poll, the poll stopped on another page and when the
  tab is hidden and started again when drawn, and the panel without
  devices. The tests read the view's state, not the drawn text.
- Not looked at on screen; no real device opened.

## Alternatives considered

- **Show the engine's three states as they are**: "reconnecting" for an
  unplugged headset suggests something is being done about it.
- **Offer every accepted size**: a shared-mode range in steps of a few
  frames gives dozens of options no segmented control can hold.
- **Push hotplug events to the UI**: the engine's device events are on
  its control thread; a one-second read while the page is shown needs
  no new channel.
