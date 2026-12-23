# ADR-0233: Plugin packages as signed folders, the trust store and the registry index

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 12.4 (signed packages, hashes, trusted registry,
  install, update, rollback, uninstall, offline) and 12.5 (example
  plugins, SDK, templates); ADR-0064 (plugin ABI, packages, trust and
  the port), ADR-0086 (the manifest file), ADR-0215 (protocol 1 and the
  supervisor), ADR-0118 (the string catalog).
- **Code:** `crates/plugins/src/signature.rs`, `trust.rs`,
  `registry.rs`, `package.rs`, `host.rs`, `host/state.rs`, `sdk.rs`,
  `templates/plugins/` (since ADR-0306), `tests/example_plugins.rs`;
  `crates/ui/src/views/settings/plugins.rs` and its tests,
  `crates/ui/src/locale/english_plugins.rs` and `french_plugins.rs`.
- **Design documents:** [`docs/architecture/plugins.md`](../architecture/plugins.md),
  [`docs/guide/plugin-sdk.md`](../guide/plugin-sdk.md)
- **Supersedes / superseded by:** ADR-0346 (proposed) builds the package
  in one file this one left waiting, with a reader that only compares.

## Context

ADR-0064 fixed what a package holds (the manifest, a signature over it,
the files it hashes), the trust model (a trust store with registry and
publisher keys, a signed registry index with a growing sequence and an
expiry), the file layout of installed plugins and the
`PluginHostPort`. It left open the package's container, the exact
signature file, the formats of the trust store, the index and the
state, and how the host behaves offline.

Facts checked in the workspace:

- `ring` 0.17.14 is already a direct dependency of `openrecord-updates`
  (SHA-256 of installers, the OAuth entropy) and of rustls. It provides
  `digest::SHA256` and `signature::ED25519` with
  `UnparsedPublicKey::verify`, and `Ed25519KeyPair::from_seed_unchecked`
  for signing. `sha2` 0.11 is in `Cargo.lock` only through the Linux
  secret-service crates, so it is not built on Windows.
- No zip or tar reader is in `Cargo.lock` (`flate2` and `miniz_oxide`
  inflate streams; they read no archive). A single-file archive would
  need a new dependency.
- Protocol 1 (ADR-0215) has `notify` and `store` calls only. Frames,
  samples and packets need the shared memory rings of ADR-0064, which
  are not built. Adding a message is a new protocol version.

## Decision

### The package: a folder

Format 1 of a package is a folder holding `openrecord-plugin.json`,
`openrecord-plugin.sig` and exactly the files the manifest lists. The
single-file `.orplugin` of ADR-0064 waits for the owner's approval of a
zip or tar reader; its content will be this folder. The reader
(`package::check`) keeps ADR-0064's order: sizes; the signature, checked
over the manifest's bytes before they are parsed and only for a key
that may sign packages at all; the manifest, the key's right to sign
this plugin, the runtime, host API and system; then the folder — no
link or special file (`file_type` does not follow links), nothing
unlisted, every file with its size and SHA-256, 256 MiB in all. Files
are hashed while they are copied into staging, and the copy is what is
installed.

### Signatures and hashes through `ring`

`openrecord-plugins` depends on `ring` 0.17 directly, as
`openrecord-updates` does: no new crate. A signature file is exactly 96
bytes, the 64-byte Ed25519 signature then the 32-byte key it claims.
The signed message is a context text, a zero byte and the document:
`openrecord-plugin-manifest-v1` for manifests,
`openrecord-plugin-index-v1` for the index, so neither can be replayed
as the other. SHA-256 is checked against the FIPS 180-4 examples and
Ed25519 against RFC 8032 test 2.

### The trust store, `plugin-trust.json`

