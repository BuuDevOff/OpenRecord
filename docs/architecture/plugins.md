# Plugins: manifest, capabilities and the host interface

How Open Record describes, admits and runs third-party plugins: the
versioned manifest, the capability model and the permission prompt, the
stable host interface (out-of-process plugins speaking a versioned
message protocol on their standard input and output), the lifecycle with
crash containment, the quotas the host checks, compatibility checks, the
evaluation of a WebAssembly sandbox (`TASK.md` 12.2) and the threat model
of plugins and their supply chain (`TASK.md` 12.6).

Decision records:
[ADR-0064](../adr/0064-plugin-abi-manifest-capabilities-and-isolation.md)
(two kinds of plugin, no native code in Open Record's process, package
signing, the port),
[ADR-0086](../adr/0086-plugin-manifest-file-and-capability-gate.md) (how
the manifest file is read, the capability gate),
[ADR-0156](../adr/0156-third-party-audio-plugins-out-of-process.md)
(VST3 and CLAP in a bridge process),
[ADR-0215](../adr/0215-plugin-host-interface-over-stdio.md) (the host
interface of this document) and
[ADR-0233](../adr/0233-plugin-packages-trust-and-registry.md) (packages,
the trust store, the registry index, the package host). How to write a
plugin: [the plugin SDK guide](../guide/plugin-sdk.md).

**Status of this document.** What is built and tested is marked
*(built)*; everything else is design. The application opens a package
host (ADR-0256), installs packages from their files in Settings >
Plugins (ADR-0290) and runs the plugins the user turned on. That was
tested in temporary folders with test keys, never with a plugin of a
real publisher.

## 1. Three kinds of plugin, one rule

| | Component plugin | Process plugin (`media-process`) |
|---|---|---|
| For | control-plane work: widget data, chat filters, automation; and an audio source (ADR-0342) | sources, audio effects, video filters, and control-plane work that needs more than `notify` and `storage` |
| Runs as | a WebAssembly component inside Open Record | a separate native process |
| Boundary | the WIT world `openrecord:plugin@0.1.0` *(built)* | protocol 1 on standard input and output *(built)*, plus shared memory rings for frames and samples (ADR-0064, not built) |
| Isolation | a sandbox with no ambient authority | a process boundary; **not a sandbox** |
| In this build | runs in the sandbox under the same supervisor *(built, ADR-0311)* | runs under a supervisor *(built)* |

**The third kind is a script** (`script`, ADR-0454, *built*): a JavaScript or
Lua file that `or`, the command beside the app, runs in a process of its own.
It speaks protocol 1 like any process plugin, and may hold every capability.
Section 4 says what the script itself is offered.

The rule all share: **Open Record never loads a plugin's native code
into its own process.** A component's code runs there, compiled by
wasmtime, inside its sandbox. There is no Rust ABI between Open Record and a plugin —
Rust has none that is stable across compiler versions — and no C ABI
either. The only binary contracts are documents this project versions:
the manifest format, protocol 1, and later the WIT world and the ring
layout. A plugin can be written in any language that can read and write
its standard streams.

## 2. The manifest *(built)*

`openrecord-plugin.json`, format 1 to 5, read by `manifest::decode` in
`crates/plugins` under ADR-0086's rules: at most 64 KiB, one JSON object,
no key twice at any depth, no field format 1 does not define, every
capability and target name from an exhaustive table, file paths that are
safe on every system. The domain model (`openrecord_domain::plugin`) adds
`PluginManifest::validate`: name, publisher and licence rules, capability
allowed for the kind, no capability twice, storage quota, memory and call
budget in range.

```json
{
  "format": "openrecord.plugin",
  "version": 1,
  "id": "org.example.scene-notes",
  "name": "Scene notes",
  "plugin_version": "1.0.0",
  "publisher": "Example",
  "license": "MIT",
  "kind": "media-process",
  "host_api": "0.1.0",
  "capabilities": ["notify", {"storage": {"quota_bytes": 65536}}],
  "entry": {"windows-x86_64": "bin/scene-notes.exe"},
  "files": [
    {"path": "bin/scene-notes.exe", "size": 412345, "sha256": "<64 hex>"}
  ]
}
```

