# ADR-0454: Script plugins, in JavaScript and Lua

- **Status:** Proposed. The owner asked for plugins in TypeScript, Go,
  JavaScript and Lua (2026-12-30).
- **Date:** 2026-12-30
- **Authors:** BuuDevOff
- **Related:** ADR-0064 (kinds of plugin), ADR-0215 (protocol 1), ADR-0269
  (the job object of a plugin), ADR-0311 (components), ADR-0398 (Linux and
  macOS), ADR-0448 (the `or` command), ADR-0451 (video filters).
- **Code:** `crates/plugin-scripts`; `apps/cli/src/script_host.rs`;
  `crates/plugins/src/{host,manifest,pack,sdk,supervisor}.rs`;
  `sdk/js/openrecord.d.ts`, `sdk/lua/openrecord.lua`.
- **Tests:** `apps/cli/tests/{run_scripts,script_failures}.rs`, through the
  package host and the system's launcher; `crates/plugin-scripts/src/tests.rs`
  and `tests/{offered,outside}.rs`; `crates/plugins/src/host/tests/script.rs`.
- **Supersedes / superseded by:** adds a third kind to ADR-0064.

## Context

A plugin was a program, built for each system and run with the user's rights,
or a WebAssembly component, which may only notify, store and make sound.
Showing a clock in a scene took a Rust project. Most people who would write a
small plugin know JavaScript or Lua and have no compiler.

## Decision

1. **A third kind, `script`.** The entry is one `.js` file, an ES module, or
   one `.lua` file, for every system. The package may hold other scripts,
   pictures and data. Manifest format 5, so an older Open Record says that the
   package is too new. A script may ask for every permission.
2. **It runs in a process of its own, which is `or`.** Open Record starts
   `or script-host <entry> --package <folder>` as any plugin: same launcher,
   same protocol, same supervisor. `or` already ships beside the app on the
   three systems. The command is hidden, and its arguments are Open Record's,
   never the package's. If `or` is missing the plugin is not turned on, and the
   user is told to install Open Record again.
3. **Two engines, built from their sources:** QuickJS-NG through `rquickjs` and
   Lua 5.4 through `mlua`, both MIT. Neither compiles to machine code, so no
   memory is both written and run.
4. **A script can do what it is offered, and nothing is offered but this:** the
   language, the files of its own package that the manifest lists, and what
   protocol 1 does, checked by Open Record as for any plugin. No file, network,
   process, environment or timer. Lua has no `io`, `package` or `debug`, no
   `dofile` or `loadfile`, only four functions of `os`, and `load` takes text
   alone, as Lua does not check compiled code. JavaScript has neither `std` nor
   `os`.
5. **Limits.** The engine has the memory of the manifest, 64 MiB by default,
   pictures it makes included; its process has 192 MiB more, for the host and
   the media on their way. One call lasts 1 second. The engine is interrupted
   then, and a script that still does not return, because it catches the error
   or is inside one long search, is ended with its process by another thread.
   The time spent waiting for Open Record does not count.
   What is made of a script's texts outside the engine is bounded too: 64 KiB
   for a log line, a message, a path and all the settings together. Memory lent
   to a script cannot be moved to a buffer of its own: `ArrayBuffer` keeps only
   the methods on a list, so that a later engine adds none unseen. Reading an
   error counts as a call, as it may have getters, and an engine whose script
   failed to load is not taken down, which would run what it left behind.
6. **An error is told with its file and line.** `failed`, a new last message of
   protocol 1 in host API 0.1.3, carries one line of 256 characters at most:
   `main.js:12: ReferenceError: x is not defined`. The notification of a plugin
   that stopped quotes it. Any plugin may send it.
7. **No copy for each value.** The engine is given the memory the pixels were
   read into, and its answer is written to the pipe from where it is. That
   memory is taken back when the function returns. `recolor` and `colorMatrix`
   work on every pixel outside the script.
8. **TypeScript is turned into JavaScript when the plugin is packed**, and a
   plugin in Go is a program, as before.

## The sandbox, exactly

The consent prompt says that a script runs in a sandbox and can do only what is
listed. On Windows two walls hold that: the engine, which offers nothing else,
and the process, which has a memory limit, a share of the processor and low
integrity (ADR-0269). **On Linux and macOS there is only the first.** A flaw in
QuickJS or in Lua that lets a script run code of its own would give it the
user's rights there, and on Windows what a plugin that is a program can do.
Neither engine was made for hostile code first, so their advisories have to be
followed as those of wasmtime are.

A script that holds no permission can still show the user one line, by failing.
It is quoted as the plugin's own error, and the fourth in 10 minutes turns the
plugin off.

## What it costs

Measured on 2026-12-30 on the development computer (Windows 11, 16 threads,
**busy with other builds**, 69 to 88 % of the processor), a debug build whose
engines are optimized, the median of 200 rounds through the confined launcher:

| | JavaScript | Lua | A Rust plugin |
|---|---|---|---|
| A picture of 1920 x 1080 | 4.8 ms | 4.1 ms | 5.7 ms |
| 1920 x 1080 filtered, untouched | 3.0 ms | 2.7 ms | 3.1 ms |
| 1920 x 1080, `recolor` | 4.8 ms | 4.7 ms | |
| 480 stereo samples, a loop over each | 0.34 ms | 0.59 ms | 0.23 ms |
| A loop over one channel | 1280 x 720: 112 ms | 640 x 360: 83 ms | |

The pictures of the Rust plugin are drawn by unoptimized code, so its first
line is no advantage of the scripts. A loop over pixels is far too slow for a
moving picture in either language: the guide says so. No release build was
measured.

## Options considered

- **Scripts inside Open Record's process.** Faster by a pipe, but an endless
  loop or a flaw of the engine would be Open Record's.
- **V8 or Deno.** Much faster loops, for a far larger program and a compiler
  that needs memory both written and run.
- **LuaJIT.** Faster, but Lua 5.1, and its `ffi` and compiler are doors to
  close.
- **A JavaScript engine compiled to WebAssembly**, in the sandbox of
  components. A stronger wall, but slower, and components take part in no
  picture yet. It stays possible: the scripts would
  not change.
- **A program apart from `or`.** One more file to ship and to sign.

## Consequences

- One adapter now uses another: `openrecord-plugin-scripts` is a plugin's side
  of protocol 1, and the kit for that is in `openrecord-plugins`, with the
  protocol both sides share. `xtask check-architecture` allows this pair and no
  other. A crate for the kit alone would undo the exception.
- The AppImage now holds `or` too: it did not, and no script would have run.
- Two C libraries are built into `or`, not into the app.
  `tools/release/about.hbs` holds their notices and those of the crates that
  only `or` links, by hand: the notices are made from the app's dependencies.
- `failed` is in host API 0.1.3, which was not released before.
- **Not verified:** Linux and macOS, where nothing was built or run; a release
  build, and one with the C runtime inside; `or` started from a real
  installation; a script in a real scene, mixer or stream.
