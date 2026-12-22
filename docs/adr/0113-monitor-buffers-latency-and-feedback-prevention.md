# ADR-0113: Monitor buffers, path latency and feedback prevention

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.10b (buffer size configuration, monitoring
  latency and feedback prevention); ADR-0019 (the real-time engine and
  its fixed latency), ADR-0021 (the routing graph and the Monitor bus),
  ADR-0071 (effect chains and their latency), ADR-0074 (audio in the
  app: solo on the Monitor bus).
- **Code:** `crates/application/src/ports/audio/endpoint_details.rs`
  (`EndpointDetails`, `BufferSizeRange`, `PhysicalDeviceId`),
  `AudioDeviceBackend::endpoint_details` in
  `crates/application/src/ports/audio.rs`,
  `crates/application/src/services/audio_plan/monitoring.rs`,
  `crates/audio/src/monitoring.rs` (`AudioEngine::monitor_latencies`),
  `crates/audio/src/testing/fake_backend.rs`
  (`set_endpoint_details`), `crates/audio/tests/monitoring.rs`.
- **Amended by:** ADR-0154 (takes up the per-source monitor send set
  aside here).

## Context

The routing document names a Monitor bus and the device it plays on
(`Routes::monitoring`), but the engine has no playback output yet. Before
one is written, three things need a rule:

1. which buffer sizes a device may be given;
2. how long a sound takes from an input to the monitor, so the user can
   judge a setting;
3. what must never be monitored because it would feed back.

The common case of the third is desktop audio: a loopback of the default
speakers, monitored on the default speakers, records its own output and
grows on every pass. The other is a microphone of the device the monitor
plays on (laptop speakers and the built-in microphone): the speakers
reach the microphone through the air.

## Decision

### 1. Endpoint details, read without opening a stream

`AudioDeviceBackend::endpoint_details(id)` returns an `EndpointDetails`:
the `BufferSizeRange` the endpoint accepts (rate, shortest, longest,
step, default) and its `PhysicalDeviceId`, each `None` when the backend
cannot tell. The method has a default that knows neither, so backends
keep compiling and report nothing until they implement it. The fake
backend declares both per endpoint. WASAPI does not implement it yet: its
shared-mode streams use a fixed 100 ms buffer and periodicity 0
(ADR-0019), and the container id that would give the physical device has
not been read on real hardware.

### 2. Buffer sizes

A buffer size is the device's period: what it hands over or takes at
once, the delay it adds. It is not the capacity of a shared buffer
(`StreamFormat::buffer_frames`): WASAPI keeps a 100 ms buffer with a
10 ms period, and only the period counts.

`BufferSizeRange::check` accepts `min + k * step` up to `max` and refuses
anything else with the reason and the closest accepted size.
`validate_buffer_size` adds two rules:

- a device that reports no range keeps its default: an explicit size is
  refused rather than guessed;
- an input period (default included) must not be longer than the
  engine's fixed latency (20 to 200 ms, 30 by default), or the mixer
  renders each block before the input's packets arrive and plays
  silence.

An output buffer is not bounded by the engine.

### 3. Latency of a path

Blocks are stamped with their capture time and rendered once their end
is `latency` old (ADR-0019), so the engine's wait already contains the
input's device period. For a source that reaches the Monitor bus through
unmuted connections, the report gives:

| Term | Value |
|---|---|
| input | the source stream's device period |
| processing | `latency - input` (at least 0), one engine block (10 ms), and the effect chains on the slowest route, both ends included |
| output | the monitor's buffer |

`input + processing + output` is the worst case: a sample at the start
of a block waits for the whole block. When the input period is longer
than the latency, the input is flagged as late and counted as is. The
resampler's delay is compensated in the source's pts and adds nothing
(measured: a click through the drift-corrected resampler peaks on the
same sample as through the bit-exact passthrough).
The graph does not align parallel routes, so the slowest one counts.

The output term is a model: no output plays yet, and a playback output
will add its own ring between the mixer and the device, which this
report does not count.

### 4. Feedback prevention

`feedback_risks` resolves every source's endpoint the way the engine
does (a default selector is the current default device) and flags:

- a **loopback of the monitor device** (same endpoint id);
- a **microphone of the same physical device** (same
  `PhysicalDeviceId`; never assumed when either side is unknown).

`guard_monitor_bus` mutes every connection into the Monitor bus whose
upstream holds a flagged source, however many buses or processors lie
between. A single source cannot be taken out of a mixed bus, so when the
muted connection comes from a bus that also carries safe sources, those
are named in the result (`also_silenced`) instead of being silently
lost. Only connections into the Monitor bus change: tracks, recording
and streaming mixes are untouched. Every result carries a plain reason
for the user.

The verdict depends on resolved devices, so the guard must run again
whenever the plan is applied or a default device changes.

## Consequences

- The app can offer a buffer size only within what the device reports,
  and explain a refusal.
- A latency figure exists for every monitored source before any output
  is written; its output term is declared, not measured.
  `AudioEngine::monitor_latencies` reads the stream periods and effect
  chains the engine runs but takes the graph from its caller, which must
  pass the graph of the plan it applied.
- Nothing in the app calls the guard or offers a buffer size yet; the
  engine follows a new default device on its own, so the guard's verdict
  is stale until it runs again.
- A monitor on the default speakers can no longer hear desktop audio of
  the same speakers. Monitoring a headset microphone on the same headset
  is refused too, which some users want for themselves; an override is
  left for later.
- Nothing is applied to real hardware: WASAPI reports no range and no
  physical device, hotplug on real devices stays with the owner.

## Evidence

- `crates/application/src/ports/audio/endpoint_details.rs`: range edges,
  steps, the nearest size, malformed ranges and the trait default.
- `crates/application/src/services/audio_plan/monitoring/tests.rs`:
  buffer validation (input against the engine latency), monitor output
  resolution and refusals, both feedback cases, the change of default
  device, direct and transitive feeds, a plan built from a routing
  document with and without solo, and path latency on parallel routes
  with effects, late inputs and unknown outputs.
- `crates/audio/tests/monitoring.rs`, on the fake backend: a click
  through a 5 ms limiter reaches the Monitor bus 45 ms after its capture
  time, the reported input plus processing, with a 100 ms shared buffer
  and a 10 ms period counted as 10 ms; through the drift-corrected
  resampler the click peaks on the same sample (0.447 instead of 0.5);
  with monitoring on the
  default speakers, desktop audio and the laptop microphone are absent
  from the Monitor bus (below 1e-6) and present in the track, and after
  the headset becomes the default the loopbacks of the headset are muted
  instead.

## Alternatives considered

- **Mute the source itself** (`SourcePlan::muted`): would silence it in
  recordings and streams too.
- **A per-source monitor send**: the Monitor bus is fed by ordinary
  connections in the routing model (ADR-0021); a second path per source
  would change the document format.
- **Guess the physical device from friendly names**: names are
  localized and shared across devices; a wrong match would mute a safe
  source or miss a loop.
