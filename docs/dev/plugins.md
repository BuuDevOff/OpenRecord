# Plugins: the host, the protocol and the SDK

Part of the [developer guide](README.md). How the plugin code is laid
out and how the app runs plugins. Writing, packaging and signing a
plugin, with templates, is in the
[plugin SDK guide](../guide/plugin-sdk.md); the full design is in
[`docs/architecture/plugins.md`](../architecture/plugins.md). The ADRs:
[ADR-0064](../adr/0064-plugin-abi-manifest-capabilities-and-isolation.md)
(capabilities, lifecycle, isolation),
[ADR-0086](../adr/0086-plugin-manifest-file-and-capability-gate.md)
(manifest file and capability gate),
[ADR-0215](../adr/0215-plugin-host-interface-over-stdio.md) (the host
interface over standard input and output),
[ADR-0233](../adr/0233-plugin-packages-trust-and-registry.md) (packages,
trust and the registry),
[ADR-0256](../adr/0256-plugins-run-in-the-app-after-a-permission-prompt.md)
(plugins in the app),
[ADR-0269](../adr/0269-plugin-processes-in-a-job-object.md) (the job
object) and
[ADR-0290](../adr/0290-plugins-installed-from-their-files-in-settings.md)
(installing from files in Settings).

## What exists

- A plugin is **a separate program** that speaks protocol 1 over its
  standard input and output, or a **WebAssembly component** that runs
  inside Open Record in a sandbox
  ([ADR-0311](../adr/0311-component-plugins-in-a-wasmtime-sandbox.md)).
  There is no shared library loading. Or it is **a JavaScript or Lua script**,
  run by `or script-host` in a process of its own, by
  `crates/plugin-scripts`
  ([ADR-0454](../adr/0454-script-plugins-in-javascript-and-lua.md)).
- The shipped app **opens the plugin host**, lists installed plugins in
  Settings > Plugins, turns them on and off after a permission prompt,
  and starts those the user turned on at the next launch.
- Plugins can **notify** the user and **store** small values in their
  data folder. Since host API 0.1.1 they also draw pictures, show a
  text, process sound and receive a stream on the same pipes
  ([ADR-0306](../adr/0306-pictures-sound-and-streams-for-plugins.md)).
  Pictures and texts reach the scenes through a Plugin source. Since host
  API 0.1.2 a plugin also **makes sound**, a component included, which is
  an input of the audio routing
  ([ADR-0342](../adr/0342-the-sound-of-a-plugin-as-an-input-of-the-routing.md)).
  Since host API 0.1.3 one that holds `audio-effect` is offered in the
  effects of the mixer
  ([ADR-0449](../adr/0449-audio-effects-made-by-plugins.md)). One that holds
  `stream-output` is a destination of Go Live
  ([ADR-0452](../adr/0452-plugins-as-destinations-of-go-live.md)).
- Since host API 0.1.4 a source's settings may be numbers, colors, texts, files
  and sounds, set with real controls in the source inspector
  ([ADR-0468](../adr/0468-controls-of-plugin-settings.md)), and a plugin of the
  kind `effect` is made of shaders that run on the graphics card
  ([ADR-0455](../adr/0455-effects-of-plugins-on-the-graphics-card.md)).
- **Installing** a package folder, updating, going back and uninstalling
  are on the Plugins page (`manage.rs` there, over
  `PluginCatalog::plan_install` and `install_planned`): a package is
  inspected and shown before anything is written. The Marketplace tab
  (`crates/ui/src/views/marketplace/browse.rs`, ADR-0320) browses the
  registry the trust file names, over `PluginRegistryPort`, and hands a
  package it downloads to that same question; the user lists the registry
  and the keys they trust in `plugin-trust.json` by hand. The pictures and
  figures beside Open Record's own list come from the site, unsigned, over
  `PluginShowcasePort` (`crates/updates/src/showcase.rs`,
  [ADR-0453](../adr/0453-the-marketplaces-shop-window.md)).

## Where the code is