**Versioning.** Two numbers version a plugin's contract with the host:

- the manifest's `version` (the file format): formats 1 to 5 are
  frozen; a new field or capability raises it, and an older build refuses
  a newer manifest as such rather than ignoring what it cannot check.
  Format 2 adds the capability `stream-output`, format 3 a component that
  holds `audio-source` (ADR-0342), format 4 `read-viewers` (ADR-0450),
  format 5 the kind `script` (ADR-0454), format 6 `gpu-filter` with the kind `effect` (ADR-0455),
  `media-session` (ADR-0460) and `hotkeys` (ADR-0462);
- `host_api`, read as a compatible range (`0.1.0` means from 0.1.0 up to
  0.2.0 excluded; `1.2.0` up to 2.0.0 excluded). This build offers host
  API **0.1.3** (`HOST_API_VERSION`). Protocol 1 is part of host API 0.1.

## 3. Capabilities and the permission prompt

A capability is one power a plugin asks for in its manifest; the user
grants all of them or none (version 1). The host holds what the manifest
asked for and nothing more, even when a grant is larger
(`gate::CapabilityGate`, *built*), and checks the gate on every request
(*built*, section 5).

| Capability | Risk | Kinds | Text id (`plugins.consent.…`) | English text |
|---|---|---|---|---|
| `read-scenes` | low | both | `read_scenes` | See your scenes and which one is live |
| `switch-scenes` | elevated | both | `switch_scenes` | Switch the live scene |
| `read-output-state` | low | both | `read_output_state` | See whether you are recording or streaming, and their statistics |
| `control-outputs` | elevated | both | `control_outputs` | Start and stop your recordings and streams |
| `read-chat` | elevated | both | `read_chat` | Read the messages of your chat |
| `send-chat` | elevated | both | `send_chat` | Send chat messages in your name |
| `notify` | low | both | `notify` | Show notifications |
| `storage` (quota) | low | both | `storage` | Keep up to {size} of its own data |
| `video-source` | elevated | process, script | `video_source` | Provide a video source |
| `audio-source` (a component: manifest format 3) | elevated | both | `audio_source` | Provide an audio source |
| `audio-effect` | elevated | process, script | `audio_effect` | Process the sound of an audio track |
| `video-filter` | elevated | process, script | `video_filter` | Process the video of a source |
| `stream-output` (manifest format 2) | elevated | process, script | `stream_output` | Receive your live stream, picture and sound, and send it elsewhere |
| `read-viewers` (manifest format 4) | low | process, script | `read_viewers` | See how many people watch your streams |
| `audio-analysis` (manifest format 6) | elevated | process, script | `audio_analysis` | Know the level, the frequencies and the shape of the wave of your sounds, up to 60 times a second. It tells when somebody speaks, and a plugin that kept it all could rebuild a rough copy of the sound. |
| `media-session` (manifest format 6) | elevated | process, script | `media_session` | See what this computer plays: the title, the artist, the album and its picture |
| `hotkeys` (manifest format 6) | low | process, script | `hotkeys` | Offer actions you can give shortcuts to |
| `input-events` (manifest format 6) | elevated | process | `input_events` | See the keys and buttons you press while its overlay is shown in a scene. Hide them before you type a password |

Seven of the fourteen have something to carry in host API 0.1.3:
`notify`, `storage`, `video-source`, `audio-source`, `audio-effect`,
`stream-output` and `read-viewers`. The other seven (`read-scenes`, `switch-scenes`,
`read-output-state`, `control-outputs`, `read-chat`, `send-chat` and
`video-filter`) can be asked for, shown to the user and granted, but
protocol 1 had no message for them in host API 0.1.3, and a component is not linked to
an interface for them: a plugin that holds one can do nothing with it. A
message for one is a new host API version (section 4).

Network access is deliberately absent from host API 0.1 (ADR-0064) — for
a component. A process plugin can open sockets whatever it is granted;
see the threat model.

