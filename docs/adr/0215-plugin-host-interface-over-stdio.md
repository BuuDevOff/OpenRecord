# ADR-0215: The plugin host interface, a versioned protocol on standard input and output

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 12.1 (manifest, capability model, stable host
  interface), 12.2 (WebAssembly evaluation), 12.3 (lifecycle,
  permissions, quotas, crash containment, compatibility), 12.6 (threat
  model); ADR-0064 (plugin ABI, manifest, capabilities and isolation),
  ADR-0086 (reading the manifest, the capability gate), ADR-0156 (audio
  plugins out of process), ADR-0118 (the string catalog).
- **Code:** `crates/plugins/src/protocol.rs`, `process.rs`,
  `supervisor.rs`, `lifecycle.rs`, `quota.rs`, `compatibility.rs`
  (`check_runtime`), `src/bin/example_plugin.rs`,
  `tests/process_plugin.rs`; `crates/domain/src/plugin/consent.rs`.
- **Design document:** [`docs/architecture/plugins.md`](../architecture/plugins.md)
- **Supersedes / superseded by:** decision 7 is replaced by ADR-0311:
  component plugins run

## Context

ADR-0064 decided that no plugin code runs in Open Record's process, that
control-plane plugins would be WebAssembly components under wasmtime,
and that media plugins would be native processes with "a pipe carrying
length-prefixed messages, at most 64 KiB each, starting with a
handshake". It left the pipe, the message format, the lifecycle's code
and the quotas of a process to later work. ADR-0086 built the manifest
reader and the capability gate.

Two facts shape what can be built now:

- No WebAssembly runtime is in the workspace, and adding one is a new
  third-party dependency that needs the owner's approval. Component
  plugins cannot run in this build.
- `crates/plugins` forbids `unsafe`, so it cannot create job objects or
  map shared memory; those wait for the separate crate ADR-0064 names.

Everything else a process plugin needs — starting it, talking to it,
checking what it asks, and containing it when it fails — can be written
with the standard library and the crate's existing dependencies.

## Decision

1. **The host interface of host API 0.1 is protocol 1, spoken by a
   plugin process on its standard input and output.** A frame is a
   4-byte little-endian length from 1 to 65,536, then one UTF-8 JSON
   object whose `"type"` names the message. Decoding is strict: unknown
   messages and fields, repeated fields, wrong types and messages written
   as arrays are refused, and
   errors never repeat the frame. Messages: `hello`, `welcome`, `ping`,
   `pong`, `request` (`notify`, `store`), `reply`, `log`, `shutdown`,
   `goodbye` (the table is in the design document). The protocol version
   in `hello` and `welcome` must be equal; a new message is a new
   protocol version and a new host API minor version. No Rust or C ABI
   crosses the boundary.
2. **Stdio, not a named pipe.** Anonymous pipes have no name to squat,
   need no `unsafe`, and every language reads its standard streams. The
   price: a plugin may not print to standard output, and its standard
   error is dropped.
3. **A supervisor runs each plugin process**: cleared environment, the
   plugin's data folder as working directory, `CREATE_NO_WINDOW` on
   Windows, reader and writer threads with bounded queues so the host
   never blocks on a plugin; a handshake within 5 s that checks protocol,
   identifier and version; a heartbeat every second answered within 2 s.
   Each request passes, in order, the message rate, the call's field
   rules, the capability gate and the storage quota before the host's
   handler sees it. Refusals are answered, not faults.
4. **Lifecycle and crash containment** follow ADR-0064 in a pure state
   machine: installed, enabled, running, crashed, disabled (by the user,
   or after too many faults). Any fault — spawn, exit, silence, a bad
   frame, a bad handshake, a flood — kills the process at once; restarts
   come after 1, 5 and 30 seconds; the fourth fault within 10 minutes
   disables the plugin until the user enables it again.
5. **Quotas are checked by the host**: 64 KiB frames, 200 messages per
   second (a fault), 60 log lines per minute (the rest dropped and
   counted), storage within the granted quota (refused), handshake and
   answer deadlines. Memory and processor time are not limited until a
   job object exists.
6. **Compatibility checks before start**: a runtime for the kind (process
   plugins only, in this build), the host API range, the entry for this
   system, the grants; then the handshake.
7. **Component plugins are refused** with `NoRuntime`, reported as
   `Incompatible`, until the owner accepts a WebAssembly runtime. The
   evaluation of `TASK.md` 12.2 in the design document recommends
   wasmtime's LTS line for control-plane plugins, as ADR-0064 does, and
   processes for media plugins; it measured nothing, since no runtime
   could be added.
