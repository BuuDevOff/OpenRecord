# ADR-0137: WASAPI endpoint details and application audio sessions

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.10b (buffer size configuration, monitoring
  latency and feedback prevention) and 6.2c (per-application audio);
  ADR-0019 (WASAPI backend), ADR-0113 (endpoint details, buffer sizes
  and feedback prevention).
- **Code:** `crates/audio-devices/src/details.rs`,
  `crates/audio-devices/src/wasapi/details.rs`,
  `crates/audio-devices/src/app_audio.rs`,
  `crates/audio-devices/src/wasapi/sessions.rs`,
  `crates/audio-devices/tests/wasapi_details_live.rs`.

## Context

ADR-0113 added `AudioDeviceBackend::endpoint_details` (the buffer sizes
an endpoint accepts and the physical device it belongs to) and left
WASAPI on the default, which knows neither. Without them the monitor
check refuses every explicit buffer size on Windows and cannot match a
microphone with the speakers of the same device.

Per-application audio (6.2c) needs two things before any capture: the
list of applications that play sound, and a description of the capture
source the user picks.

Neither may open a stream: these are read when the user looks at a
list, and opening a stream on a microphone turns on the privacy
indicator.

## Decision

### 1. Endpoint details

- **Physical device:** the endpoint's container id,
  `PKEY_Device_ContainerId` (`VT_CLSID`), read from the property store
  with `STGM_READ`, written as a lowercase GUID in braces. The nil GUID
  gives none. Endpoints built into the computer may share the
  computer's own container and then count as one physical device; the
  feedback guard then treats an onboard microphone and onboard speakers
  as one device, which is the case it exists for.
- **Buffer range** (active endpoints only): the endpoint's
  `IAudioClient` is activated and `GetMixFormat` read, then
  `IAudioClient3::GetSharedModeEnginePeriod` at that format gives the
  default, fundamental, shortest and longest periods in frames. The
  fundamental period is the step; the edges are moved onto multiples of
  it. Without `IAudioClient3`, `IAudioClient::GetDevicePeriod` gives the
  default period alone, a range of one size. The client is never
  initialised and is released at once.
- A disabled or unplugged endpoint keeps its physical device and has no
  range. Only an id the system does not know, or one no longer present,
  is `NotFound`.

### 2. Application sessions

`WasapiBackend::applications` activates `IAudioSessionManager2` on every
active render endpoint, lists its sessions and groups them by process
(`app_audio::group_sessions`). The system sounds session, process 0,
expired sessions and this process (whose capture would feed back) are
left out. A session spanning several processes
(`AUDCLNT_S_NO_SINGLE_PROCESS`) is flagged and counted under the process
that created it. Only the executable's file name is kept: the full path
names the user's folders and is neither stored nor logged.

### 3. Application capture source

`app_audio::application_source` describes an application as an
`AudioSourceKind::Application` source with the id
`wasapi-process:<include|exclude>:<pid>[:<executable>]`
(`ApplicationSourceId`), which reads back. A process id does not survive
a restart and may be reused by another program, so
`ApplicationSourceId::resolve` uses the saved id only while that process
still runs the saved executable; otherwise it finds the executable among
the running applications (a playing one first, then the lowest id). An
id without an executable is used only while its process is listed.

The capture itself will be a process loopback:
`ActivateAudioInterfaceAsync` on `VAD\Process_Loopback` with the
`AUDIOCLIENT_ACTIVATION_PARAMS` that
`ProcessLoopbackTarget::activation_params` lays out (checked byte for
byte against the Windows structure). The client passes its own format to
`Initialize`: Microsoft's sample asks for 44.1 kHz 16-bit stereo with
`AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM` and notes that `GetMixFormat` may
be used instead. The source declares the format this crate will ask,
48 kHz stereo, not a device format; which formats are accepted is not
verified. Microsoft documents the parameters from
Windows 10 build 20348; the port comment says Windows 10 2004
(build 19041). Which builds work is not verified.

## Consequences

- The monitor check (ADR-0113) gets real ranges and physical devices on
  Windows, read without a stream.
- The reported range is what the engine accepts, but the stream still
  initialises with periodicity 0 and a 100 ms buffer (ADR-0019): no
  stream asks for a period other than the default yet. Using a range
  needs `IAudioClient3::InitializeSharedAudioStream` in `stream.rs`.
- Reading the range activates an audio client on capture endpoints too.
  Whether that alone lights the microphone indicator is not verified.
- Nothing calls `applications` or stores a source id yet, no process
  loopback is activated or streamed, and there is no check of the
  Windows build.
- Nothing here was read on real hardware. The live tests are ignored
  and were not run.

## Evidence

- `crates/audio-devices/src/details.rs`: container ids, engine periods
  to ranges (edges moved onto the step, a single period, unusable
  periods), and the default device period alone.
- `crates/audio-devices/src/app_audio.rs`: grouping by process, the
  sessions left out, file names only, finding a saved executable, the
  activation parameters, source ids and the source description.
- `crates/audio-devices/src/wasapi/sessions.rs`: the activation
  parameters match `AUDIOCLIENT_ACTIVATION_PARAMS` in memory.
- `crates/audio-devices/tests/wasapi_details_live.rs`: ignored, for a
  run on real hardware.
