# ADR-0201: WASAPI device periods and process loopback streams

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.10b (buffer size configuration) and 6.2c
  (per-application audio); ADR-0019 (WASAPI backend), ADR-0113 (buffer
  sizes are device periods), ADR-0137 (endpoint details and application
  sessions).
- **Code:** `crates/application/src/ports/audio/stream_request.rs`,
  `crates/audio-devices/src/period.rs`,
  `crates/audio-devices/src/app_audio.rs`,
  `crates/audio-devices/src/wasapi.rs`,
  `crates/audio-devices/src/wasapi/stream.rs`,
  `crates/audio-devices/src/wasapi/process_loopback.rs`,
  `crates/audio-devices/src/wasapi/os_build.rs`,
  `crates/audio-devices/tests/wasapi_streams_live.rs`,
  `crates/audio/src/files/backend.rs`.

## Context

ADR-0137 left two gaps. Every WASAPI stream was initialised with
`IAudioClient::Initialize`, periodicity 0 and a 100 ms buffer, so the
buffer size Settings checks against the endpoint's range was never
applied: the stream ran at whatever period the engine had. And
per-application audio was listed and described, but no process loopback
was activated, and `process_loopback_documented` was never called.

## Decision

### 1. A device period asked of a stream

`WasapiBackend::open_with_period(endpoint, mode, period)` opens a stream
at the period closest to the one asked. `period::plan_shared_init`
decides how, without platform code:

- No period asked: the classic initialisation, exactly as before.
- A capture stream on an endpoint whose `IAudioClient3` reports its
  engine periods (`GetSharedModeEnginePeriod`, read before `Initialize`):
  the period is moved to the mix rate, then to the closest one the
  engine takes (`BufferSizeRange::nearest`: a multiple of the
  fundamental period between the shortest and the longest, the shorter
  on a tie), and the client is initialised with
  `IAudioClient3::InitializeSharedAudioStream` and
  `AUDCLNT_STREAMFLAGS_EVENTCALLBACK`, the only stream flag Microsoft
  documents for that call (so `NOPERSIST` is not passed there).
- A loopback stream: the classic initialisation. `LOOPBACK` is not a
  documented flag of `InitializeSharedAudioStream`, and a loopback
  client reads the render engine at its own period.
- No `IAudioClient3`, or periods that make no usable range: the classic
  initialisation, at the engine's period.

When `InitializeSharedAudioStream` fails for any reason but a lost
device (`AUDCLNT_E_INVALID_DEVICE_PERIOD`,
`AUDCLNT_E_ENGINE_PERIODICITY_LOCKED`, an unsupported format, ...),
the client is released, a fresh one is activated and the classic
initialisation is used: a client whose initialisation failed is never
used again.

The stream's `StreamFormat::device_period` is the period it got: after
`InitializeSharedAudioStream`, `GetCurrentSharedModeEnginePeriod` (the
engine period is shared by every stream on the endpoint, so another
application may hold a shorter one); after the classic initialisation,
`GetDevicePeriod`'s default period, as before.

### 2. Process loopback streams

`WasapiBackend::open_application(source)` takes an application capture
source id (`wasapi-process:...`, ADR-0137), finds its process again
among the applications with audio sessions (by executable after a
restart, never another program that reused the id) and opens a process
loopback stream:

- `ActivateAudioInterfaceAsync` on `VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK`
  for `IAudioClient`, with a `VT_BLOB` `PROPVARIANT` holding the
  `AUDIOCLIENT_ACTIVATION_PARAMS` of `ProcessLoopbackTarget` (the
  process and its child processes included). The 12 bytes are owned by
  the completion handler, which the operation holds until it completes,
  so they outlive any read. The handler is an agile `#[implement]`
  object that only signals an event; the device thread waits for it for
  at most 5 s, then reads `GetActivateResult`.
- The virtual device has no mix format, so the client is initialised in
  a format this crate names: 48 kHz stereo 16-bit PCM
  (`app_audio::process_loopback_wave_format`), with
  `LOOPBACK | EVENTCALLBACK | AUTOCONVERTPCM` and a 100 ms buffer, as in
  Microsoft's application loopback sample (which asks for 44.1 kHz).
  `GetDevicePeriod` may fail on this device: the period is then reported
  as zero, "unknown".
- From there the stream is the same code as an endpoint stream: the
  same device thread, MMCSS promotion, real-time drain loop and stop.
  It is reported under the source id as its endpoint.

### 3. Through the device port