**The prompt** (`ConsentPrompt` in `openrecord_domain::plugin::consent`,
*built*): one line per capability to consent to, elevated ones first,
the manifest's order kept otherwise. For an update, only the
capabilities it adds (`PluginManifest::added_since`). An explicit check
box is required for any elevated capability and for every process
plugin, whose prompt also carries the warning:

- `plugins.consent.runs_as_program`: "This plugin runs as a program on
  this computer with your rights. It can read and change your files and
  use the network. Install it only if you trust its publisher."
- `plugins.consent.check_box`: "I understand and want to allow this"

The capability texts are in the string catalog, in English and French,
under the identifiers above (`english_plugins.rs`, `french_plugins.rs`;
a test checks they are the ones `text_id` names), and Settings > Plugins
shows them for each installed plugin (ADR-0233). The two prompt texts
(`runs_as_program`, `check_box`) are there too: the page shows them
before a plugin is installed (ADR-0290) and before it is turned on
(ADR-0256).

## 4. The host interface: protocol 1 on standard input and output *(built)*

`crates/plugin-kit/src/protocol.rs`.

**Transport.** The host starts the plugin's executable with its standard
input and output piped. Anonymous pipes have no name another program
could open or squat, and every language can use them. The plugin must
not write anything else to standard output; its standard error is
dropped (ADR-0064 lets developer mode keep it later).

**Frames.** A 4-byte little-endian length `n`, from 1 to 65,536, then `n`
bytes of one UTF-8 JSON object. The length is checked before the body is
read, so a frame never makes the host hold more than 64 KiB. The body's
`"type"` names the message.

**Strictness.** A message this version does not define, a field it does
not define, a field given twice, a field of the wrong type (a negative,
fractional or quoted number), a message or call written as an array
instead of an object, trailing data or a byte order mark is refused. Errors keep only their category, never the frame's content.

**Messages.**

| Direction | Message | Fields | Meaning |
|---|---|---|---|
| host → plugin | `hello` | `protocol`, `host_api`, `plugin_id`, `granted` | First message; `granted` lists capability names (`storage` for storage) |
| plugin → host | `welcome` | `protocol`, `plugin_id`, `plugin_version` | Must match protocol 1 and the manifest's identifier and version |
| host → plugin | `ping` | `seq` | Heartbeat |
| plugin → host | `pong` | `seq` | Answer with the same `seq` |
| plugin → host | `request` | `id`, `call` | `call` is `{"op": "notify", "text"}` or `{"op": "store", "key", "value"}` |
| host → plugin | `reply` | `id`, `outcome` | `"done"` or `{"refused": "not-granted" \| "over-quota" \| "invalid" \| "failed"}` |
| plugin → host | `log` | `text` | Kept in developer mode only, rate-limited; never answered |
| plugin → host | `failed` | `reason` | Since host API 0.1.3: it cannot go on, and why, on one line; its last message (ADR-0454) |
| host → plugin | `shutdown` | — | Stop |
| plugin → host | `goodbye` | — | Answer to `shutdown`, then exit |

Example, a request and its reply:

```text
<len>{"type":"request","id":1,"call":{"op":"notify","text":"hi"}}
<len>{"type":"reply","id":1,"outcome":{"refused":"not-granted"}}
```

Field rules: a notification or log text has 1 to 256 characters and no
control character; a storage key has 1 to 64 bytes of `a-z`, `0-9`, `-`,
`_`, `.`, starting with a letter or a digit (never `.` or `..`), not
ending with `.`, and not a Windows device name (`nul`, `com1`, …), so a
key can later name a file.

**Versioning of the protocol.** `protocol` in `hello` and `welcome` must
be equal: a plugin speaking another version is stopped at the
handshake. A message or a call added is a new host API version, and is
sent only to a plugin whose manifest needs that version; a message that
changes is a new protocol version (ADR-0306). A plugin built for host API
0.1.0 runs on a host that offers 0.1.3.

**The plugin side.** `write_frame` and `read_frame` with the message
types are the whole kit a Rust plugin needs; the example plugin
(`crates/plugins/src/bin/example_plugin.rs`) is 130 lines with its
failure modes. `sdk::PluginSession` wraps them for Rust plugins, and
the four templates of `templates/plugins/` use it: the workspace builds,
packages and runs them in its tests (the SDK guide). A crate for plugins
apart from the host's, and templates in other languages, are not built.

