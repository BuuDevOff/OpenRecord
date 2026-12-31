# ADR-0456: A small crate for plugins

- **Status:** Proposed
- **Date:** 2026-12-31
- **Authors:** BuuDevOff
- **Related:** ADR-0002 (the layers), ADR-0215 (protocol 1), ADR-0311
  (components, Wasmtime), ADR-0454 (the script host).
- **Code:** `crates/plugin-kit`, `crates/plugins/src/protocol.rs`,
  `crates/plugins/src/protocol/settings.rs`, `xtask/src/architecture.rs`.
- **Tests:** those of `crates/plugin-kit`, `crates/plugins/src/protocol/tests.rs`.
- **Supersedes / superseded by:** none.

## Context

A plugin in Rust depended on `openrecord-plugins`. That crate is the host: a
widget of 40 lines built Wasmtime and its compiler, the domain and the
application, and saw the host's own types. A plugin needs the messages and its
side of the connection, nothing else.

## Decision

1. **`openrecord-plugin-kit` holds `protocol` and `sdk`**: the messages, their
   framing, their limits, the raw bytes, and `PluginSession`. It depends on
   `serde`, `serde_json` and `thiserror`, and on no crate of the workspace. It is
   a layer of its own in `xtask`, which refuses anything more.
2. **The host depends on the kit**, never the other way, and has the same types
   at the same paths: `openrecord_plugins::protocol` and
   `openrecord_plugins::sdk`. A plugin written before builds as it is.
3. **What needs the domain stays in the host**: `read_settings`, and the viewers
   of a platform as a plugin is told them. The kit says two rules again, for
   settings and for storage keys, so that `Call::is_well_formed` answers the same
   without the domain. Tests of the host hold both to the same answers.
4. **Enums that may grow are `#[non_exhaustive]`**: `Event`, `HostMessage`,
   `PluginMessage`, `Call`, `Setting`, `Outcome`, `Refusal`, `SdkError` and
   `ProtocolError`. A new event or refusal then breaks no plugin.
5. **A plugin can read the host API** it speaks to: `PluginSession::host_api`,
   and `host_api_is_at_least` to compare it.

Nothing changes on the pipe: same messages, protocol 1, host API 0.1.3.

## Options considered

- **The kit on top of `openrecord-domain`**: no rule said twice, but every plugin
  would build the domain and `openrecord-media-core`, and a change in the domain
  could break it.
- **Features of `openrecord-plugins` that turn the host off**: the host would be
  the default, or every user of the crate would have to ask for it, and nothing
  would keep the plugin side free of the host.

## Measured

`cargo build --release -j 8` of the `widget` template from nothing, crates
already downloaded, Windows 11, 2026-12-31, one run each:

| Depends on | Packages in its lock file, itself included | Time |
|---|---|---|
| `openrecord-plugins` | 149 | 102 s |
| `openrecord-plugin-kit` | 16 | 8 s |

## Consequences

- A plugin that matched one of these enums without a `_` arm has to add one. The
  templates and the viewer counter had theirs.
- The compiler no longer lists the places of the host to change when a message is
  added, since the host is another crate now. Its `_` arms refuse what they do
  not know, as a message out of turn or a call that is not valid.
- A new kind of setting is added in the domain, in the kit and in
  `read_settings`. Without the last one the host refuses it.
- A field added to a variant still breaks a plugin that builds it, such as
  `Setting::Toggle`.
- `impl From<&PlatformViewers> for Audience` is gone, since neither type is the
  host's now. Only the host used it.
- Cargo still downloads the whole repository for the kit: it is not on crates.io.
