# ADR-0387: Core Audio devices and process taps

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** ADR-0019 (audio engine and device backends), ADR-0199 (playback),
  ADR-0201 (device periods and process loopback), ADR-0323 (applications as
  inputs).
- **Code:** `crates/audio-devices/src/coreaudio.rs`, `coreaudio/`,
  `mac_audio.rs`.

## Context

macOS had no audio device backend: no microphone, no sound of the computer, no
monitoring. Until macOS 14, recording what the computer plays needed a driver
such as BlackHole. macOS 14.4 documents process taps, which need none.

## Decision

1. **An endpoint is a device's identifier and a direction**
   (`coreaudio-input:<uid>`, `coreaudio-output:<uid>`), because a headset is one
   device with both. macOS has one default per direction, given for every role.
2. **Inputs are read by an I/O procedure on the device,** with its output side
   off. A period asked for is the application's own buffer size on that device,
   given back when the stream closes. No rate, volume or default is changed.
3. **Playback is Apple's output unit,** which converts the rate. Its input side
   stays off, so playing on a headset does not open its microphone. Channels
   the device lacks are folded down by the backend.
4. **What an output plays, and what an application plays, are process taps** read
   through a private aggregate device that holds the tap alone. They are used
   from macOS 14.4 and found at run time; below, the refusal says which macOS is
   needed.
5. **An application is its bundle, not a process:** a browser plays through
   helpers. Its source is `coreaudio-process:<name>`; a process that starts later
   joins the tap while it runs, and the stream ends with the last one.
6. **The device of a tap starts on its own thread.** `AudioDeviceStart` returned
   only after one to three minutes, with a time-out, on machines where nobody
   could answer macOS: on the caller's thread the engine would wait too.
7. **A refused microphone is said, with where to allow it.** Before the first
   answer macOS is made to ask, the open fails with that reason, and the engine's
   usual retries open the stream once it is allowed. macOS has no call that tells
   whether taps are allowed.
8. **The callback shares its sink through a gate it only tries:** it never waits,
   and the threads that end a stream wait for it. A stream ends as lost when its
   device goes away or changes rate or channels, and the engine opens it again.
9. **Threads of the engine get the time-constraint policy;** Core Audio's own
   threads already have it.

## Consequences

- The application's `Info.plist` must have `NSMicrophoneUsageDescription` and
  `NSAudioCaptureUsageDescription`. Without the first, the backend refuses the
  microphone rather than let macOS end the program; without the second, macOS
  gives no sound of the computer.
- A refused tap is silence or a stream that ends, not a clear refusal.
- An output with several streams is recorded from its first one.
- Two applications with the same name are one.

## Alternatives considered

- **ScreenCaptureKit's audio:** macOS 13, but it asks for the right to record the
  screen, and does not give one output device.
- **A driver such as BlackHole:** to install, and GPL.
- **`cpal`:** another abstraction over the same calls, beside the port's own.
- **An aggregate that holds the output device too:** a headset's microphone would
  be opened with it.

## Verification

On GitHub's `macos-latest` (macOS 26.7, arm64) and `macos-15-intel` (macOS 15.8),
with their virtual and null devices: listing, every input at a steady rate with
its times on the media clock, a period taken and given back, every output fed in
three formats, a rate change that ends the stream and is notified, and the
time-constraint policy read back from the system.

Taps open and give their format there, but macOS asks for the permission
(`AUTHREQ_PROMPTING` for `kTCCServiceAudioCapture` in its log) and nobody answers:
no sound was ever recorded through one. The stream of an application was seen to
end with the application.

Not verified: any sound from a microphone (the runners' inputs are silent), the
sound of a tap, an application's processes that change, devices plugged in and
out, and macOS below 15.
