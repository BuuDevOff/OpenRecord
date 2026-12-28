# ADR-0384: Linux audio over the PulseAudio protocol, spoken directly

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** ADR-0019 (real-time audio engine), ADR-0020 (synchronization
  and drift), ADR-0201 (capture periods), ADR-0323 (applications as inputs).
- **Code:** `crates/audio-devices/src/pulse.rs`, `crates/audio-devices/src/pulse/`,
  `crates/audio-devices/src/realtime.rs`, `crates/audio-devices/src/realtime/`.
- **Supersedes / superseded by:** —

## Context

The engine reads devices through `AudioDeviceBackend`, which only Windows had
(TASK.md 6.2c). On Linux nearly every desktop runs PipeWire or PulseAudio. Both
answer the PulseAudio native protocol: PipeWire through its `pipewire-pulse`
service, which desktops install so that existing programs keep working.

The program has to start on a computer without a sound server, and to find the
server when it comes. No LGPL code may be linked in.

## Options

| Option | For | Against |
|--------|-----|---------|
| `libpulse`, linked or loaded at run time | The reference client | LGPL system library, C callbacks and its own threads and locks, a binding or our own FFI |
| `libpipewire`, loaded at run time | Native graph, exact times, per-node capture | No PulseAudio; its interface is C macros and inline functions, which a loader cannot take; the binding needs its headers to build |
| `pulseaudio` crate as a whole | Pure Rust, MIT | One shared thread for all streams, which locks and allocates; not made for real time |
| **Its message types only, on our own connections** | Pure Rust, MIT, no system library, both servers, one thread per stream as with WASAPI | We keep the connection and the stream logic; what the protocol does not say, we do not know |

## Decision

1. **Speak the protocol directly.** `openrecord-audio-devices` uses the
   `protocol` module of the `pulseaudio` crate (MIT) to write and read
   messages. The connection, the buffers and the streams are ours. `rustix` and
   `libc`, already in the build, give `poll`, `eventfd`, `pidfd` and the
   scheduling calls.
2. **One connection per call and per stream.** Nothing is shared or kept, so a
   server that starts, or starts again, is found by the next call. While none
   runs, calls fail with `Unsupported` and a sentence that says what to start.
   Subscriptions stay, look for the server every two seconds, and report its
   devices as added.
3. **Endpoints are outputs and inputs**, `sink:<name>` and `source:<name>`. A
   monitor is not listed as an input: it is the loopback of its output.
4. **Streams are 32-bit floats at the rate of the device**, may not be moved to
   another device, and end with it. PipeWire 1.4 keeps the streams of a device
   that is gone, so each stream also listens for the removal of its own. The
   default period is 512 frames at the usual rates: PipeWire runs its graph at
   the power of two below what is asked, and 10 ms would double its work. Their
   volume is 100 % whatever a volume control remembered; no volume, default or
   format of the system is changed.
5. **Capture times come from the latency the server reports**, asked right
   after sound came in, averaged, and read on the media clock. Answers far from
   the average move the times only once they agreed for 400 ms, because a busy
   server gives late figures. A stop of the device is counted in the position of
   the next packet, which is marked as a discontinuity.
6. **An application is the streams its process plays**, and those of the
   processes it started. Each is recorded alone (`direct_on_input`) and they are
   mixed on one timeline, 48 kHz stereo, with silence while nothing plays. The
   stream ends when the process exits. A process id is trusted only if that
   process runs the program named, because a sandbox gives ids of its own.
7. **Playback holds 20 ms** and grows by 10 ms, up to 60 ms, each time the
   server says it ran out of sound.
8. **Real-time priority** is asked of the kernel (`SCHED_RR`), then of
   RealtimeKit over a D-Bus call written by hand, because the D-Bus crate in the
   build is asynchronous. RealtimeKit requires a limit past which the kernel
   ends the process; a handler of its first warning gives the usual priority
   back to every audio thread instead. When neither accepts, threads keep their
   usual priority.

## Consequences

- Nothing to install on a desktop with PipeWire or PulseAudio, and nothing
  missing at start without them. A computer with ALSA or JACK alone has no sound
  in Open Record.
- What PipeWire knows and the protocol does not say is lost. It tells how much
  was recorded but not how long ago, and a monitor is one cycle of its graph
  behind the stream that plays: an application and the whole output can be one
  cycle apart, 11 ms at the period asked for here.
- PulseAudio's monitor of an output whose volume is applied in software is
  recorded after that volume: a quiet output is a quiet recording. An
  application is recorded before it.
- A sandboxed application is known by its connection only, so sound played by
  another process of the sandbox is a second application.
- More than 16 streams of one application at once are not heard.
- Endpoint formats are those the server mixes at; a change is not reported,
  since the server converts for the streams already open.
