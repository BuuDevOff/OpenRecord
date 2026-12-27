# Third-party audio plugins: VST3 and CLAP

An evaluation of hosting VST3 and CLAP audio effects in Open Record:
licensing, crash isolation, the audio path between processes, plugin
scanning, latency compensation, and what V1 should ship. It answers the
item of `TASK.md` section 6 "Evaluate VST3 and CLAP hosting, licensing,
plugin scanning, crash isolation and latency compensation" and open
question 8 of ADR-0021.

Decision record: [ADR-0156](../adr/0156-third-party-audio-plugins-out-of-process.md)
(proposed). It builds on
[ADR-0064](../adr/0064-plugin-abi-manifest-capabilities-and-isolation.md)
(media plugins as separate processes, a pipe and shared memory rings,
one block behind),
[ADR-0016](../adr/0016-virtual-camera.md) (the shared memory ring rules),
[ADR-0019](../adr/0019-real-time-audio-engine-and-threading.md) (the
real-time rules),
[ADR-0020](../adr/0020-audio-video-sync-and-drift-correction.md) (sources
on the media clock),
[ADR-0021](../adr/0021-audio-routing-model-and-graph-engine.md) (the
graph),
[ADR-0071](../adr/0071-real-time-audio-effects.md) (effect chains and a
latency that does not move) and
[ADR-0113](../adr/0113-monitor-buffers-latency-and-feedback-prevention.md)
(monitoring latency).

**Status of this document.** Nothing here hosts a plugin. No SDK, header
or plugin was downloaded or read for it: the licence statements below
are what the author knows of each SDK, and **every one of them is to be
checked by the owner against the official text** before any code that
depends on it is written. The only code that came with this evaluation
is the latency compensation planner
(`crates/application/src/services/audio_plan/latency.rs`), which the
engine does not run yet.

## 1. Formats

| Format | What it is | Considered |
|---|---|---|
| CLAP | A C ABI (headers only) for audio plugins, with extensions (audio ports, parameters, latency, state, GUI, thread pool) | yes |
| VST3 | Steinberg's C++ COM-like interfaces (`IComponent`, `IAudioProcessor`, `IEditController`, `IPlugView`) | yes |
| VST2 | Steinberg's earlier C ABI | no: Steinberg stopped licensing its SDK to new hosts years ago (to be checked by the owner against the official text) |
| AU | Apple Audio Units | later, with a macOS port |
| LV2 | Linux plugin standard | later, with a Linux port |

Both considered formats load a native library (a `.clap` file, a
`.vst3` bundle) into the process that hosts them, run their processing
on a thread the host gives them, and open their editor in a window the
host parents.

## 2. Licensing

Each statement in this section is to be checked by the owner against
the official text.

The project's own constraints come first:

- Open Record's licence (`LICENSE`) is a source-available draft, not an
  OSI licence, and `deny.toml` allows MIT, Apache-2.0 (with or without
  the LLVM exception), BSD-2/3-Clause, ISC, Zlib, Unicode-3.0, CC0-1.0
  and MPL-2.0 only. Anything under the GPL is out, whatever the format.
- No new crates.io dependency may be added without a review; none was
  added for this evaluation.

