# ADR-0311: Component plugins run in a wasmtime sandbox, under the same supervisor

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 12.2 and 12.3; ADR-0064 (the two kinds of
  plugin, the world `openrecord:plugin`, the limits), ADR-0086 (the
  capability gate), ADR-0215 (protocol 1 and the supervisor), ADR-0233
  (packages), ADR-0256 (plugins in the app), ADR-0269 (the launcher
  port); `docs/research/upstream-audit.md` (wasmtime).
- **Code:** `crates/plugins/src/component.rs`, `component/sandbox.rs`,
  `component/budget.rs`, `component/pipe.rs`;
  `crates/plugins/wit/openrecord-plugin.wit`;
  `crates/plugins/components/run_counter.wat`; `supervisor.rs`,
  `host.rs`; `LimitHit::CallTime` in
  `crates/application/src/ports/plugin_process.rs`.
- **Tests:** `component/tests.rs`, `component/pipe.rs`,
  `tests/component_plugins.rs`, `tests/component_world.rs`,
  `apps/desktop/src/plugins_component_tests.rs`.
- **Supersedes / superseded by:** replaces decision 7 of ADR-0215
  (component plugins refused for want of a runtime).

## Context

ADR-0064 decided that control-plane plugins are WebAssembly components
run inside Open Record, and media plugins separate processes. Only the
second kind ran: a component's package was refused with "needs a
different version of Open Record", because a WebAssembly runtime is a new
dependency. The owner allowed wasmtime on 2026-12-22.

A process plugin can read what the user can read and use the network,
whatever it was granted. A component cannot: that difference is why this
kind exists.

## Decision

1. **wasmtime 48, the long-term-support line**, with
   `default-features = false` and `component-model`, `cranelift`,
   `runtime`, `std`. Left out: WASI (a crate of its own), async, threads,
   garbage collection, the compilation cache, the pooling allocator,
   profiling, debugging, the text format.
2. **A launcher, not a second supervisor.** `ComponentLauncher`
   implements the `PluginLauncher` port of ADR-0269. It runs the
   component on a thread and speaks protocol 1 for it, on two pipes in
   memory. The supervisor, the gate, the quotas, the lifecycle, the
   restarts, the runtime and the Plugins page are the ones of process
   plugins, unchanged. A component keeps this launcher even when the host
   is given the system's: its file is never started as a program.
3. **The world is `openrecord:plugin@0.1.0`**
   (`wit/openrecord-plugin.wit`): the interfaces `log`, `notify`
   (`show`) and `storage` (`store`, `load`), and two exports, `init` once
   and `tick` after each heartbeat, about once a second. ADR-0064 named
   the second export `on-event`; one function per event lets a later
   version add events without changing a type older components use.
   `load` has no equal in protocol 1, where a process reads its own
   folder: the component's side reads the one file named by the key.
4. **Nothing else is linked.** No WASI, so no file, socket, clock,
   random number, environment or standard stream. ADR-0064 planned
   WASI's clocks and random: they are not given, since no permission
   covers them. `tick` is a component's only sense of time.
5. **Checked before it is shown.** When a package is inspected or
   reviewed, after its signature and hashes, its component is compiled
   and its type compared with the world, without running it: an import
   outside `openrecord:plugin`, an interface its manifest's capabilities
   do not justify, a function of another shape, or a missing export
   refuses the package. The same check runs at each start.
