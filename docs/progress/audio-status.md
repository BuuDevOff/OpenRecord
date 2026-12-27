# Section 6, professional audio engine: where it stands

Read at `bcc56c22` on `main`, 2026-12-23. The rows say what the app does, the
decision record or the commit behind it, and what is left. They rest on
the notes of `TASK.md` section 6 and on the commits; no test was run again
for this page. Open boxes and what they wait for are in
[`release-review.md`](release-review.md), what only the owner can do in
[`../owner-checks.md`](../owner-checks.md).

The item by item audit that stood here until 2026-12-22, with its test
counts, stays in Git: `git show 4fd3d107:docs/progress/audio-status.md`.

The engine, its routing, its mixes and its screens are in the app. No
microphone was ever opened and nothing was heard on a real device: what is
open waits for the owner's ears and machine.

## 6.1 Tracks and routing

| Item | State | Evidence | Left |
|---|---|---|---|
| 6.1a to 6.1h Matrix, tracks, layouts, buses, sends | in the app, six stereo tracks by default | ADR-0021, ADR-0022, ADR-0081, ADR-0136, ADR-0182 | a look on screen |
| 6.1i, 6.1j Mixes per output | recording, stream, VOD track and a mix per channel, chosen in Settings > Audio; they cannot change while an output runs | ADR-0152, ADR-0181, ADR-0323, `a19dcf22` | a real server; past 16 audio taps on a pipeline every channel gets the stream mix, said in the log only |
| 6.1k, 6.1l Codecs per track | AAC, Opus, FLAC and PCM, checked against the container before the start | ADR-0310, `2de78d41`, `3450d461`, `e6cd0083` | nothing on Windows |
| 6.1n Sound against picture | every track starts and ends with the picture; the first and the last sounds were lost before | ADR-0340, `c2b34ece`, `d581e6e8` | an offset measured on hardware |
| 6.1q, 6.1r Solo, meters, recovery of every track | in the app; two soloed buses no longer hear each other | ADR-0074, `507f5b40` | nothing on Windows |
| 6.1t Editing software | files read by ffprobe and decoded by ffmpeg | `docs/architecture/multitrack-compatibility.md` | DaVinci Resolve, Premiere Pro, VLC |
| 6.1x Routing graph | every input, routing and output node of the specification is executed, the sound of a plugin last; of the processing nodes VST3 and CLAP are not ([node by node](#61x-node-by-node)) | ADR-0200, ADR-0323, ADR-0342, `0c275a23`, `4fab04e9`, `d2dc8ca0`, `48dc99a9`, `777a49eb`, `68c0bccd`; links before the effects and links duplicated alone, ADR-0352 | a listening check |
| 6.1y, 6.1z Patchbay, Simple and Advanced | in the app | ADR-0153, ADR-0169 | a look on screen |

## 6.2 to 6.11 Devices, mixer and effects

| Item | State | Evidence | Left |
|---|---|---|---|
| 6.2 Microphones, system, applications | added, delayed and removed in Settings > Audio > Sources; applications need Windows build 20348; a device lost during a recording or a stream is told | ADR-0323, `023bf550`, `8714e4f8`, `61de5d4b` | a microphone (6.2b) |
| 6.3, 6.4 Audio thread, rates, drift | no allocation or lock on the real-time path; each source delayed from 0 to 1000 ms | ADR-0019, ADR-0020, ADR-0155 | an effect that adds latency delays every track a little against the picture |
| 6.5, 6.6 Mixer, monitoring | strips, buses, and monitoring behind a feedback guard; what Desktop Audio would record twice is said; an edit works when it cannot be saved | ADR-0254, `913a62f2`, `d5ef097d`, `aa68e0da`, `c48d61d5` | a real playback device; the guard looks every 200 ms |
| 6.7 Effects | equaliser to reverb, with presets; a compressor can listen to another source | ADR-0071, `0c275a23` | a listening check |
| 6.8 VST3 and CLAP | evaluated, not built | ADR-0156 | nothing on Windows |
| 6.10 Hotplug, buffer sizes | each device's buffer size is chosen, kept and used | ADR-0285, `50f6cf6d`, `e9e3f971` | the live tests on real devices, a hotplug |
| 6.11 Long sessions | an hour of drift and 3 hours of memory on simulated devices | `TASK.md` 6.11 | an hour or more on real devices (6.11b) |

## 6.1x, node by node

Sections 3 and 4 of the
[specification](../specs/advanced-audio-routing-engine.md), read again on
2026-12-23 at `777a49eb`. "Executed" means a test runs the node in the
engine, over simulated devices; nothing was heard by ear. Test names
are of `crates/audio/tests` unless a path is given.

| Node | Executed | By | Test |
|---|---|---|---|
| Microphones, audio interfaces, virtual devices, capture cards | yes, all as a recording device of the system | `Capture` | `robustness::each_channel_and_each_source_stays_isolated` |
| System audio | yes | `DefaultLoopback`, `Loopback` | `engine_fake::desktop_audio_reaches_the_tap_and_follows_the_default_output` |
| Application, game, Discord, browser, music player | yes, all as one application | `Application` | `application_input` |
| Media files, music files | yes | `MediaFile`; a scene's file through its scene | `audio_file`, `scene_audio_file` |
| Network sources | yes, WAV over HTTP | `Network` | `network_input` |
| Plugin sources | yes, since `48dc99a9` | `Plugin` | `plugin_input`; `apps/desktop` `plugins_sound_tests` |
| Gain, fader, balance | yes | gain node, strips, balance node | `engine_fake::gains_mutes_and_meters`, `graph_swap` |
| Equalizer, compressor, limiter, gate, expander, noise suppression, reverb, delay | yes | the effect chain of any node, which runs every one of them alike | each measured in `effects` and `effects_chain`; chains in the mix in `effects_engine` and `no_alloc` |
| Channel splitter and merger, mono to stereo and back | yes | channel map nodes; the engine's splitter and merger kinds, which no menu creates | `graph_swap`, `node_kinds_latency::a_merger_and_a_splitter_move_channels_bit_for_bit` |
| Sample-rate conversion | yes, on every source, not a node to place | the source's resampler | `audio_file::files_at_other_rates_are_resampled_to_the_engine_rate`, `robustness` |
| VST3 and CLAP | **no** ("where supported") | evaluated, not built (ADR-0156) | none |
| Buses, submixes, groups, master, monitoring buses | yes | one bus node, five roles | `routing_scenarios`, `output_mixes`, `monitor_output` |
| Aux sends | yes | links into an aux bus | `sends` |
| Splitters, mergers of signals | yes | several links out of a node, or into one | `graph_swap`, `node_kinds_latency` |
| Sidechain inputs, conditional nodes | yes; the app tells the engine when it records or is live | their own nodes | `routing_nodes`; `apps/desktop` `recording/conditions_tests` |
| Recording, streaming and VOD tracks, independent destinations | yes | track nodes, and a mix per destination | `output_mixes`, `routing_scenarios`; `crates/streaming` `multitrack_audio` |
| Physical and virtual outputs, headphones | yes, a virtual one as a virtual cable of the system | `Output` buses, the monitor output | `device_outputs`, `monitor_output` |
| Replay buffer tracks | yes, the recording's own tracks | the replay | `crates/application` `replay_tests::a_replay_holds_the_recorded_audio_tracks_beside_the_video` |

Of section 4, the engine side: several links per port, gain and mute per
link, mono, stereo and 5.1, left and right apart, and links that read a
strip before its effects, before its fader or after it are executed
(`graph_swap`, `sends`, `routing_scenarios`, `pre_effects`). A loop, a layout
that does not fit and a missing node are refused before the mixer sees
them, and the running graph plays on (`graph_validation`,
`graph_swap::an_invalid_plan_is_refused_before_it_reaches_the_mixer`). The
mixing thread allocates nothing (`no_alloc`, `node_kinds_no_alloc`); a
plugin's sound comes over the ring the other sources use.

The last two points of section 4 came with ADR-0352 (proposed):

- **Pre- and post-effects routing.** A link reads before the effects, from
  the link menu, P or a strip's send button. The sound is the device's bit
  for bit, and it waits for the processed one where the two meet
  (`pre_effects`; `apps/desktop` `recording/sound_tests/pre_effects`, in a
  recorded file).
- **Duplicating a connection** alone, from the link menu or Ctrl+D. The
  copy reads another point of the source, since two equal links would only
  add 6 dB: up to three links join two nodes, one per point, each with its
  own gain and mute. Drawing a second link is still refused, and says so.

## Never run

- A microphone, a playback device or a real application's sound in the
  app, and any listening check.
- A mix per channel or a VOD track at a real server.
- A recording opened in DaVinci Resolve, Premiere Pro or VLC.