In the configuration folder, read strictly (64 KiB, no unknown or
repeated field, every key 64 lower-case hex digits, listed once):
`registry` (an `https` address and one to four keys that sign the
index) and `publishers` (a name, a key, and an optional identifier
prefix ending with a dot). A key has one scope. A missing file is an
empty store. The build ships no key: who holds the registry's key stays
the owner's decision (ADR-0064).

### The registry index

`index.json` and `index.sig`. Per plugin, the publisher key and a
`revoked` flag; per version, the manifest's SHA-256 (the manifest
hashes every file, so it stands for the package) and a `revoked` flag.
An index is accepted when a registry key signed it, it has not expired,
and its sequence is above the last one accepted, or equal with the same
bytes. A package the index lists is "from the registry"; a revoked
listing is refused even when a trusted publisher signed it. The last
accepted index is kept in `<data>/plugin-registry/`; once expired it
still vouches for what is installed, and its revocations still count,
but nothing new is reviewed or fetched through it.

Fetching goes through a `RegistrySource`. Built: `FolderRegistry` (a
mirror folder) and `OfflineRegistry`. A network source needs a
registry, which needs the owner's decisions; with `ureq` already in the
workspace (ADR-0036) it adds no crate.

### The host, `PackageHost`

Implements `PluginHostPort` over `<data>/plugins.json` (written to a
temporary file and renamed), `<data>/plugins/<id>/<version>/`,
`<data>/plugin-data/<id>/` and `<data>/plugin-staging/`. Install needs
every capability granted and leaves a new plugin disabled. An update
keeps the replaced version for a rollback and removes the one kept
before only after the new state is written; a failed update changes
nothing. Enable checks the installed files and the signature against
the trust store as it is now, then starts a `Supervisor`
(`start_enabled` does it at start and disables what fails). Rollback
checks the kept version the same way. Uninstall keeps the data folder
unless asked. A state file this build cannot read stops the host
(`Storage`) rather than being replaced.

Offline: installed plugins run, folder installs work, registry actions
(`refresh_registry`, `fetch`) return `RegistryError::Offline` and
change nothing. A refresh that is accepted disables installed plugins
whose version it revokes and returns their identifiers for a notice.

### The SDK and the examples

`sdk::PluginSession` is the plugin side of protocol 1 in Rust. Four
example binaries use it: a source, an audio effect, a widget and a
destination stub. Since protocol 1 carries no media, each makes its
media on its own side and reports through `store`; the integration test
packages, signs, installs, enables and runs each one. The guide
(`docs/guide/plugin-sdk.md`) holds the templates.

### The Settings page

Settings > Plugins lists every installed plugin from the
`PluginCatalog` the UI services hold (`UiServices::plugins`), read on
the background executor each time the page opens: name, state,
publisher and version, how it runs, the version kept for a rollback,
and the granted permissions in the words of the permission prompt
(`plugins.consent.*`, the identifiers `ConsentPrompt` names), storage
with its size, in English and French. A build without a catalog says
plugins are not available. The page installs nothing: the install
screen is still to come. Turning a plugin on after a permission prompt,
and turning it off, came with ADR-0256.

## Consequences

- No new third-party crate. `Cargo.lock` gains `ring` in the plugins
  crate's list.
- Package handling is tested in temporary folders only; the desktop app
  does not create a `PackageHost`, so no plugin runs in Open Record yet.
- **Needs the owner:** a zip or tar reader for single-file packages;
  the registry's operator, key custody and admission rules; a network
  registry source.
- Not built: job objects (memory and processor limits), media rings,
  a smaller SDK crate published apart from the host, templates for other
  languages tested by the workspace.

## Alternatives considered

- **Hand-written SHA-256 and Ed25519.** Rejected: `ring` is already
  built, audited and used for the same purpose by the updater.
- **A hand-written zip reader.** Rejected: an archive parser is attack
  surface that deserves a maintained crate and the owner's approval.
- **Hashing the whole package for the index.** A folder has no single
  byte stream; the manifest's SHA-256 covers every file through its
  list, so it is the package's identity.
