# ADR-0019: Real-time audio engine and threading

- **Status:** accepted
- **Date:** 2026-12-12
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6 (audio engine) and 2.9c (threading). Ports in
  `crates/application/src/ports/audio.rs` and
  `crates/application/src/ports/audio_engine.rs`; engine in
  `crates/audio`; WASAPI backend in `crates/audio-devices`. Builds on
  [ADR-0002](0002-hexagonal-architecture.md) (layers),
  [ADR-0006](0006-capture-abstraction.md) (`CapturedAudioFrame`) and
  [ADR-0007](0007-media-clock-and-encode-loop.md) (media clock). A/V
  sync and drift correction follow in ADR-0020, the routing graph in
  ADR-0021, multitrack encoding and muxing in ADR-0022.
- **Supersedes / superseded by:** none
- **Amended by:** ADR-0020 (48 kHz sources are resampled while drift
  correction is on, and the anchoring rule); ADR-0021 (the routing graph
  replaces the fixed mix).

## Context

Until now audio existed only as a port that delivers
`CapturedAudioFrame`s and an `AudioEngine` placeholder. Recording and
streaming need desktop audio (loopback of an output device) and,
later, microphones, mixed into tracks that stay in sync with video for
hours.

Forces:

- **Real time.** A device delivers a packet every 10 ms in shared mode.
  A thread that allocates, takes a contended lock, logs or blocks on
  that path eventually misses a period, which is an audible glitch and
  a timeline gap. The rule has to be checkable, not just written down.
- **Devices come and go.** Users switch the default output, unplug
  headsets, docks disappear, Windows changes the shared-mode format.
  Capture must follow without a restart and without a gap in the
  timeline the encoder sees.
- **One clock.** Every frame is stamped on the media clock (ADR-0007).
  Audio timestamps must come from the device's own capture time, not
  from when a thread happened to run.
- **Layers.** Adapters may not depend on each other (ADR-0002), so the
  engine (`openrecord-audio`) and the device backend
  (`openrecord-audio-devices`) only share port types.
- **Privacy.** Tests and defaults never open a microphone. Nothing may
  change a device setting (default device, volume, format, exclusive
  mode).
- **Verification.** Only Windows 11 Pro 10.0.26300 (x86-64, 16 logical
  processors) is available. Linux and macOS backends are out of scope.

## Decision

### Internal format and timeline

The engine works in one format: 48 kHz, `f32`, stereo, blocks of 480
frames (10 ms). Block `k` stands for the capture interval that starts
at `pts_k = pts_0 + 480·k` in the 1/48000 time base of the media clock,
where `pts_0 = floor((now − L) × 48000)` at start-up. The block is
rendered once its end is `L` old, `L` being a fixed latency (30 ms by
default, 20 to 200 ms allowed, never adaptive). Because blocks carry
their capture time, `L` adds to monitoring latency but never shifts
A/V sync.

### Threads

| Thread | Priority | Real time | Does |
|---|---|---|---|
| Device thread (`openrecord-wasapi-loopback` / `-capture`) | MMCSS "Pro Audio" | yes | waits on the stream's buffer event, converts packets to `f32`, hands them to the engine's sink |
| Mixer (`openrecord-audio-mixer`) | MMCSS "Pro Audio" | yes | sleeps to each block deadline, renders one block, writes meters and taps |
| Control (`openrecord-audio-control`) | normal | no | device events, (re)opening streams, plans, dropping retired objects, logs |
| Tap pump (`openrecord-audio-taps`) | normal | no | turns tap blocks into `CapturedAudioFrame`s on bounded channels |
| Notifications (`openrecord-audio-notify`) | normal | no | owns the registered `IMMNotificationClient` |

### Real-time rules

Code under `crates/audio/src/rt/` and the WASAPI drain loop:

- allocate and free nothing;
- take no lock, perform no I/O, do not log, make no call that can block
  (other than the device thread's wait on its event and the mixer's
  sleep to its deadline);
- exchange data only through preallocated wait-free single-producer
  single-consumer rings (`rtrb`) and relaxed atomics.

Everything the mixer needs is built by the control thread and sent as a
command on a ring (`SetSource`, `ClearSource`, `SetGain`, `SetTap`,
`ClearTap`, at most 16 per block). Whatever a command replaces goes
back on a garbage ring and is dropped by the control thread; if that
ring is full the mixer keeps the object in a preallocated store, and if
that is full too it leaks and counts it rather than free it.
`openrecord-audio` keeps `#![forbid(unsafe_code)]`.