| Item | Licence as the author knows it (to be checked by the owner against the official text) | Consequence |
|---|---|---|
| CLAP headers (the `free-audio/clap` repository) | MIT | Usable. The headers are plain C; the ABI can be written by hand in Rust with the MIT notice in `NOTICE`, no crate needed. |
| CLAP helpers (`clap-helpers`) | MIT | Not needed by a host written in Rust. |
| VST3 SDK up to 3.7.x | Dual: GPLv3, or Steinberg's proprietary VST 3 licence agreement | The GPLv3 branch is excluded by `deny.toml`; the proprietary branch would need the owner to accept Steinberg's agreement. |
| VST3 SDK from 3.8 (announced in 2025) | MIT, as the author recalls Steinberg's announcement | If confirmed, the interfaces can be used like CLAP's. The recommendation below does not depend on it. |
| "VST" name and logo | Steinberg trademarks, under separate usage guidelines or a trademark agreement, independent of the SDK's licence | Showing "VST3" in the interface, the documentation or marketing may need Steinberg's agreement even under an MIT SDK. |
| ASIO SDK | Steinberg's own terms (a dual licence including GPLv3 was announced in 2025, as the author recalls) | Not needed: Open Record uses WASAPI (ADR-0019). Not evaluated further. |
| `clap-sys` crate | MIT OR Apache-2.0 | Allowed by `deny.toml`, but a new dependency; hand-written bindings are preferred. |
| `clack` (host and plugin crates) | MIT OR Apache-2.0; publication on crates.io uncertain | Same. |
| `vst3-sys` crate | GPL-3.0 | Excluded. |
| `vst3` crate (bindings generated from the SDK headers) | Follows the SDK; to be checked | Only after the SDK's MIT licence is confirmed. |
| Each plugin | Its vendor's end-user licence; some use copy protection that checks the host process | Open Record never ships third-party plugins; the user installs and licenses them. A bridge process with Open Record's name may be refused by a copy protection scheme: to be tried with real plugins. |

## 3. Crash isolation: plugins run out of process

A plugin is third-party native code. In process, a crash, a hang, a
heap corruption or a blocking call on the audio thread stops the mixer,
and with it every recording and stream. ADR-0064 already rules that
Open Record never loads a plugin's native library into its own process.
VST3 and CLAP plugins follow that rule.

### The bridge

A first-party executable, `openrecord-plugin-bridge`, built from this
repository, signed and shipped with Open Record, loads one plugin
library and speaks ADR-0064's media protocol to the host. The plugin's
binary is not an Open Record package and carries no signature Open
Record checks; the bridge is the signed part.

- **One process per plugin instance.** A crash takes one effect with
  it. A process costs a few megabytes beyond the plugin itself; sharing
  a process between instances of one plugin is a later optimisation,
  with the crash cost it brings stated.
- **64-bit only.** No 32-bit bridge.
- **Containment** as ADR-0064 decides for media plugins: a job object
  with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` and memory limits, a cleared
  environment, no inherited handle beyond the pipe and the section. It
  is **not a sandbox**: the plugin runs with the user's rights, reads
  and writes the user's files and reaches the network, as it would in
  any other host.
- **Consent.** Plugins are code the user chose to install, so Open
  Record does not vet them; it asks once per plugin before its first
  load (vendor and name from the scan, never its path in a log), and a
  plugin that faults is quarantined as ADR-0064 decides (restarts after
  1, 5 and 30 seconds, quarantine at the fourth fault in 10 minutes). A
  fault never stops a recording or a stream.
- **Threads in the bridge.** The bridge's audio thread (MMCSS "Pro
  Audio", as the engine's) runs the plugin's process call. Its main
  thread runs a message loop: plugin editors, CLAP's main-thread
  callbacks and VST3's `IEditController` belong there.
- **Crate.** The bridge needs `unsafe` for the plugin ABI, job objects
  and section mapping, so it lives in its own binary and in the adapter
  crate ADR-0064 plans for media plugins (`openrecord-plugin-process`);
  `openrecord-audio` and `openrecord-plugins` keep
  `#![forbid(unsafe_code)]`.

### The audio path between processes

The mixer thread may never wait for another process. The path keeps
ADR-0064's "one block behind" rule and makes its timing exact.

