# ADR-0290: Plugins installed from their files in Settings

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** ADR-0064 (packages, trust, install and rollback rules),
  ADR-0233 (the package folder, the trust store, the registry index and
  the host), ADR-0256 (plugins in the app), ADR-0206 (file dialogs);
  `TASK.md` 12.4, 12.6 and 11.9.
- **Code:** `crates/application/src/services/plugin_catalog/install.rs`,
  `crates/application/src/ports/plugin_host.rs`,
  `crates/plugins/src/host.rs` and `package.rs`,
  `crates/ui/src/views/settings/plugins/manage.rs` and
  `manage_panels.rs`, `crates/ui/src/views/marketplace.rs`.
- **Tests:** `plugin_catalog/install_tests.rs`,
  `crates/plugins/src/host/tests/inspect.rs`,
  `crates/plugins/tests/manage_running_plugin.rs`,
  `crates/ui/src/views/settings/plugins/manage_tests.rs`,
  `apps/desktop/src/plugins_install_tests.rs`.

## Context

The host installs, updates, rolls back and uninstalls signed packages
(ADR-0233) and the app runs them (ADR-0256), but nothing in the app
called it: the only way to install a plugin was a program using the
host's API. The host's review copies the package into its staging folder
before the user has seen anything, a refused or abandoned review stayed
there until the next start, and an unsigned, a revoked and a wrongly
signed package were all reported in the same words.

A package is a folder, since a single-file package waits for the owner's
approval of an archive reader, and the system's dialog picks files or
folders, not both. No registry exists: no operator, address or key.

## Decision

1. **The user picks `openrecord-plugin.json`.** Settings > Plugins has
   Install from a file, and each installed plugin Update from a file.
   The manifest (or the signature file) stands for the folder that holds
   it; any other file is refused as no plugin. A single-file package can
   take the same path later.
2. **Checked and shown before anything is written.**
   `PluginHostPort::inspect` runs every check of a review, each file's
   hash included, and writes nothing. The question then shows the
   publisher, the version, the identifier, who vouches for the signature
   (the name the trust file gives the key, or the registry), every
   permission with those an update adds marked, what happens to the
   version installed, and for a program the warning and the box of
   ADR-0256. Only then does the host review: it checks again while it
   copies. A package whose manifest or signature state is no longer the
   one shown is refused and its copy removed (`PluginHostPort::discard`).
3. **Each refusal has its own reason**: not signed, not signed with a
   trusted key, withdrawn by the registry, a file missing, added or
   changed, a newer format, made for another version or system.
   `PluginHostError` gains `Unsigned`, `Revoked` and `NewerFormat`. A
   version withdrawn between its review and its install is refused.
4. **A running plugin is stopped before its files change**, and what
   takes its place is started; if the change cannot be saved, the plugin
   as it was is started again. A plugin that was on and was not started
   (a safe start) is not started by an update either. A new plugin is
   installed off: turning it on asks again, as ADR-0256 has it.
5. **Going back and uninstalling ask first.** A version that needs a
   permission the one removed did not ask for comes back turned off, as
   ADR-0064 has it, and the page says how to allow it. Uninstalling keeps
   the plugin's data unless a box is ticked; when some of it could not be
   deleted the page says so.
6. **Packages are checked without the host's lock**, so hashing one from
   a slow disk does not hold back the plugins that run.
7. **The Marketplace tab says what is missing**: no registry is set up,
   or one is named in the trust file and this build connects to none. It
   leads to Settings > Plugins and opens no connection.

## Consequences

- An installed plugin no longer needs a developer's program. The user
  still has to list a publisher's key in `plugin-trust.json` by hand, and
  start Open Record again: with no key trusted, every package is
  refused, and the page says so before a file is picked.
- A package is read twice, once to show it and once to install it.
- **Needs the owner:** a way to trust a publisher from the interface, and
  what the user is shown to decide it; the single-file package; the
  registry.
- Not verified: the page and the system's dialog on screen (no window was
  opened), a plugin of a real publisher.

## Alternatives considered

- **A dialog that picks the folder.** Windows shows no files in it, so
  the user cannot tell a package's folder from its parent, and a later
  single-file package would need a second button.
- **Showing the staged copy.** It is the copy that is installed, so
  nothing would be read twice, but it writes up to 256 MiB for a package
  the user may refuse.
- **Trusting the key of the package picked.** The person who made a
  hostile package would then choose the key it is checked with; whether
  and how the interface offers it is left to the owner.