The rule is enforced by tests, not only stated: a counting global
allocator, armed per thread, fails `crates/audio/tests/no_alloc.rs`
and the live test if the real-time path allocates or frees.

### Sources

Each source has a `RingSink` on the device thread and a `SourceRuntime`
on the mixer:

- The sink copies a packet's samples into a sample ring, then pushes a
  mark (device position, capture time, frame count, flags). A packet
  that does not fit is dropped whole and counted as an overrun.
- The runtime **anchors** on the timeline: the input frame fed at the
  start of block `k` must have been captured at
  `pts_k + resampler delay`. Older frames are skipped; when the first
  available frame is later, silence is inserted before it (at most
  1 s). Marks flagged with a timestamp error are never used to anchor.
- Once anchored it reads in device order. A device-position jump of up
  to 100 ms is filled with silence (counted as `gap_frames`); a larger
  or backwards jump re-anchors (`resyncs`).
- A loopback stream receives no packets while nothing renders on its
  endpoint (WASAPI loopback reflects what the engine mixes). The
  source then outputs silence and counts **idle** blocks, not
  underruns, and re-anchors by timestamp when rendering resumes. An
  anchored capture source that runs dry counts underruns.
- Channels are mapped to stereo with fixed gains: unity front pair,
  −3 dB centre and surrounds on their side, LFE dropped, mono
  duplicated. A layout without a usable mask falls back to the usual
  layout for its channel count, or to the first two channels (logged).
- Sources not at 48 kHz go through rubato's `Async` sinc resampler
  (sinc length 128, oversampling 256, Blackman-Harris², linear
  interpolation, fixed output of one block). The ratio can be steered
  within ±1 %; ADR-0020 uses that for drift correction, which also
  sends 48 kHz sources through the resampler. With drift correction
  off, 48 kHz sources pass through bit-exact.
- Gain changes ramp linearly over one block.

### Control and hotplug

A pure state machine (`control/state.rs`) takes inputs with the time
and returns actions, so hours of hotplug are tested in microseconds:

- a source following the default endpoint switches when the
  **console** default of its flow changes (communications-only changes
  are ignored); the new stream is started before the old one stops;
- a lost stream (removed, disabled, invalidated) waits and retries with
  a backoff of 0.25, 0.5, 1, 2 then 5 s; any endpoint that appears
  retries at once;
- a format change of the endpoint in use reopens the stream;
- a failed switch keeps the running stream and is retried with the
  same backoff until it succeeds or is no longer needed;
- notifications lost to a full channel trigger a rescan of the
  defaults.

### Outputs

- **Taps.** `open_tap(TapId::Master | TapId::Track(1))` returns a
  bounded channel of `CapturedAudioFrame`: one frame per block, stereo
  interleaved `f32`, `Arc<[u8]>` little-endian, pts in 1/48000. The
  mixer writes each block to a 2 s ring per tap. The pump never drops
  a frame for a full channel: it holds it and stops reading the ring.
  Blocks lost to a ring overflow are replaced by silence and reported
  in `dropped_since_last`, so the timeline stays continuous. Until the
  routing graph (ADR-0021), track 1 is the master mix. *Amended by
  ADR-0021:* a tap may read any bus, track or destination node of the
  graph, in that node's channel layout; track 1 is whatever the graph
  routes to it (the Master bus by default).
- **Meters.** Per source and master (every input, bus, track and
  destination node since ADR-0021), per channel: peak (atomic
  `fetch_max` on the bits of a non-negative `f32`), RMS from monotonic
  fixed-point energy counters, clipped samples. Each reader keeps its
  own baseline, so readers never reset each other and the mixer never
  waits.
- **Metrics.** Snapshot of mixer, source, device and tap counters;
  the control thread logs them at debug level every 10 s.

### WASAPI backend

- **Enumeration** through the MMDevice API, reading only the friendly
  name and `PKEY_AudioEngine_DeviceFormat` with
  `OpenPropertyStore(STGM_READ)`. Endpoint ids are the MMDevice id
  strings. Microsoft documents them as unchanged across restarts and
  across unplugging and replugging a USB device, but changed by a
  driver upgrade or reinstall, so a remembered endpoint whose id is gone
  is matched by its friendly name when exactly one endpoint of that
  flow has it. `PKEY_AudioEndpoint_StableId` (Windows 11 24H2) would be
  more robust and is left for later.