**Pictures, sound and streams** *(built, ADR-0306)*. Since host API
0.1.1 a message with a `bytes` field is followed by that many raw bytes
on the same pipe, their size checked before one is read. The host asks
for a picture (`draw-frame`, answered with `video-frame` or `no-frame`)
or hands over a block of sound (`process-audio`, answered with
`audio-block`), and a plugin that sends one unasked is stopped. The call
`show-text` gives a widget's text, which Open Record draws. A plugin that
holds `stream-output` receives the encoded stream (`stream-start`,
`packet`, `stream-end`). `media::PluginMedia` is the host's side, shared
by the supervisor, the reader thread and whoever uses the plugin. The
shared memory rings of ADR-0064 are not built: they would carry larger
pictures faster behind the same interface.

**Settings and viewers** *(built, ADR-0450)*. Since host API 0.1.3 a source
plugin offers settings, each source of a scene keeps its values, and the plugin
draws one picture for each set of values. One that holds `read-viewers` is told
how many people watch on each platform.

**Listening to a sound** *(built, ADR-0459)*. Since host API 0.1.4 a plugin that
holds `audio-analysis` asks to `listen` to the mix, a source, a bus or a track,
and is told its levels, bands and wave (`spectrum`). The wave asked at its
finest (512 points of the last 43 ms, 60 times a second) is a rough copy of the
sound, and the consent text says so. One
thread analyses every sound while a plugin listens; the mixer never waits for it.

**The inputs** *(built on Windows, ADR-0461)*. Since host API 0.1.4 a process
plugin that holds `input-events` and asked with `watch-inputs` is told what the
user does with the keyboard, the mouse and the gamepads, while a source of it is
shown. `services::input_share` in the application decides what may be told: not
while the user hides the inputs, types in a field of Open Record or in a
password field, nor while the session is locked. A sign in the title bar names the
plugins told.

**An audio effect** *(built, ADR-0449)*. Since host API 0.1.3 a plugin that
holds `audio-effect` stands in the effect chains of the mixer. Each place has
a thread that hands blocks over and takes them back 20 ms later; what comes
later is heard as it was. `process-audio` names the place, and `end-audio`
says that it is gone.

**A sound of its own** *(built, ADR-0342)*. Since host API 0.1.2 a plugin
that holds `audio-source` is asked for its sound (`make-sound`, answered
with `sound-block`), or its component's `make-sound` is called, 20 ms at a
time and four blocks ahead, while the audio routing has an input for it.
A block that is late is replaced by silence and counted; the mixing
thread never waits for a plugin.

**What plays, the scenes and actions** *(built, ADR-0460, ADR-0462)*. Since
host API 0.1.4 a process or a script that holds `media-session` is told what
the computer plays (`now-playing`), one that holds `read-scenes` the scenes
(`scenes`), and one that holds `hotkeys` offers actions (`offer-actions`) that
the user gives shortcuts to and presses (`action`). The thread that polls the
plugins tells the first two (`runtime/feeds.rs`), so nothing is watched while no
such plugin runs.