6. **Limits.**
   - *Time.* Epoch interruption. A thread advances the engine's epoch
     every 10 ms while a call runs, and sleeps between calls. A call that
     outlives the manifest's `call_budget_ms` is stopped, a fault of its
     own (`Limit(CallTime)`). Waiting for the host's answer is not
     counted. Ticks are counted, not clock time, so a machine too busy to
     run the ticking thread does not fail a plugin.
   - *Memory.* A `ResourceLimiter` over all memories and tables, at the
     manifest's `memory_bytes`. Past it the plugin is stopped
     (`Limit(Memory)`), as a process is.
   - *Everything else.* At most 32 instances, memories and tables, 256
     KiB handed to the host in one call, 8 MiB of component file, half a
     megabyte of stack (wasmtime's default). The message, log,
     notification and storage quotas are the supervisor's.
7. **One engine per plugin.** Stopping one advances its own epoch and
   touches no other. Turning a plugin off stops its code within a tick,
   wherever it is.
8. **30 seconds to start** instead of 5, since the component is compiled
   then. Precompiled code is not kept (ADR-0064).
9. **The example is written by hand** in the WebAssembly text format
   (`components/run_counter.wat`) and built by the `wat` crate, a
   dev-dependency: no WebAssembly target or tool is needed here or in CI.
   `openrecord-plugin-pack` packages a component as it does a program,
   after the check of decision 5.

## What it costs

Read or measured on 2026-12-22, on Windows x86_64, on a machine busy with
other builds, so times are upper bounds:

| | |
|---|---|
| Version | wasmtime 48.0.12, MSRV below the pinned 1.100.1 |
| Licences | `cargo deny check` passes (licences, bans, sources, advisories) with no change to `deny.toml`: `Apache-2.0 WITH LLVM-exception`, MIT, Apache-2.0, BSD-3-Clause, Zlib, Unicode-3.0 |
| Crates added to `Cargo.lock` | 49, two of them for the tests only (`wat`, `wast`) |
| Size | 9.7 MB more in a program that does nothing else, with the release profile (125 KB without, 9.8 MB with) |
| Build | 5 min 42 s for that program and all of wasmtime, release profile, 4 jobs |
| Creating an engine | 0.2 ms |
| Compiling the example (1,274 bytes) | 6.8 ms |
| Calling `tick` | 0.9 µs |

The size of Open Record's own installer was not measured: the release
build was not run.

## Options considered

- **wasmi**, an interpreter: smaller, no code generation at run time.
  ADR-0064 chose wasmtime for its component model, its security process
  and its 24 months of backports; wasmi's component support was not
  evaluated.
- **Fuel** instead of epochs: it counts instructions, so it needs no
  thread, but the manifest's budget is in milliseconds, and wasmtime's
  documentation says it is slower.
- **Signal handlers off** (`signals_based_traps(false)`): wasmtime then
  installs no process-wide handler, but turns off its Spectre
  mitigations. The default is kept: on Windows a vectored exception
  handler that only takes faults of compiled WebAssembly. It is
  installed when the first component is checked or started, never at
  launch.
- **A process for components too**: a second boundary against a bug of
  the runtime. It costs a helper executable and its confinement; it can
  be added behind the same port.

## Consequences

- A control-plane plugin can now be installed with only the powers the
  user reads in the prompt, which now says for this kind that it runs in
  a sandbox and can do nothing else.
- **A bug in wasmtime is a bug in Open Record.** Its advisories have to
  be followed, on the long-term-support line, and each patch release
  taken. The release build aborts on a panic, so a panic inside wasmtime
  would close the app: the supervisor cannot contain that.
- Memory used by compiled code and by wasmtime itself is not counted in
  a plugin's limit; the file size bounds it.
- Compiling cannot be interrupted. Turning off a plugin that is being
  compiled returns after at most three quarters of a second (half a
  second for its goodbye, a quarter for its thread), and its thread ends
  when the compiler does. Compiling has no time limit of its own when a
  package is checked: code nested on purpose is slow to compile. An
  unoptimised build took 25 seconds for 20,000 nested `if`, and did not
  run out of stack. The signature is checked first, so such a package
  comes from a publisher the user trusts.
- `scenes`, `outputs` and `chat` are not in the world yet: protocol 1
  has no call for them, for a process either. A component that imports
  one is refused as needing another version of Open Record.
- Components built for `wasm32-wasip2` import WASI and are refused.

## Not verified

- A component made by a compiler (Rust, Go, C) rather than by hand.
- Windows on ARM, Tier 3 in wasmtime. The tests ran on Windows x86_64
  here, and on Linux and macOS in CI (run 51172894519).
- The app's window with a component installed: the tests drive the
  services the window uses.