- **Streams.** Shared mode, event-driven
  (`AUDCLNT_STREAMFLAGS_EVENTCALLBACK | NOPERSIST`, plus `LOOPBACK` on
  render endpoints), in the endpoint's mix format from `GetMixFormat`,
  with a 100 ms buffer and a periodicity of 0. The direction and state
  of the endpoint are checked before `Activate`, so a loopback request
  can never open a capture endpoint.
- **COM threading.** Every COM object stays on the thread that created
  it. A stream's device thread joins the multithreaded apartment (MTA),
  creates its client, reports the format, waits for its sink, runs,
  then releases everything; the notification client lives on its own
  thread; enumeration runs in place in the MTA, or on a short helper
  thread when the caller is in a single-threaded apartment (STA), such
  as a UI thread. The only `unsafe impl Send` is for kernel event
  handles.
- **Drain.** On each event the thread drains packets until
  `GetNextPacketSize` reports zero (a `GetBuffer` success code can mean
  "empty"), converts them into a scratch buffer sized from
  `GetBufferSize`, and splits a packet larger than that (none in the
  live run).
  A 200 ms wait timeout lets an idle loopback notice invalidation.
- **Clock.** `GetBuffer`'s QPC position (100 ns units) maps to the media
  clock with one offset measured when the stream starts, keeping the
  tightest of five bracketed reads. `SystemMediaClock` uses `Instant`,
  which is QPC on Windows, so the offset does not drift.
- **Ends.** `AUDCLNT_E_DEVICE_INVALIDATED` ends the stream as
  `DeviceLost`; the control thread reopens. The device thread stays
  promoted until the sink is told the stream ended, and only then
  releases anything.

## Options considered

### `cpal` instead of direct WASAPI bindings

- Pros: portable (WASAPI, CoreAudio, ALSA, JACK and others) and
  maintained. Version 0.18.2 passes a capture timestamp to input
  callbacks (`InputStreamTimestamp::capture`), opens a loopback stream
  when an input stream is built on a render endpoint, and follows the
  default device by activating the virtual default-device interface, so
  that Windows reroutes the stream itself.
- Cons: because Windows reroutes the default stream, the engine would
  not see a switch as an event, and could not count it, re-anchor or
  reopen in the new endpoint's mix format. The flow and state check
  that makes a loopback request unable to open a capture endpoint, the
  buffer size, `NOPERSIST` and the drain loop would not be ours. We did
  not check whether it exposes the device position used here to detect
  gaps.
- Not chosen for Windows. It remains a candidate for the Linux and
  macOS backends, behind the same ports.

### Locked queues or `crossbeam` channels on the real-time path

- Pros: already in the workspace.
- Cons: `crossbeam-channel` may allocate and park; a mutex can invert
  priority with a normal-priority thread.
- Chosen instead: `rtrb` 0.4 (MIT OR Apache-2.0): wait-free, fixed
  capacity, chunked reads and writes without copies or allocation.
  `crossbeam-channel` stays on the non-real-time side (taps, events).

### Resampling: own polyphase filter, libsamplerate, speexdsp, rubato

- Own filter: more code to validate. libsamplerate and speexdsp: C
  dependencies with a build step.
- Chosen: `rubato` 5.1 (MIT OR Apache-2.0), pure Rust, with an
  adjustable-ratio sinc resampler that writes into caller buffers
  without allocating (checked in its source and by `no_alloc.rs`). The
  FFT resampler feature is off.

### Single-threaded apartments for the audio threads

- An STA expects its thread to pump window messages for calls made
  into objects it owns; the device thread blocks in
  `WaitForMultipleObjects` and the notification thread on a channel, so
  neither could pump. The MTA has no such requirement.
- Chosen: the MTA on every thread the backend creates, with objects
  kept on their creating thread anyway, so no interface pointer is
  ever marshalled or shared.

### Polling instead of event-driven streams

- Polling every few milliseconds adds latency and wakes the CPU for
  nothing. Microsoft documents event-driven loopback clients as
  supported from Windows 10 version 1703; earlier versions deliver no
  events to them. Display capture already requires Windows 10 1903
  ([ADR-0008](0008-windows-display-capture.md)), which is later; on an
  older build the loopback stream would show only wait timeouts in the
  device counters.