| Place | What it holds |
| --- | --- |
| `crates/domain/src/plugin*` | The manifest model (`PluginManifest`, `PluginId`, `PluginVersion`, `Capability`, `PluginKind`, `PluginLimits`) and the permission prompt's lines (`ConsentPrompt`) |
| `crates/application/src/ports/plugin_host.rs` | `PluginHostPort`, what the application asks of a host |
| `crates/application/src/ports/plugin_process.rs` | `PluginLauncher`, which starts a plugin process under limits |
| `crates/application/src/services/plugin_catalog*` | `PluginCatalog` and `PluginEvents`, which the Plugins page drives |
| `crates/plugin-kit` (`openrecord-plugin-kit`) | What a plugin in Rust builds, and the host shares: `protocol`, the messages of protocol 1 and their framing, and `sdk`, the plugin side. It depends on no other crate of the workspace ([ADR-0456](../adr/0456-a-small-crate-for-plugins.md)) |
| `crates/plugins` (`openrecord-plugins`) | The host: below |
| `crates/platform/src/plugin_launcher*` | `SystemPluginLauncher`, the Windows job object |
| `crates/ui/src/views/settings/plugins*` | The Plugins page and its permission prompt |
| `crates/ui/src/components/setting_controls/` | `SettingControls`: sliders, colors, texts, lists, switches and files, for any list of settings |
| `crates/ui/src/views/production/inspector/source_settings.rs` | Those of a plugin source |
| `apps/cli/src/author*` | `or plugin new`, `check` and `pack`; `effect.rs` for the kind `effect` |
| `sdk/js`, `sdk/lua`, `sdk/go` | The types of scripts, held to the engines by a test, and the kit for Go |
| `apps/desktop/src/plugins.rs` | The wiring ([In the app](#in-the-app)) |

The modules of `openrecord-plugins`:

| Module | Role |
| --- | --- |
| `manifest` | Reads and writes `openrecord-plugin.json` |
| `package` | Reads a package folder and checks every file against the manifest; `write_package` makes one |
| `signature`, `trust` | Ed25519 signatures of manifests and of the registry index; the user's `plugin-trust.json` |
| `registry` | The registry index, the folder mirror (`FolderRegistry`) and the same folder read file by file (`WebRegistry`) |
| `compatibility` | Whether a plugin runs on this host: its host API range (`HOST_API_VERSION` is 0.1.4), its entry for this system, its kind |
| `gate`, `quota` | What the host grants, and the limits it checks on a running plugin |
| `protocol` | The kit's, and what the host makes of the settings and the viewers in the domain. `setting_kinds_tests.rs` and `tests.rs` hold the rules of the kit and of the domain together: a new kind of setting goes in both |
| `process`, `supervisor`, `lifecycle` | One plugin process: handshake, heartbeats, gated requests, faults, restarts |
| `host` | `PackageHost`: inspect, review, install, enable, disable, roll back, uninstall, poll; implements `PluginHostPort` |
| `runtime` | `PluginRuntime`: polls the host on a thread of its own while a plugin runs |
| `media` | `PluginMedia`: pictures, sound and streams exchanged with a running plugin, shared by its supervisor and its users |
| `media/pictures.rs` | The pictures a plugin draws. `with` gives one to each set of values; `of` keeps the one of a source while its settings change, for host API 0.1.4 |
| `runtime/views.rs` | What a scene is given of a plugin, and the copies of the user's pictures and files in its data folder |
| `card_effect` | Reads `effect.json`; `read_or_why` says the line of a mistake, for `or plugin check` |
| `sounds` | The sound of the running plugins for the audio engine: `PluginRuntime` implements the port `PluginSounds` |
| `pack` | Packages and signs a plugin for its author; `or plugin pack` (`apps/cli/src/author`) and `openrecord-plugin-pack` on the command line |
| `component` | Runs a component plugin on wasmtime: `ComponentLauncher` speaks protocol 1 for it, so the supervisor treats it as a process; the sandbox, its limits and the check of its imports |
| `sdk` | The kit's: `PluginSession`, the plugin side of the protocol for plugins written in Rust |

## Protocol 1

Each message is a frame: a 4-byte little-endian length from 1 to 65,536
(`MAX_FRAME_BYTES`), then that many bytes of one UTF-8 JSON object whose
`"type"` names the message. Unknown fields, a field twice, a byte order
mark or anything after the object is refused, and the plugin is stopped.

| Direction | Message | Fields |
| --- | --- | --- |
| host to plugin | `hello` | `protocol` (1), `host_api` (`"0.1.3"`), `plugin_id`, `granted` (capability names) |
| plugin to host | `welcome` | `protocol`, `plugin_id`, `plugin_version` (the manifest's) |
| host to plugin | `ping` | `seq` |
| plugin to host | `pong` | `seq` |
| plugin to host | `request` | `id`, `call`: `{"op":"notify","text"}` or `{"op":"store","key","value"}` |
| host to plugin | `reply` | `id`, `outcome`: `"done"` or `{"refused":"not-granted"}`, `"over-quota"`, `"invalid"`, `"failed"` |
| plugin to host | `log` | `text` |
| host to plugin | `shutdown` | none |
| plugin to host | `goodbye` | none, then the plugin exits |

Limits (`quota.rs`, `supervisor.rs`, `lifecycle.rs`) and what breaking
each one does:

- **The plugin is stopped** (a fault) when its `welcome` does not come
  within 5 seconds of `hello` (30 for a component, which is compiled
  then), a `pong` does not come within 2 seconds
  of its `ping` (sent every second), it sends more than 200 messages in
  a second, a frame or message breaks the protocol (malformed, too
  large, unexpected, a `pong` for another `seq`), its process exits, or
  it goes beyond its memory limit.
- **The request is refused** with a reply, and the plugin goes on, when
  the call is malformed (`invalid`: a text of 1 to 256 characters
  without control characters, `MAX_TEXT_CHARS`; a storage key of 1 to 64
  bytes, `MAX_KEY_BYTES`, that Windows takes as a file name, `is_key`),
  its capability was not granted (`not-granted`), or a store would go
  beyond the storage quota or a notification beyond 10 in a minute
  (`over-quota`).
- **The log line is dropped** when its text breaks the text rule or the
  plugin has sent more than 60 log lines in a minute.

After a fault the plugin is started again after 1, 5 and 30 seconds; a
fourth fault within 10 minutes turns it off.

The plugin process starts with an empty environment in its data folder
(`<config>/plugins/data/<id>/`). Its standard output carries the
protocol, so it must never print there; its standard error is dropped.

## The SDK and the examples

`openrecord_plugin_kit::sdk::PluginSession` is the plugin side for Rust:
`connect` waits for `hello` and answers `welcome`, `holds` says whether a
capability was granted, `host_api` which host API it speaks to, `request` sends a call and waits for its reply
while answering heartbeats, `log` sends a log line, and `next_event`
waits for what comes next: a heartbeat, which it has already answered
(`Event::Tick`), what the granted capabilities bring, and the end
(`Event::Shutdown`, `Event::Closed`). `Event::Draw`, `Event::Audio` and
`Event::MakeSound` each want an answer within 2 seconds
(`answer_deadline` in `quota.rs`), or the plugin is stopped as for any
other fault. The
[SDK guide](../guide/plugin-sdk.md#a-plugin-in-rust) lists every event
with the call that answers it, and shows how to package a plugin.

Five binaries of `crates/plugins` speak the protocol: the general test
plugin `openrecord-plugin-example` (`src/bin/example_plugin.rs`, whose
behaviour the tests choose), and the four templates of
`templates/plugins/`, a video source, an audio effect, a widget and a
destination. They are built with the workspace and never shipped. Run them through
the tests, never by hand: a plugin waits for the host's `hello`.

```sh
cargo test -p openrecord-plugin-kit                       # the messages, their framing and the session
cargo test -p openrecord-plugins --test example_plugins   # package, sign, install, run each example
cargo test -p openrecord-plugins --test plugin_runtime    # the runtime the app uses
cargo test -p openrecord-plugins --test manage_running_plugin # update, go back, uninstall while it runs
cargo test -p openrecord-plugins --test plugin_source     # a source and a widget as a scene is given them
cargo test -p openrecord-plugins --test process_plugin    # the supervisor against a real process
cargo test -p openrecord-plugins --test process_limits    # limits and the launcher
cargo test -p openrecord-plugins --test fuzz_plugin_input # malformed frames and manifests
```

## In the app

`apps/desktop/src/plugins.rs`:

1. **Opening the host** (`with_plugins`, with `host_config`): a
   `PackageHost` on `<config>/plugins` (ADR-0422; what older versions kept elsewhere is moved there first) with its trust store `plugin-trust.json` (an
   unreadable store trusts no key), behind a `PluginRuntime`, handed to
   the Plugins page as a `PluginCatalog`. Opening reads `plugins.json`
   and creates the host's folders: no process, no network.
2. **At launch** (`at_launch`): nothing starts unless the user turned a
   plugin on in an earlier run, and nothing on a safe start
   (`--safe-mode` or after unfinished starts,
   [Troubleshooting](troubleshooting.md#safe-mode)); those plugins stay
   on for the next normal start. The others start on a thread of their
   own after their files and signature are checked again; one that fails
   is turned off and the user is told.
3. **The launcher**: on Windows `host_config` gives the host
   `SystemPluginLauncher`, so each plugin process is started suspended,
   put in a job object of its own and resumed. The job holds the manifest's memory limit, a
   hard cap of 50 % of the machine's processor time, ends the plugin and
   its children when Open Record ends (a crash included), and lets the
   process inherit only its two pipes. The process has fewer rights than
   the user ([Security](#security)). Elsewhere the standard library
   starts it, without those limits and with the user's rights.
4. **While running**: a notification from a plugin is shown in the
   window under the plugin's name; a store is written to
   `store/<key>` in the plugin's data folder; log lines are dropped
   (there is no developer mode in the app). A plugin that stops is told
   as a warning; one turned off after repeated faults is saved as off.
5. **At exit**, dropping `RunningPlugins` stops every plugin and keeps
   what the user turned on.

The composition tests in `apps/desktop/src/plugins_tests.rs` check that a
launch with no plugin turned on starts nothing, that a plugin turned on
before starts and a failure is told, and that processes go through the
system's launcher:

```sh
cargo test -p openrecord-desktop --bin openrecord plugins::tests
```

What is not verified: the app with a real installed plugin on a user's
machine, since no window was opened for these tests.

## Security

A component plugin runs in a sandbox and reaches only what it was
granted. Any other plugin is a program, not a sandbox, and the user is
told so in the permission prompt. On Windows its job object limits memory
and processor time and ties its life to Open Record's, and its process
has a lowered token (`crates/platform/src/plugin_launcher/rights.rs`): no
administrator, almost no privilege, low integrity. It writes in its own
data folder and nowhere else among the user's files, settings and
registry, but reads what the user can read and uses the network. On Linux
and macOS it has the user's rights. A package nobody vouches for
installs after a warning (ADR-0448); a publisher key signs only
identifiers under its prefix; the host checks files and signature again
at every start. See [Security model](security.md#plugins) and the
threat model's plugin section.