`AudioDeviceBackend` gains three methods with default bodies, so no
existing backend or caller changes:

- `open_stream(endpoint, mode, StreamRequest)`: the request carries the
  period wanted. The default ignores it and opens the stream with
  `open_loopback` or `open_capture`; the format says what the stream
  got either way. WASAPI calls `open_with_period`.
- `application_sources()` and `open_application(source)`: the default
  says the backend captures no application. WASAPI answers with the
  checked list and the process loopback.

The audio file backend, which wraps the device backend in the engine,
passes all three on (a file still opens in capture only).

### 4. The Windows build check

`app_audio::process_loopback_gate` calls `process_loopback_documented`:
per-application audio is offered from build 20348, the first Microsoft
documents `AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS` for, and never on a
build that could not be read. The backend reads the build once, at
construction, with `RtlGetVersion` (the real version whatever the
manifest says), through `os_build`; the platform crate reads it too, but
adapters do not depend on each other (ADR-0002). This takes two more
features of the existing `windows` dependency
(`Win32_System_LibraryLoader`, `Win32_System_SystemInformation`); no
dependency is added.

`WasapiBackend::application_sources` (the list to offer) and
`open_application` both check the build first, before any session is
listed or any client activated, and refuse with
`AudioDeviceError::Unsupported` and the reason in words.

## Options considered

### Asking for a period through `IAudioClient::Initialize`

- Pros: one initialisation path.
- Cons: in shared mode the periodicity must be 0 and the buffer
  duration is the endpoint buffer's capacity, not its period; it does
  not change the latency. Rejected.

### `IAudioClient3` for loopback streams too

- Pros: a loopback could follow the chosen period.
- Cons: `LOOPBACK` is not among the documented flags of
  `InitializeSharedAudioStream`; the render engine's period belongs to
  the render streams. Not done; a loopback runs at the engine's period.

### Taking the Windows build from the composition root

- Pros: one reader of the version in the application.
- Cons: `default_backend(clock)` would need another argument, and the
  backend could be built without one, offering nothing. The backend
  reads it itself; `windows_build()` says what it read.

## Consequences

- A chosen input buffer size can now reach the device, through the
  port's `open_stream`. Nothing passes one yet: the engine opens every
  stream with `open_loopback`/`open_capture` (no period), the source plan
  has no buffer field, and `AudioDeviceSettings::set_buffer_size` has no
  implementation outside the UI's test double. Those are the next steps.
- Per-application audio can be streamed on Windows through the port, but
  nothing in the app offers `application_sources` or opens one yet, and
  the engine's source plan has no application selector.
- The low-latency initialisation drops `NOPERSIST`, so the volume and
  mute of such a capture session may persist like any application's.
- On the `InitializeSharedAudioStream` path the endpoint buffer is sized
  from the period, not 100 ms, so the device thread has less room before
  the device reports a discontinuity; the drain loop is unchanged.

## Not verified

Nothing here was run on a real device. The two live tests that open
clients are ignored and were not run. Not verified:

- that `InitializeSharedAudioStream` accepts the planned periods on real
  capture endpoints, and what `GetCurrentSharedModeEnginePeriod` reports;
- that the fallback path recovers on a real refusal;
- that the process loopback activates, which formats it accepts (only
  the sample's 44.1 kHz 16-bit is documented), and that it delivers
  packets with valid capture times;
- which Windows builds support process loopback in practice (the port's
  comment says Windows 10 2004, build 19041; this code follows
  Microsoft's documented 20348).

## Evidence

- `crates/application/src/ports/audio/stream_request.rs`: the port's
  defaults (a request opens the stream as before; no application).
- `crates/audio/tests/audio_file_requests.rs`: over a backend that
  records its calls, the file backend passes a device stream's request
  (its 128-frame period) and the application calls (the source id) on,
  opens a file itself in capture and never as a loopback, and never
  sends a file to the devices.
- `crates/audio-devices/src/period.rs`: the planner (engine period asked
  for, closest period, another rate, no request, no `IAudioClient3`, an
  unusable range, loopback) and the fallback rule.
- `crates/audio-devices/src/app_audio.rs`: the gate, the offered list
  and the process loopback format read back by the parser.
- `crates/audio-devices/src/wasapi/os_build.rs`: the build is read.
- `crates/audio-devices/tests/wasapi_streams_live.rs`: an id that is not
  an application's is refused before anything is activated (runs); a
  capture stream at the shortest period and a process loopback (both
  ignored, not run).