### Timestamping on arrival instead of the device capture time

- Arrival time includes scheduling jitter of several milliseconds and
  hides lost packets. The device position and QPC time make gaps
  measurable and keep sources aligned with video.

### Keeping loopback alive by rendering silence

- A silent render stream would make an idle output deliver packets, but
  it creates a visible audio session on the user's device. The engine
  counts idle blocks instead and re-anchors by timestamp. Not
  implemented.

## Consequences

- Desktop audio is captured, resampled when needed, mixed and published
  on taps that the encode path (ADR-0022) can consume as
  `CapturedAudioFrame`s.
- Real-time safety is a tested property. A change that allocates on the
  mixer or device path fails `no_alloc.rs`.
- Device changes are followed without restarting the engine or breaking
  the tap timeline.
- Limitations:
  - no drift correction in this ADR: a source whose clock differs from
    the media clock slowly accumulates offset until a gap or re-anchor;
    ADR-0020 adds the correction;
  - the graph was fixed (every source to the master; track 1 = master)
    until ADR-0021, which replaces it with a compiled routing graph
    swapped at block boundaries; a plan without a graph still mixes
    this way;
  - microphones are supported by the backend and the engine but never
    opened by tests;
  - only Windows has a backend; elsewhere `UnsupportedBackend` lists no
    endpoint;
  - the first block after a source (re)anchors starts with silence up
    to the first available frame.
- Follow-up: ADR-0020 (drift correction, A/V sync); ADR-0021 (routing
  graph replacing the processor body); ADR-0022 (multitrack encoding
  and muxing from taps).

## Compliance and license notes

New crates in `Cargo.lock`, all accepted by `cargo deny check`
(`advisories ok, bans ok, licenses ok, sources ok`):

- `rtrb` 0.4.1 — MIT OR Apache-2.0;
- `rubato` 5.1.1 — MIT OR Apache-2.0, with `audioadapter` 5.0.0,
  `audioadapter-buffers` 5.2.0 and `audioadapter-sample` 5.2.0
  (MIT OR Apache-2.0), `audio-codec-algorithms` 0.8.1
  (0BSD OR Apache-2.0), `visibility` 0.1.1 (Zlib OR MIT OR Apache-2.0)
  and `windowfunctions` 0.1.1 (MIT);
- `windows` 0.101 and `windows-core` 0.101 (MIT OR Apache-2.0) become
  direct dependencies of `openrecord-audio-devices`; both were already
  in `Cargo.lock` at that version, so no new package entered it.
  `windows-core` is named for its `#[implement]` macro.

No SDK, header or binary was downloaded. Unsafe code is confined to
`crates/audio-devices/src/wasapi/` and the two test allocators, with a
`// SAFETY:` comment on every block.

## Verification

All on Windows 11 Pro 10.0.26300, rustc 1.100.1.

- `cargo test -p openrecord-audio`: unit tests for the rings
  (overrun of a full sample or mark ring, silent and malformed packets),
  the source runtime (anchoring, late data, gap fill and resync, idle
  loopback, capture underruns, timestamp errors, gain ramp, 44.1 kHz
  source), the resampler (44.1 and 96 kHz to 48 kHz: 1 kHz tone level
  within ±0.1 dB, and its bin more than 60 dB above the 1005 Hz bin;
  48 kHz bit-exact; ratio steering clamped to 1 %), channel maps, meters (full-scale sine
  reads −3.01 dB RMS, 0 dB peak), the tap pump and the control state
  machine (default switch, removal and return, invalidation, format
  change, failed-switch retry, rescans, backoff cap).
- `crates/audio/tests/engine_fake.rs`: the whole engine against a fake
  backend and simulated device clocks: the tone reaches the master tap
  at the expected level, the timeline stays continuous across a switch
  from a 48 kHz to a 44.1 kHz endpoint, a removal and return, an
  invalidation and a change to 96 kHz 5.1; gains, mutes, meters, tap
  closing and lost-notification rescans.