8. **The permission prompt** is a domain model (`ConsentPrompt`): one
   line per capability, elevated first, each with a stable catalog
   identifier `plugins.consent.<capability>` (with `_` for `-`, as the
   catalog writes identifiers); a check box for any elevated capability
   and any process plugin, whose prompt also says it runs as a program
   with the user's rights. The English texts are in the design document;
   the catalog entries come with the plugin screen.
9. **The example plugin** is a binary of `openrecord-plugins`
   (`openrecord-plugin-example`), not shipped (the release builds
   `openrecord-desktop` only), with one working mode and one mode per
   broken rule; integration tests start it.

## Options considered

### Transport

- **Standard input and output (chosen).** As above.
- **A named pipe or a local socket.** Lets a plugin keep its standard
  streams, but a name can be squatted or opened by another local
  program unless secured with a descriptor, which needs `unsafe` or a
  new crate. Not needed while one process serves one plugin.
- **Shared memory for control messages.** Needs `unsafe`; kept for
  frames and samples (ADR-0064).

### Encoding

- **JSON bodies (chosen).** `serde_json` is already a dependency; any
  language has a parser; strict derives refuse what the version does not
  define. Cost: parsing at control-message rates, which are low.
- **A binary format (CBOR, MessagePack, protobuf).** Smaller and
  faster, but a new dependency each, and none needed at these rates.
- **Newline-delimited JSON.** Simpler for scripts, but a frame's size is
  only known once read, so the cap is enforced late.

### Control-plane plugins without a runtime

- **Refuse components until a runtime is accepted (chosen).** Honest: a
  component manifest promises a sandbox this build cannot give.
- **Run a component's logic as a process.** Would present unsandboxed
  code as sandboxed. Refused.

## Consequences

- Plugins can be written in any language today, as processes; a crash,
  a hang or a flood stops only the plugin.
- A process plugin is not sandboxed: the prompt says so, and the
  signature checks of ADR-0064 are what make it accountable — not built
  yet. Confinement (AppContainer, restricted tokens) was not evaluated.
- Memory and processor time of a process are not limited until the
  job-object crate exists; a plugin that leaks memory is not caught.
- Protocol 1 has two calls. Scenes, outputs and chat need new calls,
  each a new protocol version, gated by the capabilities that already
  exist.
- The supervisor's `poll` starts processes, but never waits for a plugin,
  not even for its `welcome` (it did at first, which held up every other
  plugin): it belongs on a background thread, never the UI or a real-time
  thread.
- Follow-ups: wiring a supervisor and a `CallHandler` into the
  application behind `PluginHostPort`; persistent storage for `store`;
  developer mode for logs and standard error; the job-object crate and
  the media rings; the plugin screen and its catalog strings; fuzzing the
  frame decoder (`TASK.md` 13.6); the SDK crate and templates (12.5);
  the owner's decision on a WebAssembly runtime.

## Verification

- Unit tests in `crates/plugins`: protocol round trips, the documented
  wire form, frame length errors before the body is read, a frame of
  exactly 64 KiB, strict decoding (23 refused bodies, array forms
  included), errors free of frame content, call field rules; lifecycle transitions, back-off,
  window, re-enable, refusals out of turn; quota windows, log drops,
  storage replacement and limits; the runtime check.
- Unit tests in `crates/domain`: the prompt's order, check box, warning,
  update lines and distinct text identifiers.
- Integration tests `crates/plugins/tests/process_plugin.rs` (11), each
  starting the example plugin process on this machine: steady run with
  heartbeats, calls and a graceful stop; calls refused without their
  capability; a store over its quota; a crash restarted three times,
  then disabled, then enabled again by the user; a hang; a silent
  plugin; a bad frame; a wrong protocol and a wrong identifier; a flood;
  a missing executable; plugins refused before start.
- Run on Windows only.

### Not verified

- Linux and macOS: the process code is portable standard library code,
  but no test ran there.
- That no handle other than the pipes is inherited by the plugin
  process: on Windows `Command` does not restrict inheritance to a
  handle list.
- The permission prompt's texts: only their identifiers exist in code;
  the catalog entries wait for the plugin screen.
- Behaviour when Open Record itself crashes: the plugin process is not
  killed (no job object), and would end only when its pipes close.
- Anything about a WebAssembly runtime (section 9 of the design
  document).
- Throughput and latency of the protocol: no benchmark.

## Compliance and license notes

No dependency was added. The protocol and the example plugin are the
project's own. Third-party plugins keep their own licences (ADR-0064).

## References

- ADR-0064 and its references (wasmtime security, limits and support
  tiers; Windows job objects; AppContainer).
- Rust standard library: `std::process::Command`,
  `std::os::windows::process::CommandExt::creation_flags`.
- Microsoft, Process Creation Flags (`CREATE_NO_WINDOW`,
  `0x08000000`).