**A script** *(built, ADR-0454)*. `crates/plugin-scripts` stands between
protocol 1 and the script, in the process `or script-host <entry> --package
<folder>`. It answers the heartbeats, and calls one function of the script for
each message: `draw`, `audio`, `filter` and so on
([the guide](../guide/plugin-sdk.md#a-script-in-javascript-typescript-or-lua)
lists them). The engines, QuickJS and Lua 5.4, are built without their system
parts: a script has its language, the files of its package that the manifest
lists, and what it asks of Open Record. Pixels and samples are handed over in
the memory they were read into. A call lasts 1 second at most, not counting the
time Open Record takes to answer: the engine is interrupted, and 0.5 seconds
later at most the process is ended.

## 5. Running a plugin: the supervisor *(built)*

`crates/plugins/src/process.rs` and `supervisor.rs`.

**Starting.** The process starts with a cleared environment (no token or
path of Open Record's environment reaches it), in the plugin's data
folder, with standard error dropped and, on Windows, `CREATE_NO_WINDOW`
so a console program opens no window. A reader thread decodes its
output into a bounded queue (64 messages); a writer thread sends what
the host queues (512 messages, more than the answers to two seconds of
requests at the full message rate, since a plugin may send several before
it reads). The host never blocks on the plugin: a full outbound queue
means the plugin stopped reading.

**Handshake.** The host sends `hello` and gives the plugin the handshake
deadline (5 s) to answer `welcome`. It looks for the answer at each poll
without waiting, so a plugin that starts slowly holds up no other plugin,
nor the user's Turn off. Silence is *unresponsive*; another
protocol, identifier or version is a *handshake* fault; any other
message is a *protocol* fault.

**Serving.** Each poll drains what the plugin sent, then sends a
heartbeat every second and expects its `pong` within 2 s. Each request
is checked in this order, and only one that passes reaches the host's
`CallHandler`:

1. the message rate (a fault when exceeded);
2. the call's field rules (refused `invalid`);
3. the capability gate (refused `not-granted`);
4. for a store, the storage quota, and for a notification, the
   notifications of the minute (refused `over-quota`).

Refusals are answered and are not faults: a plugin may ask, and be told
no.

**Stopping.** Disabling sends `shutdown`, waits up to 0.5 s for
`goodbye`, then kills the process. Dropping a process kills it.

## 6. Lifecycle and crash containment *(built)*

`crates/plugins/src/lifecycle.rs`, pure; the supervisor drives it.

```text
 Installed --enable--> Enabled --handshake passed--> Running
                         ^  |                          |
              restart    |  +----------fault-----------+
              when due   |  v
                       Crashed --4th fault within 10 min--> Disabled(TooManyFaults)
 any state but Installed --disable--> Disabled(User)
 Disabled(any) --enable--> Enabled, fault history cleared
```

| Fault | Seen when |
|---|---|
| `Spawn` | the executable could not be started |
| `Exited` | the process ended or closed its output without being asked |
| `Unresponsive` | no `welcome` in 5 s, no `pong` in 2 s, or it stopped reading |
| `Handshake` | `welcome` named another protocol, identifier or version |
| `Protocol` | a frame outside protocol 1, or a message out of turn (a second `welcome`, an unexpected `pong`) |
| `Failed` | the plugin said that it cannot go on; the notification quotes its reason (a script's error, with its file and line, ADR-0454) |
| `Quota` | more than 200 messages in one second |
| `Limit(CallTime)` | one call into a component outlived its `call_budget_ms` (ADR-0311) |
| `Limit(Memory)` | a component asked for more than its memory limit, or the process went past its memory limit (Windows job object, ADR-0269); it wins over the fault seen first, such as `Exited` when a refused allocation aborted it |

A fault kills the process at once, and the plugin is started again after
1, 5, then 30 seconds. The fourth fault within 10 minutes disables it
until the user enables it again (the port reports `Quarantined`). A
fault reaches nothing but the plugin: the handler is never called for a
faulted plugin, and the supervisor holds no reference to a recording, a
stream or the audio engine. When plugins feed media, a fault removes the
plugin's effect (ADR-0064: placeholder source, bypassed effect,
unchanged frame).

The states map to the port's `PluginStatus`: `Installed` and
`Disabled(User)` are `Disabled`, a plugin turned on that no supervisor
runs (safe mode) is `NotStarted`, `Enabled` is `Starting`, `Crashed` is
`Faulted { faults }`, `Disabled(TooManyFaults)` is `Quarantined`.

## 7. Resource quotas *(built; memory and processor on Windows)*

`crates/plugins/src/quota.rs`. Every limit is checked on the host's side
of the pipe.

| Limit | Default | When exceeded |
|---|---|---|
| Frame size | 64 KiB | the frame is not read; *protocol* fault |
| Messages | 200 in any one-second window | *quota* fault |
| Log lines | 60 per minute | dropped and counted |
| Notifications | 10 per minute | the notification is refused, so a plugin cannot push Open Record's own notices out of sight |
| Storage | the quota granted (at most 1 GiB) | the store is refused |
| Handshake | 5 s | *unresponsive* fault |
| Heartbeat answer | 2 s | *unresponsive* fault |
| Memory | the manifest's `memory_bytes`, for the process and its children; for a script, the engine is held to them and its process has 192 MiB more | the allocation is refused; the plugin is stopped with a *limit* fault (Windows job object, ADR-0269) |
| Processor | half the machine (`PROCESSOR_PERCENT`) | the process is made to wait (Windows job object's hard cap) |

The storage ledger starts, at each start of the plugin, from the sizes of
the values its `store` folder already holds, so the quota bounds what is
on disk and not what one run writes. A plugin over its quota can still
shrink a value.

## 8. Compatibility checks *(built)*

Before a plugin is started, in this order:

1. a component compiles, imports only what its capabilities justify and
   has the shape of the world (`component::check`, ADR-0311), checked
   before it is shown to the user and again as it starts;
2. its `host_api` range contains this build's host API
   (`check_host_api`): too old a host says which version it needs, too
   new a host says the plugin was built for an older one;
3. the manifest has an entry for this operating system and processor
   (`entry_to_run`), when it is read from a package;
4. the grants cover every capability (`CapabilityGate::new`);
5. at start, the handshake's protocol, identifier and version.

Steps 2 and 4 are refused by `Supervisor::new`; each maps to a
`PluginHostError` the interface can show (`Incompatible`, `WrongSystem`,
`NotGranted`).

## 9. Evaluation: a WebAssembly sandbox for control-plane plugins (`TASK.md` 12.2)

**Built since** *(ADR-0311, 2026-12-22)*. The owner allowed wasmtime, and
component plugins run on its long-term-support line (48.x), in
`crates/plugins/src/component.rs`: the interfaces `log`, `notify` and
`storage` of `crates/plugins/wit/openrecord-plugin.wit` and nothing else,
the manifest's memory limit and call budget, and the supervisor, gate,
quotas and restarts of process plugins. What it costs is measured in the
ADR. The rest of this section is the evaluation as it was written before.

**What exists.** No WebAssembly runtime is in the workspace: `Cargo.lock`
holds no `wasmtime`, `wasmi` or `wasmer`; the `wasm-bindgen` crates it
holds come from other dependencies and run nothing. Adding a runtime is a
new third-party dependency, which needs the owner's approval. This
evaluation therefore ran no WebAssembly code and measured nothing.

**What a sandbox would give that a process does not.** A component has
no ambient authority: it reaches files, the network or the clock only
through what the host links (ADR-0064's reading of the wasmtime security
documentation). A process plugin runs with the user's rights: it can
read the user's files, open sockets and start programs, whatever
capabilities it was granted. The capability gate stops it from doing
those things *through Open Record*, not on its own. For control-plane
plugins — chat filters, widgets' data, automation — that difference is
the whole point of a sandbox, and the cost of a component call is small
next to chat and event rates.

**What it would cost.** ADR-0064 records wasmtime's licence
(Apache-2.0 WITH LLVM-exception, in `deny.toml`'s allow list), a monthly
major release with a 24-month LTS line, Tier 1 support on the three
x86_64 desktop targets and Tier 3 on Windows on ARM, epoch interruption
and `ResourceLimiter` for processor and memory limits, and code compiled
when a plugin loads. Its transitive licences, the size it adds to the
installer and its compile time were not checked. A smaller interpreter
(such as `wasmi`) would trade speed for size; it was not evaluated.

**Recommendation.**

- *Control-plane plugins:* a WebAssembly component under wasmtime's LTS
  line, as ADR-0064 proposes — **pending the owner's approval of the
  dependency**, after `cargo deny` passes on its whole tree. Until then,
  component manifests are refused with "needs a different version of
  Open Record", never run another way.
- *Performance-critical media plugins:* isolated native processes, as
  built here, with shared memory rings for media. WebAssembly is not
  proposed for them: no WASI interface read reaches the GPU, and every
  block would cross the canonical ABI by copy (ADR-0064).
- *Meanwhile,* a control-plane plugin can ship as a process plugin with
  the same capabilities. It then gets the process prompt and its
  "runs with your rights" warning, because it is not sandboxed.

- *What a process costs, measured* (ADR-0306): a 1920 x 1080 picture
  asked for and received in 5.7 ms, 480 stereo samples processed and
  returned in 0.29 ms, both medians in an unoptimised build on a busy
  computer. A process is fast enough for the media plugins of host API
  0.1.

**Not verified:** anything measured about a runtime (start time, call
cost, memory, binary size); whether the wasmtime API lists a
component's imports before instantiating it (ADR-0064).

## 10. Threat model (`TASK.md` 12.6)

How a plugin gets from its author to a running program, marketplace
included, every way its code can start, and what a registry has to do
before Open Record connects to one:
[`../security/plugin-supply-chain.md`](../security/plugin-supply-chain.md).
This section is about a plugin that runs.

**Assets.** The user's files, credentials (the OS credential store,
ADR-0014; stream keys), chat and its users' messages, the recording and
the live stream, the machine's resources, and Open Record's reputation.

**Actors.** A malicious publisher; an honest publisher whose build or
account is compromised; an attacker on the network or controlling a
registry mirror; a malicious local file posing as a package; a buggy
plugin.

**Trust boundaries.** The package (untrusted bytes until verified); the
manifest (signed third-party text); the pipe between host and plugin
(untrusted messages); the plugin process itself (what the user can read,
with a lowered token on Windows; not a sandbox); a component
(third-party code inside Open Record, held by wasmtime's sandbox).

| Threat | Mitigation | State |
|---|---|---|
| Arbitrary silent code execution: a plugin runs without the user knowing | Nothing installs, updates or enables itself; a supervisor starts a process only after `enable`, which follows a user action; a new plugin installs disabled; at start only plugins the user enabled start again, after their files are hashed; no install from web links (ADR-0064, ADR-0233) | built, in the app (ADR-0256); each path that starts a plugin and its test are in the supply chain document |
| A plugin does more than it was allowed through Open Record | Capability gate checked on every request; grants all or nothing; held capabilities limited to what the manifest asked | built |
| A process plugin reads files, opens sockets, starts programs on its own | **Not prevented**: a process is not a sandbox. On Windows the process holds a lowered token: no privilege, no administrator, low integrity, so it writes in its own data folder only and cannot reach the user's other programs (ADR-0269). It still reads what the user can read and uses the network. Process plugins need an explicit check box and the "runs with your rights" warning, and one nobody vouches for a warning of its own (ADR-0448); control-plane work should move to sandboxed components | built |
| A malicious or compromised publisher, a tampered or replayed package or index | Ed25519 signatures over the manifest with a context prefix, SHA-256 of every file, nothing unlisted and no link in a package, a signed registry index with growing sequence numbers and an expiry whose revocations win, files hashed before every start (ADR-0064, ADR-0233) | built for packages as a folder and as one `.orplugin` file (ADR-0346), and for a registry; the key of Open Record's own is built in (ADR-0448) |
| An update quietly adds powers | `added_since`: an update's new capabilities need consent again | built |
| A look-alike name or publisher | Format characters refused in names; identifier, publisher and signature state shown; registry admission is the owner's | partly built |
| Malformed or hostile frames (huge lengths, deep JSON, duplicate fields to confuse two readers) | Length checked before reading, 64 KiB cap, serde_json's depth limit of 128, strict decoding, errors without content | built, and read with mutated frames and manifests in `crates/plugins/tests/fuzz_plugin_input.rs` |
| Media used against the host: a picture or a block nobody asked for, of another size, or endless | Every answer must match one request in kind, number and size before a byte of it is read; one picture and eight blocks are asked at most, 16 MiB of a stream wait at most; samples that are not finite numbers become silence (ADR-0306) | built |
| A plugin floods, hangs or stops reading | Bounded queues, message rate quota, handshake and heartbeat deadlines, kill and back-off, disabled after 4 faults in 10 minutes | built |
| A crash takes Open Record down | No plugin code in Open Record's process; a fault reaches only the plugin | built |
| Memory or processor exhaustion by a process | A job object per plugin with a memory limit and a processor cap; a memory limit hit stops the plugin as a *limit* fault (ADR-0269, `crates/platform/src/plugin_launcher.rs`) | built on Windows, where the app gives the host the system's launcher (`apps/desktop/src/plugins.rs`); not on Linux or macOS |
| A plugin outlives Open Record | Dropping a supervisor kills its process; the job's kill-on-close ends the plugin and its children when Open Record's process ends, crash included (ADR-0269) | built on Windows |
| Secrets leak to a plugin through its environment | Environment cleared at start; no credential is ever passed | built |
| Inherited handles give a plugin access to Open Record's files or pipes | The system's launcher names the plugin's two pipes in an explicit handle list; nothing else is inherited, tested with a handle marked inheritable (ADR-0269) | built on Windows; the standard library's launcher, used elsewhere, hands over any handle marked inheritable |
| A plugin escapes its storage with a crafted key | Keys refuse `/`, `\`, `..`, a leading or trailing `.` and Windows device names | built; each value is a file of the plugin's `store` folder (ADR-0256) |
| A plugin pollutes logs with user content or floods them | Log lines kept only in developer mode, 60 per minute, the rest counted | rate built; developer mode not built |
| A console window or a window spoofing Open Record | `CREATE_NO_WINDOW` for the process; a process plugin can still open windows on its own | partly built |
| A script reads files, opens sockets or starts programs | The engines are built without any of it, compiled code is refused, imports stay in the package (`apps/cli/tests/script_failures.rs` tries each door). On Windows the process is confined as well (ADR-0269); on Linux and macOS a flaw of QuickJS or Lua would give the user's rights | built (ADR-0454); the advisories of both engines have to be followed |
| A sandbox escape through a runtime bug (components) | LTS line, advisories watched, no ambient authority, a thread per plugin apart from real-time work (ADR-0064) | built (ADR-0311); a bug of the runtime would still be one of Open Record's, and its advisories have to be followed |

**Residual risks the owner should know.** A process plugin is trusted
code. The defences above make it visible (prompt), accountable
(signature) and contained when it fails (supervisor). When it misbehaves
on purpose, Windows keeps it from changing the user's files and settings
and from reaching other programs, not from reading the user's files or
using the network: that needs an AppContainer, which is not built. On
Linux and macOS it has the user's rights.

## 11. What is built, what is not

Built and tested in `crates/plugins` and `crates/domain`:

- the protocol (`protocol.rs`), with unit tests for every message, the
  wire form, every frame error, strict decoding and the field rules;
- the lifecycle (`lifecycle.rs`), the quotas (`quota.rs`), the runtime
  check (`compatibility.rs`) and the permission prompt
  (`openrecord_domain::plugin::consent`), with unit tests;
- the process and the supervisor (`process.rs`, `supervisor.rs`), tested
  in `crates/plugins/tests/process_plugin.rs` against the example plugin
  process: a steady plugin (handshake, heartbeats, gated calls, a log
  line, a graceful stop), refused calls, a store over its quota, a crash
  restarted three times then disabled and enabled again, a hang, a
  silent plugin, a bad frame, a wrong protocol and a wrong identifier, a
  flood, a missing executable, and plugins refused before they start.

Built and tested for packages (ADR-0233, `TASK.md` 12.4 and 12.5):

- signatures and hashes through `ring` (`signature.rs`; FIPS 180-4 and
  RFC 8032 vectors), the trust store (`trust.rs`), the registry index
  and its sources (`registry.rs`), the package reader (`package.rs`);
- the package host (`host.rs`), which implements `PluginHostPort`:
  review into staging, install, update with one version kept, rollback,
  uninstall keeping data, enable after hashing again, start of enabled
  plugins, registry refresh with revocation, fetch, offline behaviour,
  all in temporary folders;
- the plugin side of protocol 1 (`sdk.rs`) and four example plugins (a
  source, an audio effect, a widget, a destination) packaged, signed,
  installed and run by `tests/example_plugins.rs`, which asks the source
  for pictures, reads the widget's text, has the effect process sound and
  hands the destination a stream (ADR-0306).

Not built: the shared memory rings, job objects on
Linux and macOS, a WebAssembly runtime, a page to trust a publisher's
key, a plugin crate apart from the host, and fuzzing of the package
reader (13.6).