- `crates/audio/tests/no_alloc.rs`: after warm-up, 10,000 blocks with
  two sources (48 kHz stereo and 44.1 kHz 5.1), a gain ramp and a
  default switch that replaces a source on the mixer. Printed:
  `armed blocks: 10000, allocations: 0, deallocations: 0, tap frames:
  10300, mixer commands: 5, garbage deferred: 0, leaked: 0`. The test
  first checks that an armed allocation is counted.
- `cargo test -p openrecord-audio-devices`: wave-format parsing (float,
  PCM 16/24/24-in-32/32, rejected layouts) and sample conversion; the
  QPC-to-media-clock mapping within 1 ms; MMCSS promotion;
  `tests/wasapi_enumerate.rs` (read-only): ids stable across two
  enumerations, at most one console default per flow, loopback of an
  active capture endpoint refused with `WrongFlow` before activation,
  unknown ids `NotFound`, notifications register and unregister.
- Live, `tests/tests/wasapi_loopback_live.rs` (release, 5 s, default
  render endpoint in loopback through the engine). Packets flowed, so
  something had a render stream open on that endpoint, but every sample
  was zero (master peak −∞ dBFS); the level path is covered by the fake
  backend tests, not by this run:
  - mix format passed to `Initialize`: 48000 Hz, 2 channels, mask 0x3,
    Float32 (device format property: 48000 Hz, 2 channels, Int24);
    buffer 4800 frames (100 ms), device period 10 ms;
  - device thread: MMCSS on, 502 packets, 240,960 frames, 1
    discontinuity (the first packet), 0 silent, 0 timestamp errors,
    0 wait timeouts, 0 split packets;
  - packet interval at the sink: mean 10.00 ms, p50 10.04 ms, p99
    10.86 ms, max 11.25 ms;
  - capture-to-callback latency (media-clock time when the sink got
    the packet minus the capture time of its first frame, so it
    includes the packet's own 10 ms): mean 17.75 ms, p50 17.82 ms, p99
    18.86 ms, max 19.28 ms;
  - mixer: MMCSS on, 505 blocks, 0 late, worst lateness 0.79 ms; 503 tap
    frames received and dropped; 0 overruns, underruns, gaps, resyncs;
  - blocks filled by the source 502, expected 502 from the device
    frames (checks the clock mapping);
  - 0 allocations and 0 deallocations on the device thread (from its
    first packet) and the mixer thread (from its promotion).
- Not verified: Linux and macOS (no backend), microphones (never opened
  by design), hotplug on real hardware (covered by the fake backend
  only), runs longer than 100 s of simulated audio.

## References

- `IAudioClient::Initialize`:
  <https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudioclient-initialize>
- Loopback recording:
  <https://learn.microsoft.com/en-us/windows/win32/coreaudio/loopback-recording>
- `IAudioCaptureClient::GetBuffer`:
  <https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudiocaptureclient-getbuffer>
- `IMMNotificationClient`:
  <https://learn.microsoft.com/en-us/windows/win32/api/mmdeviceapi/nn-mmdeviceapi-immnotificationclient>
- `IMMDevice::Activate`:
  <https://learn.microsoft.com/en-us/windows/win32/api/mmdeviceapi/nf-mmdeviceapi-immdevice-activate>
- Endpoint ID strings:
  <https://learn.microsoft.com/en-us/windows/win32/coreaudio/endpoint-id-strings>
- `AvSetMmThreadCharacteristicsW`:
  <https://learn.microsoft.com/en-us/windows/win32/api/avrt/nf-avrt-avsetmmthreadcharacteristicsw>
- `WAVEFORMATEX` and `WAVEFORMATEXTENSIBLE`:
  <https://learn.microsoft.com/en-us/windows/win32/api/mmreg/ns-mmreg-waveformatex>,
  <https://learn.microsoft.com/en-us/windows/win32/api/mmreg/ns-mmreg-waveformatextensible>
- rubato 5.1.1 `Async`: <https://docs.rs/rubato/5.1.1/rubato/struct.Async.html>
- rtrb 0.4.1: <https://docs.rs/rtrb/0.4.1/rtrb/>
- cpal 0.18.2: <https://docs.rs/cpal/0.18.2/cpal/struct.InputStreamTimestamp.html>
  and `src/host/wasapi/device.rs` in its source
- Rust standard library, `std::thread::sleep` on Windows (high-resolution
  waitable timer, `Sleep` fallback):
  <https://github.com/rust-lang/rust/blob/master/library/std/src/sys/thread/windows.rs>