Per plugin instance, Open Record creates one section (current user
only, no `Global\` name, pages touched at creation so the real-time
thread never faults one in):

```text
header   magic, protocol version, channels, block frames (480),
         sample rate (48000), reported latency, heartbeat,
         host_seq (written by the mixer), plugin_seq (written by the
         bridge), miss counter
input    K slots x channels x 480 f32, planar      (K = 3)
output   K slots x channels x 480 f32, planar
events   a bounded single-producer single-consumer ring of fixed-size
         parameter events with a sample offset in the block
```

For engine block `n`, in the node's effect chain on the mixer thread:

1. copy the node's pre-fader block into input slot `n mod K`, then
   store `host_seq = n` with release ordering;
2. if `plugin_seq >= n - 1` (acquire), copy output slot `(n - 1) mod K`
   into the block: the plugin's processed block `n - 1`;
3. otherwise count a miss and output the dry block `n - 1` delayed by
   the plugin's reported latency, from a host-side delay line of
   `latency + 480` samples per channel; a short crossfade (as ADR-0071's
   bypass) joins a missed block to its neighbours.

The bridge's audio thread sleeps to the same media-clock deadlines as
the mixer, offset by a fraction of a block, reads `host_seq`, processes
the new input slot with exactly 480 frames and publishes `plugin_seq`.
The mixer makes no system call: no event, no pipe write, no lock.
Waking the bridge with an auto-reset event instead (a non-blocking
system call from the mixer) is the alternative to measure if polling
misses too many deadlines.

Whatever happens (a hit, a miss, a crash, a bypass), the node's output
is its input delayed by exactly **plugin latency + 480 samples**: the
dry path goes through the same delay. This is ADR-0071's rule of a
latency that does not move, applied across processes, so a running
recording stays in sync when a plugin misses or dies.

**Crashes and hangs** are seen by the control side: the process exits,
or the heartbeat in the header has not moved for 2 seconds. The node
keeps passing the dry signal through its delay line; the restarted
bridge gets the plugin's last saved state (asked for on the control
pipe after each edit and at most every few seconds, off the real-time
thread) and its output fades back in once its latency has passed.

**Parameters** changed by the user go to the bridge on the control
pipe. Changes the mixer makes in time (automation, later) go through
the events ring with their sample offset. The plugin's state (CLAP
`state`, VST3 `getState`) is stored in the routing document as an
opaque, size-capped blob, read as untrusted: a new routing format
version when it comes.

**Fixed format.** The engine runs at 48 kHz in blocks of 480 frames, so
each plugin is activated at 48 kHz with a fixed block of 480 frames (CLAP
`activate` with minimum and maximum 480; VST3 `setupProcessing` with
`maxSamplesPerBlock` 480 and 32-bit float). Channel layouts follow the
node's (mono, stereo; 5.1 and 7.1 only where the plugin declares them).

## 4. Scanning, in a separate process, with a cache

Loading a plugin to learn what it is runs its code, so a scan can crash
or hang. Scanning is therefore done by the bridge too:
`openrecord-plugin-bridge --scan` with one plugin file, one process per
file, a time limit per file (10 seconds to start with, tuned on real
plugins), and its answer on standard output, capped in size and parsed
as untrusted (unknown keys refused, strings bounded).

- **Where:** the standard folders of each format (for CLAP on Windows,
  `%COMMONPROGRAMFILES%\CLAP` and the user's own CLAP folder, plus the
  `CLAP_PATH` variable; for VST3, `%COMMONPROGRAMFILES%\VST3` with
  `.vst3` bundles), and folders the user adds. The exact folders are to
  be checked against each format's documentation.
- **What is kept:** for each plugin in a file (one CLAP file or VST3
  module can hold several), its format, identifier, name, vendor,
  version, category, audio ports and whether it has an editor; never
  its path in a log or an error.
- **Cache:** `audio-plugins.json` in the configuration folder, written
  atomically, versioned like the other stores; each file keyed by its
  path, size and modification time, so a startup scan only loads files
  that changed, in the background, never blocking the interface or the
  engine.
- **Failures** are cached too: a file that crashed or timed out is not
  loaded again until it changes or the user asks for a rescan; the scan
  shows it with the reason.
- VST3 bundles may carry a `moduleinfo.json` that describes them
  without loading the library (to be checked against the SDK's
  documentation): when present, it is read instead of loading.

## 5. Latency compensation

A plugin reports its latency (CLAP's `latency` extension, VST3's
`IAudioProcessor::getLatencySamples`). Out of process it adds one
block, so its node's own latency is **plugin latency + 480**, plus the
latency of the built-in effects of the same chain.

Where two paths with different latencies meet, the faster one must
wait, or a bus comb-filters a voice sent both processed and dry, and two
recorded tracks drift apart. The planner,
`services::audio_plan::latency::plan_latency_compensation`, does this
on the control side, as a pure function of the graph and each node's
own latency:

- every input starts at 0 (the sources are already aligned on the media
  clock, ADR-0020);
- a node's arrival latency is the largest output latency among the
  nodes that feed it, and its output latency is that plus its own;
- each connection gets a delay of its target's arrival minus the latency
  of what it reads, so every path into a node arrives together, and the
  slowest path into a node gets none;
- muted connections count (a mute is changed in place; unmuting must
  not move the delays of what plays), and pre- and post-fader sends
  carry the same latency (a chain runs before both); a connection that
  reads a node before its effects carries the node's arrival latency
  instead (ADR-0352);
- no delay may exceed one second (`MAX_COMPENSATION_FRAMES`), so delay
  lines can be sized before the graph reaches the mixer; a plan that
  needs more is refused with the connection named. A node's own latency
  is not capped by the planner: a path with no parallel path needs no
  delay line. The bridge is to refuse, at activation, a plugin that
  reports more than one second, so an absurd latency never becomes the
  shift of a recording's timestamps.

`LatencyPlan::align` pads outputs read side by side (the tracks of one
recording) to the slowest of them and reports that common latency; the
timestamps of what those tracks carry are moved back by it so audio
stays on the video. The Monitor bus is not padded: it should be heard as
early as it can, and ADR-0113's monitor latency then reads the planned
output latency of the Monitor bus.

The tests check every path of hand-made graphs (a diamond, chains on
inputs and on a summing bus, a node fed by nothing, muted and pre-fader
connections, tracks padded, the one-second limit, a loop) and of 200
random acyclic graphs against an enumeration of every path.

The engine compiles these delays into preallocated delay lines since
ADR-0200, and a graph whose delays change is swapped with the existing
crossfade.

**Not done yet:** a plugin that changes its latency while running
(CLAP's restart request, VST3's `kLatencyChanged`) is to be re-planned
off the real-time thread. During a recording or a stream the aligned output
latency only grows: a smaller latency is padded back to the old one, and
a larger one shifts the outputs once, which is logged.

## 6. Editors

Plugin editors are windows owned by the bridge. Parenting one into an
Open Record window across processes is fragile (focus, keyboard, DPI);
the first version opens each editor as its own top-level window, kept
above Open Record and closed with it. This is a real cost: a message
loop and a window per editor in the bridge, keyboard focus rules, and
interface work in Open Record to open, close and remember them. No test
opens one; headless tests use a fake bridge.

## 7. What V1 should ship

**No third-party plugin hosting in V1.** The built-in effects of ADR-0071
(EQ, compressor, limiter, gate, expander, delay, reverb, noise
suppression, chains and presets) cover a streamer's voice chain, and
hosting needs, beyond this evaluation:

- the bridge executable and an `unsafe` adapter crate (job objects,
  sections, the plugin ABI);
- the scanner and its cache, the consent and quarantine screens;
- the delay lines of section 5 in the engine;
- plugin state in the routing document (a format change);
- editor windows;
- tests with real plugins on the owner's machines, which no automated
  check here can replace.

**After V1, first step: CLAP only, out of process, Windows x64, audio
effects only** (no instruments, no MIDI), behind a setting marked
experimental. CLAP first because its licence (MIT, to be checked by the
owner against the official text) raises no question and its C ABI needs
no binding crate. **VST3 second**, once the owner has confirmed the
SDK's licence and what the VST trademark terms allow Open Record to
display.

**What V1 keeps from this evaluation:** the latency planner (tested,
ready for the built-in effects whose latencies already differ, the
limiter's lookahead and the suppressor's frame), and the reserved
`InputKind::Plugin` and processor nodes of the routing model.

## 8. Open questions for the owner

1. Confirm each licence statement of section 2 against the official
   texts, the VST3 SDK's in particular, and whether Open Record may name
   "VST3" in its interface.
2. Whether the first plugin step comes after V1 as proposed, or not at
   all.
3. Whether a plugin may be hosted with the user's consent alone, or
   only from a list of known plugins.
4. Whether the aligned latency of a recording may grow during the
   recording (one shift, logged) or must be fixed when it starts.
