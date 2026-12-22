# ADR-0256: Plugins run in the app, after a permission prompt

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** ADR-0064 (plugin capabilities, lifecycle and isolation),
  ADR-0215 (the stdio host interface, the supervisor and the permission
  prompt), ADR-0233 (packages, the trust store and the Plugins page),
  ADR-0219 (safe mode), ADR-0063 (the data folder), ADR-0206 (in-app
  notifications), ADR-0269 (plugin processes in a job object);
  `TASK.md` section 12.
- **Code:** `crates/plugins/src/runtime.rs` (`PluginRuntime`),
  `crates/plugins/src/host.rs` (`PackageHost::poll`, `PluginChange`,
  `any_enabled`, `is_idle`, `stop_all`, `HostConfig::restart`),
  `crates/application/src/services/plugin_catalog/events.rs`
  (`PluginEvents`), `crates/ui/src/views/settings/plugins.rs` and
  `plugins/consent.rs`, `crates/ui/src/native/plugin_watch.rs`,
  `apps/desktop/src/plugins.rs`.
- **Tests:** `crates/plugins/tests/plugin_runtime.rs` (the example
  plugin process, packaged and signed), `apps/desktop/src/plugins_tests.rs`
  (composition, no process), `crates/ui/src/views/settings/plugins/tests.rs`,
  `crates/ui/src/native/plugin_watch.rs` (tests),
  `crates/application/src/services/plugin_catalog/events.rs` (tests).

## Context

The package host, the supervisor and the Plugins page existed, but the
shipped app opened no host: the page said plugins were not available,
nothing polled a supervisor, and a plugin turned off after too many
faults was still saved as enabled, so a host that started the enabled
plugins at launch would have started it again.

## Decision

1. **The composition root opens the host** on `<config>/data` with the
   trust store `<config>/plugin-trust.json` (an unreadable store trusts
   no key), and hands the Plugins page a `PluginCatalog` over a
   `PluginRuntime`. Opening reads `plugins.json` and creates the host's
   folders; it starts no process. Without a config directory, or when
   the host cannot open, there is no catalog and the page says so.
2. **Nothing runs at launch unless the user turned it on before**, and
   nothing in safe mode (here the `--safe-mode` argument; the start
   history's safe mode reaches it once the lifecycle wiring passes its
   mode in). Plugins turned on before are started on a thread of their
   own after their files and signatures are checked again; one that
   fails is turned off and the user is told why.
3. **A polling thread runs only while a plugin has something to do**:
   starting, running, or waiting for a restart. It polls the host every
   20 ms, starts when the user turns a plugin on (the runtime stands in
   front of the host as the plugin host port and wakes it), and ends when
   none is left. Exiting stops every plugin and keeps what the user
   turned on.
4. **What plugins ask, once the supervisor checked it**: a notification
   becomes an event shown in the window under the plugin's name; a store
   is written to `store/<key>` in the plugin's data folder through a
   temporary file; log lines are dropped (developer mode is off).
5. **The permission prompt comes before every turn on** from the Plugins
   page, in the plugin's row: the domain's `ConsentPrompt` lines for
   every capability the manifest asks for (turning on grants all or
   none), elevated first, in the catalog's words; for a media plugin the
   warning that it runs as a program with the user's rights; and when
   the prompt needs it, a box to tick before Allow and turn on. Cancel or
   Escape turns nothing on. A plugin that is on has Turn off, without a
   prompt.
6. **Crashes are told and contained**: the host's poll reports state
   changes; a plugin that stopped becomes a warning notification ("starts
   again in a moment"), a plugin turned off after the fourth stop within
   10 minutes becomes a failure notification and is saved as disabled,
   so the next launch does not start it. Plugin notifications are not
   told outside the window, since their text comes from the plugin. The
   Plugins page reads the list again whenever the catalog's events'
   revision changes while it is shown.

## Consequences

- The shipped app can run installed plugins; installing them from the
  page is still to come (the page lists it as later).
- The restart policy is part of `HostConfig`, so tests turn a crashing
  plugin off in milliseconds; the app keeps ADR-0064's 1, 5 and 30 s.
- The example plugin reads its mode from `example-mode` in its working
  folder when started without an argument, as a package entry is.
- Not verified: the app with a real installed plugin on a user's
  machine (no window was opened); the safe mode decided by failed starts
  until the lifecycle wiring passes its mode in.
