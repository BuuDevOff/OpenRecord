# Open Record plugin SDK

How to write, package, sign and install an Open Record plugin today.
Written against `main` as of 2026-12-22. The design is in
[`docs/architecture/plugins.md`](../architecture/plugins.md),
[ADR-0064](../adr/0064-plugin-abi-manifest-capabilities-and-isolation.md),
[ADR-0215](../adr/0215-plugin-host-interface-over-stdio.md) and
[ADR-0233](../adr/0233-plugin-packages-trust-and-registry.md), all
proposed.

**What works and what does not.** A plugin is a separate program that
speaks protocol 1 on its standard input and output. The host checks its
package, installs it, starts it under a supervisor, answers its
heartbeats and serves two calls: `notify` and `store`. **No frame, no
audio sample and no packet crosses to Open Record yet**: the shared
memory rings that will carry media (ADR-0064) are not built. The
desktop app opens the plugin host, runs the installed plugins the user
turns on in Settings > Plugins after a permission prompt, and shows
their notifications (ADR-0256); it does not install packages yet. The
four examples below make their media on their own side and report what
they made through their storage, which the tests read. How the host
works inside the app is in the developer guide's
[plugins page](../dev/plugins.md).

## Contents

1. [The four examples](#the-four-examples)
2. [A plugin in Rust](#a-plugin-in-rust)
3. [Protocol 1 for other languages](#protocol-1-for-other-languages)
4. [The package](#the-package)
5. [Signing and trust](#signing-and-trust)
6. [The registry](#the-registry)
7. [Install, update, roll back, uninstall](#install-update-roll-back-uninstall)
8. [Templates](#templates)

## The four examples

Each is a binary of `crates/plugins` (`src/bin/`), built with the
workspace and never shipped. `crates/plugins/tests/example_plugins.rs`
packages each one, signs it with a test key, and has the package host
review, install, enable, run, disable and uninstall it.

| Binary | Identifier | Capabilities | What it does |
|---|---|---|---|
| `openrecord-plugin-example-source` | `org.openrecord.example.source` | `video-source`, `notify`, `storage` | draws 30 frames of a moving bar, 64 x 36 RGBA; stores `frames` = `30` and `frame-bytes` = `276480`; notifies "Test pattern ready" |
| `openrecord-plugin-example-audio-effect` | `org.openrecord.example.gain` | `audio-effect`, `storage` | halves (-6.02 dB) a 480-sample block of a 1 kHz sine at 48 kHz; stores `peak-in` = `1.000` and `peak-out` = `0.500` |
| `openrecord-plugin-example-widget` | `org.openrecord.example.widget` | `storage` | counts heartbeats and stores the widget's text, `widget.text` = `Ticks: 1` to `Ticks: 3` |
| `openrecord-plugin-example-destination` | `org.openrecord.example.destination` | `read-output-state`, `notify`, `storage` | a stub: notifies "Destination stub ready", stores `packets` = `0`, logs a line, waits |

Run them through the test, never by hand: a plugin waits for the host's
`hello` on its standard input.

```sh
cargo test -p openrecord-plugins --test example_plugins
```

## A plugin in Rust

`openrecord_plugins::sdk::PluginSession` is the whole kit:

- `PluginSession::connect(stdin, stdout, id, version)` waits for `hello`
  and answers `welcome` with the manifest's identifier and version;
- `session.holds("notify")` says whether a capability was granted;
- `session.request(call)` sends a request and waits for its reply,
  answering heartbeats meanwhile; a refusal (`not-granted`,
  `over-quota`, `invalid`, `failed`) is an answer, not an error; more
  than 10 notifications in a minute are `over-quota`;
- `session.log(text)` sends a log line (kept in developer mode only);
- `session.next_event()` answers the next heartbeat (`Event::Tick`) or
  says goodbye to a shutdown (`Event::Shutdown`); exit then.

Never print to standard output: it carries the protocol. Standard error
is dropped. The process starts with an empty environment, in its data
folder (`<data>/plugin-data/<id>/`).

## Protocol 1 for other languages

Each message is a frame: a 4-byte little-endian length from 1 to
65,536, then that many bytes of one UTF-8 JSON object whose `"type"`
names the message. Unknown fields, a field twice, a byte order mark or
anything after the object is refused, and the plugin is stopped.

| Direction | Message | Fields |
|---|---|---|
| host to plugin | `hello` | `protocol` (1), `host_api` (`"0.1.0"`), `plugin_id`, `granted` (names) |
| plugin to host | `welcome` | `protocol`, `plugin_id`, `plugin_version` (the manifest's) |
| host to plugin | `ping` | `seq` |
| plugin to host | `pong` | `seq` (within 2 seconds) |
| plugin to host | `request` | `id`, `call`: `{"op":"notify","text"}` or `{"op":"store","key","value"}` |
| host to plugin | `reply` | `id`, `outcome`: `"done"` or `{"refused":"not-granted"}` and the like |
| plugin to host | `log` | `text` |
| host to plugin | `shutdown` | none |
| plugin to host | `goodbye` | none, then exit |

The host stops a plugin that is silent for 5 seconds after `hello`,
misses a `pong`, sends more than 200 messages in a second, or breaks a
rule; it starts it again after 1, 5 and 30 seconds, and disables it
after a fourth fault within 10 minutes. Texts are 1 to 256 characters
without control characters; storage keys 1 to 64 bytes of `a-z`, `0-9`,
`-`, `_`, `.`, starting with a letter or a digit.

## The package

A package is a folder (a single-file archive waits for the owner's
approval of a zip or tar reader, ADR-0233):

```text
notes/
  openrecord-plugin.json   the manifest
  openrecord-plugin.sig    the signature, 96 bytes
  bin/notes.exe            every file the manifest lists, nothing else
```

The manifest, format 1 (`docs/architecture/plugins.md` section 2):

```json
{
  "format": "openrecord.plugin",
  "version": 1,
  "id": "org.example.notes",
  "name": "Notes",
  "plugin_version": "1.0.0",
  "publisher": "Example",
  "license": "MIT",
  "kind": "media-process",
  "host_api": "0.1.0",
  "capabilities": ["notify", {"storage": {"quota_bytes": 65536}}],
  "entry": {"windows-x86_64": "bin/notes.exe"},
  "files": [
    {"path": "bin/notes.exe", "size": 412345, "sha256": "<64 hex digits>"}
  ]
}
```

The host refuses a package with a file or folder the manifest does not
list, a link, a listed file missing or of another size or SHA-256, more
than 256 MiB in all, a manifest over 64 KiB, or an entry for another
system. `openrecord_plugins::manifest::encode` writes a manifest and
`openrecord_plugins::package::write_package` a signed package folder.

## Signing and trust

`openrecord-plugin.sig` holds a 64-byte Ed25519 signature (RFC 8032)
then the 32-byte public key. What is signed is the ASCII text
`openrecord-plugin-manifest-v1`, a zero byte, then the exact bytes of
`openrecord-plugin.json`. The manifest hashes every file, so the
signature covers the whole package. Keep the 32-byte secret seed
offline; `openrecord_plugins::signature::SigningKey::from_seed` signs.

The user decides whom to trust in `plugin-trust.json`, in the
configuration folder:

```json
{
  "format": "openrecord.plugin-trust",
  "version": 1,
  "registry": {"url": "https://plugins.example.org/v1/", "keys": ["<64 hex>"]},
  "publishers": [
    {"name": "Example", "key": "<64 hex>", "id_prefix": "org.example."}
  ]
}
```

A publisher key signs only packages whose identifier starts with its
`id_prefix`; a registry key signs only the index. Unsigned packages are
refused, except a component in developer mode, and this build runs no
components. Open Record ships no key: who holds the registry's key is
the owner's decision (ADR-0064).

## The registry

A registry publishes `index.json`, signed like a manifest but with the
text `openrecord-plugin-index-v1`, in `index.sig`:

```json
{
  "format": "openrecord.plugin-index",
  "version": 1,
  "sequence": 12,
  "expires": 1767225600,
  "plugins": [
    {
      "id": "org.example.notes",
      "publisher_key": "<64 hex>",
      "versions": [
        {"version": "1.0.0", "manifest_sha256": "<64 hex>", "revoked": false}
      ]
    }
  ]
}
```

`sequence` only grows and `expires` is in seconds since 1970: an older,
replayed or expired index is refused. A version the index lists with
its manifest's SHA-256, signed by the publisher key it names, installs
as "from the registry"; a revoked version is refused and, at the next
refresh, disabled where installed. Only a mirror folder
(`FolderRegistry`) is built; there is no network registry yet.

## Install, update, roll back, uninstall

`openrecord_plugins::host::PackageHost` implements the application's
`PluginHostPort`, which `PluginCatalog` drives:

- **review** checks the package and copies it into staging, hashing as
  it copies; nothing is installed;
- **install** needs every capability granted, installs disabled, and an
  update keeps the version it replaces for a rollback;
- **enable** hashes the installed files and checks the signature again,
  then starts the process; a changed file refuses the start;
- **roll back** returns to the kept version; **uninstall** removes the
  versions and keeps the data folder unless asked;
- **offline**, installed plugins run and folder installs work; registry
  actions fail and change nothing.

## Templates

### Cargo.toml

```toml
[package]
name = "notes-plugin"
version = "1.0.0"
edition = "2021"

[dependencies]
openrecord-plugins = { git = "https://github.com/BuuDevOff/OpenRecord" }
```

The crate is not published on crates.io; depending on it from Git pulls
the host's dependencies too. A smaller SDK crate is future work.

### src/main.rs

```rust
use std::io;
use std::process::ExitCode;

use openrecord_plugins::protocol::Call;
use openrecord_plugins::sdk::{Event, PluginSession, SdkError};

const PLUGIN_ID: &str = "org.example.notes";
const PLUGIN_VERSION: &str = "1.0.0";

fn main() -> ExitCode {
    match run() {
        Ok(()) | Err(SdkError::Shutdown) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

fn run() -> Result<(), SdkError> {
    let mut session = PluginSession::connect(
        io::stdin().lock(),
        io::stdout().lock(),
        PLUGIN_ID,
        PLUGIN_VERSION,
    )?;
    if session.holds("notify") {
        session.request(Call::Notify { text: "Notes ready".into() })?;
    }
    while let Event::Tick(_) = session.next_event()? {
        // Work between heartbeats; answer within 2 seconds.
    }
    Ok(())
}
```

### A packaging program

```rust
use openrecord_domain::plugin::{
    Capability, PluginId, PluginKind, PluginLimits, PluginManifest, PluginVersion, VersionRange,
};
use openrecord_plugins::manifest::{encode, Entry, PackageFile, PackagePath, Target};
use openrecord_plugins::package::write_package;
use openrecord_plugins::signature::SigningKey;

fn main() -> std::io::Result<()> {
    let binary = std::fs::read("target/release/notes-plugin.exe")?;
    let manifest = PluginManifest {
        id: PluginId::parse("org.example.notes").unwrap(),
        name: "Notes".into(),
        version: PluginVersion::new(1, 0, 0),
        publisher: "Example".into(),
        license: "MIT".into(),
        kind: PluginKind::MediaProcess,
        host_api: VersionRange::compatible_with(PluginVersion::new(0, 1, 0)),
        capabilities: vec![Capability::Notify],
        limits: PluginLimits::DEFAULT,
    };
    let entry = "bin/notes.exe";
    let target = Target::current().expect("a system a manifest can name");
    let bytes = encode(
        &manifest,
        &Entry::PerTarget(vec![(target, PackagePath::parse(entry).unwrap())]),
        &[PackageFile::of(entry, &binary).unwrap()],
    );
    // The 32-byte secret seed, kept out of the repository.
    let seed: [u8; 32] = std::fs::read("publisher.seed")?.try_into().unwrap();
    write_package(
        std::path::Path::new("dist/notes"),
        &bytes,
        &[(entry, &binary)],
        Some(&SigningKey::from_seed(&seed)),
    )?;
    Ok(())
}
```

The Rust templates follow the example binaries, which the tests build
and run; the templates themselves are not compiled by the workspace.
