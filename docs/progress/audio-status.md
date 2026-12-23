# Section 6, professional audio engine: where it stands

Read at `4fd3d107` on `main`, 2026-12-23. The rows say what the app does, the
decision record or the commit behind it, and what is left. They rest on
the notes of `TASK.md` section 6 and on the commits; no test was run again
for this page. Open boxes and what they wait for are in
[`release-review.md`](release-review.md), what only the owner can do in
[`../owner-checks.md`](../owner-checks.md).

The item by item audit that stood here until 2026-12-22, with its test
counts, stays in Git: `git show 4fd3d107:docs/progress/audio-status.md`.

The engine, its routing, its mixes and its screens are in the app. No
microphone was ever opened and nothing was heard on a real device: what is
open waits for the owner's ears and machine, apart from 6.1x, whose code
landed after its note.

## 6.1 Tracks and routing

| Item | State | Evidence | Left |
|---|---|---|---|
| 6.1a to 6.1h Matrix, tracks, layouts, buses, sends | in the app, six stereo tracks by default | ADR-0021, ADR-0022, ADR-0081, ADR-0136, ADR-0182 | a look on screen |
| 6.1i, 6.1j Mixes per output | recording, stream, VOD track and a mix per channel, chosen in Settings > Audio; they cannot change while an output runs | ADR-0152, ADR-0181, ADR-0323, `a19dcf22` | a real server; past 16 audio taps on a pipeline every channel gets the stream mix, said in the log only |
| 6.1k, 6.1l Codecs per track | AAC, Opus, FLAC and PCM, checked against the container before the start | ADR-0310, `2de78d41`, `3450d461`, `e6cd0083` | nothing on Windows |
| 6.1n Sound against picture | every track starts and ends with the picture; the first and the last sounds were lost before | ADR-0340, `c2b34ece`, `d581e6e8` | an offset measured on hardware |
| 6.1q, 6.1r Solo, meters, recovery of every track | in the app; two soloed buses no longer hear each other | ADR-0074, `507f5b40` | nothing on Windows |
| 6.1t Editing software | files read by ffprobe and decoded by ffmpeg | `docs/architecture/multitrack-compatibility.md` | DaVinci Resolve, Premiere Pro, VLC |
| 6.1x Routing graph | keyed and conditional nodes, network inputs and device outputs are in the document, the editor and the engine | ADR-0200, ADR-0323, `0c275a23`, `4fab04e9`, `d2dc8ca0` | a listening check |
| 6.1y, 6.1z Patchbay, Simple and Advanced | in the app | ADR-0153, ADR-0169 | a look on screen |

## 6.2 to 6.11 Devices, mixer and effects

| Item | State | Evidence | Left |
|---|---|---|---|
| 6.2 Microphones, system, applications | added, delayed and removed in Settings > Audio > Sources; applications need Windows build 20348 | ADR-0323, `023bf550`, `8714e4f8` | a microphone (6.2b) |
| 6.3, 6.4 Audio thread, rates, drift | no allocation or lock on the real-time path; each source delayed from 0 to 1000 ms | ADR-0019, ADR-0020, ADR-0155 | an effect that adds latency delays every track a little against the picture |
| 6.5, 6.6 Mixer, monitoring | strips, buses, and monitoring behind a feedback guard | ADR-0254, `913a62f2`, `d5ef097d` | a real playback device; the guard looks every 200 ms |
| 6.7 Effects | equaliser to reverb, with presets; a compressor can listen to another source | ADR-0071, `0c275a23` | a listening check |
| 6.8 VST3 and CLAP | evaluated, not built | ADR-0156 | nothing on Windows |
| 6.10 Hotplug, buffer sizes | each device's buffer size is chosen, kept and used | ADR-0285, `50f6cf6d`, `e9e3f971` | the live tests on real devices, a hotplug |
| 6.11 Long sessions | an hour of drift and 3 hours of memory on simulated devices | `TASK.md` 6.11 | an hour or more on real devices (6.11b) |

## Never run

- A microphone, a playback device or a real application's sound in the
  app, and any listening check.
- A mix per channel or a VOD track at a real server.
- A recording opened in DaVinci Resolve, Premiere Pro or VLC.
