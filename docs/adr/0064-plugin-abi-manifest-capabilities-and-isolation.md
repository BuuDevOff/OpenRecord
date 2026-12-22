# ADR-0064: Plugin ABI, manifest, capabilities and isolation

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-13
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 2.1h (this ADR), section 12 (plugin
  architecture and marketplace), 13.5 (threat model, plugins included),
  13.6 (fuzzing of parsers and IPC); ADR-0002 (hexagonal architecture);
  ADR-0014 (OS credential store); ADR-0016 (the virtual camera's shared
  memory frame ring, the precedent for media plugins); ADR-0063
  (directories, file conventions); ADR-0065 (notifications);
  `docs/research/upstream-audit.md` on this branch (wasmtime `v51.0.1`).
- **Supersedes / superseded by:** none

## Context

`TASK.md` section 12 asks for:

1. a versioned manifest, a capability model, an SDK and a stable host
   interface, with no unstable Rust ABI across binaries;
2. an evaluation of a WASM sandbox for control-plane extensions and
   isolated native processes for performance-critical media plugins;
3. lifecycle, permissions, resource quotas, crash containment and
   compatibility checks;
4. signed packages, hashes, a trusted registry, install, update,
   rollback, uninstall and offline behaviour;
5. example plugins and the SDK documentation;
6. a supply-chain threat model, and no arbitrary silent code execution.

This ADR decides 1 to 4 and 6 at the level of formats, boundaries and
ports. The examples, the SDK crate and the registry service come later.

What exists today:

- `crates/plugins` (`openrecord-plugins`, an adapter in
  `xtask/src/architecture.rs:51`) holds a placeholder `PluginHost`
  struct, `#![forbid(unsafe_code)]`, and depends on `serde` and
  `serde_json`.
- `crates/application/src/ports/plugins.rs` holds an unused stub,
  `PluginsPort` with an async `list()` of
  `PluginDescriptor { id, name, version }`. It stays unchanged; removing
  it is the owner's decision.
- Adapters may depend on the domain, media-core, the application layer
  and GPU interop, never on another adapter
  (`xtask/src/architecture.rs:82`). The domain may use only `serde` and
  `thiserror` (`:100`).
- `docs/research/upstream-audit.md` (same branch) audited wasmtime
  `v51.0.1` (commit `af889753ac9218cb98eb0ed3ffd5e26ee8650c3e`):
  licence Apache-2.0 WITH LLVM-exception, which `deny.toml` allows;
  transitive licences not checked; 36 and 48 are long-term support
  lines; MSRV 1.95.0 for 48.0.11 and 1.97.0 for 51.0.1, below the pinned
  1.100.1 (`rust-toolchain.toml`). It left the choice of release line to
  this ADR.

What the sources read for this ADR say:

- **Component model.** Components are "shared-nothing": a component
  cannot export its memory, and values cross the boundary through the
  canonical ABI. Interfaces and worlds are written in WIT, in a package
  named `namespace:name@semver`; items can carry `@since`, `@unstable`
  and `@deprecated` gates.
- **WASI.** wasi.dev lists WASI 0.3 as stable and current, and 0.2
  (released at the end of January 2024) as stable and superseded by
  0.3; 0.1 is legacy.
- **wasmtime security.** Guest code is sandboxed from the host; a
  component has no ambient authority and reaches the system only
  through what the host gives it (WASI's filesystem access is
  capability-based); linear memories are guarded, and Spectre
  mitigations are applied.
- **wasmtime limits.** `ResourceLimiter` bounds memory and table growth
  (`memory_growing`, `table_growing`) and counts instances, tables and
  memories (default 10,000 each); it does not limit CPU. CPU time is
  bounded by fuel (`consume_fuel`) or by epochs
  (`epoch_interruption`, `Engine::increment_epoch`,
  `Store::set_epoch_deadline`); the `Config` page says epochs are
  generally faster, by 2 to 3 times in some measurements.
- **wasmtime support.** A new major version every month; every twelfth
  is an LTS release, supported for 24 months with security backports.
  Precompiled `.cwasm` files only load in the exact version that made
  them. x86_64 Windows, macOS and Linux are Tier 1, aarch64 macOS and
  Linux Tier 2, aarch64 Windows Tier 3; the component model, Cranelift
  and the WASI 0.2 interfaces io, clocks, filesystem, random, sockets
  and http are Tier 1.
- **Windows job objects** group processes so that they are managed as a
  unit: limits, accounting, and `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`,
  which ends every process of the job when its last handle closes.
  Jobs nest since Windows 8.
- **AppContainer** isolates credentials, devices, files, network,
  processes and windows. The page read does not say how a process
  without package identity is started in one.
- **Named shared memory** is a file mapping backed by the paging file
  (`CreateFileMapping` with `INVALID_HANDLE_VALUE`); a `Global\` name
  needs `SeCreateGlobalPrivilege`.
- **Ed25519** (RFC 8032) is a deterministic signature scheme with
  32-byte public keys and 64-byte signatures.
- **`ring` 0.17.14** (already in `Cargo.lock` through `rustls`,
  `openrecord-streaming`; crates.io licence `Apache-2.0 AND ISC`)
  provides `signature::ED25519` with `UnparsedPublicKey::verify`, and
  `digest::SHA256` with a streaming `Context`.

## Decision

### Two kinds of plugin, no native code in the process

| | Component plugin | Media plugin |
|---|---|---|
| For | control-plane work: widgets' data, chat filters, automation, destination helpers | sources, audio effects, video filters |
| Runs as | a WebAssembly component inside Open Record, under wasmtime | a separate native process |
| Boundary | the WIT world `openrecord:plugin@0.1.0`, canonical ABI | a versioned message protocol on a pipe, plus shared memory rings |
| Isolation | the wasmtime sandbox: no ambient authority | a process boundary and a job object; **not a sandbox** |
| Signature | required; unsigned only in developer mode | always required, by a trusted key |

- Open Record never loads a plugin's native library into its own
  process. There is no Rust or C ABI between Open Record and a plugin:
  the only binary contracts are the WIT world, whose canonical ABI the
  component model defines, and the media protocol and ring layout this
  ADR versions. A plugin can be written in any language that targets
  them.
- A media plugin process runs with the user's rights. Its job object
  limits and ends it; it does not confine what it reads, writes or
  sends. That is why media plugins need a trusted signature and a
  stronger consent. AppContainer is not evaluated here.

### Domain types

A new module, `crates/domain/src/plugin.rs`. No `serde`, no new crate;
parsing from JSON is the adapter's.

```rust
/// Reverse-DNS identifier, for example "org.example.chat-filter".
/// 3 to 128 bytes of ASCII lower-case letters, digits, '-' and '.';
/// at least two dot-separated segments, none empty, none starting or
/// ending with '-'.
pub struct PluginId(String);
impl PluginId { pub fn parse(text: &str) -> Result<Self, PluginIdError>; }

/// MAJOR.MINOR.PATCH; pre-release and build parts are refused in
/// manifest format 1.
pub struct PluginVersion { pub major: u32, pub minor: u32, pub patch: u32 }

/// Versions from `min` (included) to `max` (excluded).
pub struct VersionRange { min: PluginVersion, max: PluginVersion }
impl VersionRange {
    /// The compatible range of `v`: from `v` up to the next raise of
    /// its first non-zero part (1.2.3 -> <2.0.0, 0.2.3 -> <0.3.0,
    /// 0.0.3 -> <0.0.4).
    pub fn compatible_with(v: PluginVersion) -> Self;
    pub fn contains(&self, v: PluginVersion) -> bool;
}

pub enum PluginKind { Component, MediaProcess }

pub enum CapabilityRisk { Low, Elevated }

pub enum Capability {
    /// Read the scene list and the active scene.            Low
    ReadScenes,
    /// Switch the active scene.                             Elevated
    SwitchScenes,
    /// Read stream and recording state and statistics.      Low
    ReadOutputState,
    /// Start and stop recordings and streams.               Elevated
    ControlOutputs,
    /// Receive chat messages from the unified chat.         Elevated
    ReadChat,
    /// Send chat messages as the user.                      Elevated
    SendChat,
    /// Show system notifications (ADR-0065; its closed
    /// `NoticeTopic` needs a plugin topic, added by a later
    /// change).                                             Low
    Notify,
    /// Keep data in its own folder, up to `quota_bytes`.    Low
    Storage { quota_bytes: u64 },
    /// Provide a video source (media plugins only).         Elevated
    VideoSource,
    /// Provide an audio source (media plugins only).        Elevated
    AudioSource,
    /// Process an audio track (media plugins only).         Elevated
    AudioEffect,
    /// Process a video frame (media plugins only).          Elevated
    VideoFilter,
}
impl Capability {
    pub fn risk(&self) -> CapabilityRisk;
    pub fn allowed_for(&self, kind: PluginKind) -> bool;
}

pub struct PluginLimits {
    /// Linear memory, components: default 64 MiB, at most 512 MiB.
    pub memory_bytes: u64,
    /// Time one call into a component may take: default 50 ms.
    pub call_budget_ms: u32,
}

pub struct PluginManifest {
    pub id: PluginId,
    pub name: String,
    pub version: PluginVersion,
    pub publisher: String,
    /// SPDX licence expression, shown at install; not interpreted.
    pub license: String,
    pub kind: PluginKind,
    /// Host API versions the plugin was built for.
    pub host_api: VersionRange,
    pub capabilities: Vec<Capability>,
    pub limits: PluginLimits,
}
impl PluginManifest {
    /// Every check that needs no file: names and lengths, capabilities
    /// allowed for the kind, no capability twice, limits in range.
    pub fn validate(&self) -> Result<(), ManifestError>;
    /// Whether `granted` covers every requested capability.
    pub fn consent_covers(&self, granted: &[Capability]) -> bool;
    /// Capabilities requested here and not in `previous`, for updates.
    pub fn added_since(&self, previous: &PluginManifest) -> Vec<Capability>;
}

pub enum PluginIdError { Empty, TooLong, BadCharacter, BadSegment }
pub enum ManifestError { /* one variant per rule, no user text */ }
```

Network access is deliberately absent from version 0.1: a plugin that
needs it waits for a later capability limited to declared HTTPS
origins, under its own ADR. Plugin secrets in the OS store (ADR-0014)
also come later: `CredentialKey` would need a plugin-scoped key.

### The package and the manifest file

- A package is one file, `<id>-<version>.orplugin`. Its container (zip
  or tar) is chosen with `TASK.md` 12.4 and needs its own dependency
  check; this ADR fixes what is inside.
- `openrecord-plugin.json`, the manifest, in the ADR-0063 envelope:

  ```json
  {
    "format": "openrecord.plugin",
    "version": 1,
    "id": "org.example.chat-filter",
    "name": "Chat filter",
    "plugin_version": "1.2.0",
    "publisher": "Example",
    "license": "MIT",
    "kind": "component",
    "host_api": "0.1.0",
    "capabilities": ["read-chat", {"storage": {"quota_bytes": 1048576}}],
    "limits": {"memory_bytes": 67108864, "call_budget_ms": 50},
    "entry": {"any": "plugin.wasm"},
    "files": [
      {"path": "plugin.wasm", "size": 412345, "sha256": "<64 hex>"}
    ]
  }
  ```

  `host_api` is read as `VersionRange::compatible_with`. A media plugin's
  `entry` names one executable per target, for example
  `{"windows-x86_64": "bin/filter.exe"}`.
- `openrecord-plugin.sig`: a 64-byte Ed25519 signature and the 32-byte
  public key it claims, over the exact bytes of the manifest prefixed
  with the ASCII text `openrecord-plugin-manifest-v1` and a zero byte,
  so the signature cannot be replayed on another kind of document.
- Reading a package, in this order, stopping at the first failure:
  1. size caps: 256 MiB per package, 64 KiB for the manifest, 1,024
     files;
  2. the signature over the manifest bytes, by a key the trust store
     accepts for that plugin (below);
  3. the manifest: envelope, `PluginManifest::validate`, `host_api`
     against the host's own version, `entry` for this target;
  4. every entry of the container is listed in `files` and every listed
     file is present, with its size and SHA-256; a path is relative,
     uses `/`, has no `.` or `..` segment, no drive, no colon, no
     backslash, no control character, and stays unique when compared
     without case. Links and special files are refused.
  Nothing is unpacked before steps 1 to 3 pass; files are unpacked into
  a new folder and hashed while written.
- The manifest decoder and the package reader are fuzzed (`TASK.md`
  13.6).

### Trust, signatures and the registry

- `plugin-trust.json` in the config directory (ADR-0063 rules) lists
  trusted keys. A build ships one registry key. Each key has a scope:
  *registry* (signs the registry index) or *publisher* (signs packages,
  optionally only for identifiers under a given prefix).
- **From the registry.** The registry publishes a signed index: per
  plugin, its publisher key, and per version the SHA-256 of the
  package, the manifest's hash and whether it is revoked. The index
  carries a sequence number that only grows and an expiry date; Open
  Record refuses an index older than the last one it accepted, and an
  expired one, so a stale or rolled-back index cannot be replayed. A
  package installs only if the index lists its hash, the version is not
  revoked and its manifest is signed by the publisher key the index
  names. A version or key revoked later disables the installed plugin at
  the next index refresh, with a notice.
- **From a file.** A package signed by a key in the trust store
  installs like one from the registry, without the index. Any other
  package is refused, except a component package in developer mode
  (Settings > Advanced, off by default), which installs it with a
  warning that the code is unsigned. Developer mode never allows an
  unsigned or unknown media plugin.
- Hashes: SHA-256. Signatures: Ed25519. Both through `ring` 0.17.14,
  already in `Cargo.lock`; `openrecord-plugins` would depend on it
  directly. No new crate.
- **Owner decisions, not taken here:** who holds the registry's signing
  key and how (offline key, hardware module, people who can sign); how
  publisher keys are admitted and revoked; who runs the registry, where,
  and under which terms; and key rotation. Until then the build ships no
  registry key and only developer mode and locally trusted keys work.

### Install, update, rollback, uninstall, offline

- Files: `<data>/plugins/<id>/<version>/` (ADR-0063's data directory);
  data: `<data>/plugin-data/<id>/`; state: `plugins.json` in the data
  directory (ADR-0063 rules), listing per plugin the active version, the
  previous one, the granted capabilities and whether it is enabled.
- **Install** shows the publisher, the identifier, the signature state
  and every capability in plain words; `Elevated` capabilities and any
  media plugin need an explicit check box ("This plugin runs as a
  program on this computer with your rights" for media plugins). In
  version 1 consent is all or nothing; revoking a capability later
  disables the plugin.
- **Update** unpacks the new version beside the active one, verifies it
  fully, then switches `plugins.json` atomically. If the update asks for
  capabilities the previous version did not have
  (`PluginManifest::added_since`), it waits for the user's consent.
  Updates are applied only when the user accepts them.
- **Rollback** switches back to the previous version, kept until the
  next update succeeds.
- **Uninstall** removes the version folders. The plugin's data folder
  is kept unless the user asks to delete it.
- **Offline.** Installed plugins run without network. Installing from a
  file works offline. Registry actions fail with a message and change
  nothing.
- **No silent execution.** Nothing installs, updates or enables itself:
  each needs a user action in Open Record. There is no link handler that
  installs from a web page in version 1.
- At each start, every enabled plugin's files are hashed against its
  manifest before it is loaded; a mismatch disables it with a notice.

### Component plugins

- **World.** `crates/plugins/wit/openrecord-plugin.wit`, package
  `openrecord:plugin@0.1.0`. Each capability is one imported interface
  (`scenes`, `outputs`, `chat`, `notify`, `storage`), plus `log`, always
  present: its lines reach Open Record's log only in developer mode,
  rate-limited, because they may hold chat or other user content;
  otherwise they are counted and dropped. The plugin exports `init`
  and `on-event`.
  The host links only the interfaces whose capability was granted; a
  component that imports an interface its manifest does not justify is
  refused at install.
- **WASI.** Only clocks and random from WASI 0.2, the Tier 1 interfaces
  of the wasmtime release in use. No filesystem, sockets, environment
  or standard streams: storage goes through the `storage` interface,
  into the plugin's data folder, within its quota. Moving to WASI 0.3
  waits until the wasmtime line in use supports it at Tier 1.
- **Versioning.** Additions within 0.x and later within a major version
  carry `@since`; the host refuses a plugin whose `host_api` range does
  not contain the host's version before instantiating it. A breaking
  change is a new package version; the host may provide the previous
  world for a stated period.
- **Limits.** One `Store` per plugin. `ResourceLimiter` holds memory to
  the manifest's `memory_bytes` and allows one instance and one memory.
  Epoch interruption bounds every call: a host thread advances the
  engine's epoch every 10 ms, and each call gets a deadline of
  `call_budget_ms`. A trap, an exceeded deadline or a memory refusal
  faults the plugin.
- **Threads.** Plugins run on one dedicated plugin thread, never on the
  UI thread or a real-time thread. Events reach it through bounded
  queues; when a queue is full the event is dropped and counted.
- **Compilation** happens when the plugin loads. Loading precompiled
  code from the cache is not used: it means trusting a file on disk as
  machine code, and `.cwasm` files are tied to one wasmtime version. A
  later ADR may change that.
- **Release line.** wasmtime's LTS line, for its 24 months of security
  backports: 48.x today. A move to the next LTS is a deliberate update
  with the audit of `docs/research/upstream-audit.md` repeated. Windows
  on ARM is Tier 3 in wasmtime, so component plugins are not promised
  there.

### Media plugins

- **Process.** The host starts the plugin's executable from its version
  folder, with the plugin's data folder as working directory, a cleared
  environment, and no inherited handle except its own pipe and memory
  section. Its standard error is drained and dropped, except in
  developer mode, where it reaches the log, capped per minute.
- **Containment on Windows.** Each process is assigned to a job object
  with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, so it ends with Open
  Record, and with the job's memory and process limits set from the
  manifest. The exact limit flags are fixed when the adapter is
  written. macOS and Linux containment is decided with those adapters.
- **Control** is a pipe carrying length-prefixed messages, at most
  64 KiB each, starting with a handshake
  (`hello { protocol: 1, host_api, plugin_id }`). Unknown messages,
  oversized ones and a handshake mismatch end the plugin. The protocol
  is fuzzed (`TASK.md` 13.6).
- **Frames and samples** go through shared memory rings with ADR-0016's
  rules: one section per plugin instance, a fixed header, fixed slots,
  sequence locks, a writer that never waits and a reader that bounds
  every field it reads. Sections are created by Open Record for that
  process only, with a security descriptor that grants the current
  user alone, and need no `Global\` name.
- **Real time.** The audio thread never waits for a plugin. An audio
  effect works one block behind: the thread writes block n and reads
  the processed block n-1 if it is there, otherwise it passes the
  unprocessed block on and counts a miss. The block of latency is
  reported for compensation. A video filter that misses a frame
  leaves the frame unchanged.
- **Hangs** are seen in the ring header: a heartbeat that has not moved
  for 2 seconds counts as a crash.
- **Crate.** The native half lives in a new adapter crate,
  `openrecord-plugin-process`, created when it is built: it needs
  `unsafe` for job objects and section mapping, with the FFI-module rule
  of ADR-0015, and adapters cannot depend on each other.
  `openrecord-plugins` keeps `#![forbid(unsafe_code)]`.

### Lifecycle and crash containment

`Installed -> Enabled -> Starting -> Running`, with `Disabled`,
`Faulted` and `Quarantined`.

- A fault (trap, deadline, memory refusal, process exit, hang) stops
  the plugin, removes its effect (a source shows its placeholder, an
  effect is bypassed, a filter passes frames through), logs the kind
  and restarts it after 1, 5 and 30 seconds.
- A fourth fault within 10 minutes quarantines it: disabled until the
  user enables it again, with a notice.
- A fault never stops a recording or a stream.

### Port

`crates/application/src/ports/plugin_host.rs`, beside the unchanged
`plugins.rs`. Synchronous, `Send + Sync`, called from a background
executor. The trait is not called `PluginHost`, the name of the
placeholder struct in `openrecord-plugins`.

```rust
pub struct PackageReview {
    pub manifest: PluginManifest,
    pub signature: SignatureState,
    /// Opaque handle to the verified, unpacked files.
    pub staged: StagedPackage,
}

pub enum SignatureState { Registry, TrustedKey, DeveloperUnsigned }

pub enum PluginStatus {
    Disabled, Starting, Running,
    Faulted { faults: u32 }, Quarantined,
}

pub struct InstalledPlugin {
    pub manifest: PluginManifest,
    pub granted: Vec<Capability>,
    pub previous: Option<PluginVersion>,
    pub status: PluginStatus,
}

pub enum PluginHostError {
    /// "The package is not signed by a trusted key."
    Untrusted,
    /// "The package is damaged or was changed."
    Damaged,
    /// "The package is not a valid Open Record plugin."
    Invalid,
    /// "This plugin needs a different version of Open Record."
    Incompatible,
    /// "This plugin does not run on this system."
    WrongSystem,
    /// "The plugin needs permissions that were not granted."
    NotGranted,
    /// "No such plugin is installed."
    NotInstalled,
    /// "Plugins could not be read or written."
    Storage,
}

pub trait PluginHostPort: Send + Sync {
    fn installed(&self) -> Result<Vec<InstalledPlugin>, PluginHostError>;
    /// Verify `package` and stage it; installs nothing.
    fn review(&self, package: &Path) -> Result<PackageReview, PluginHostError>;
    /// Install or update from a review, with the user's grants.
    fn install(&self, review: PackageReview, granted: &[Capability])
        -> Result<InstalledPlugin, PluginHostError>;
    fn set_enabled(&self, id: &PluginId, enabled: bool) -> Result<(), PluginHostError>;
    fn roll_back(&self, id: &PluginId) -> Result<InstalledPlugin, PluginHostError>;
    fn uninstall(&self, id: &PluginId, delete_data: bool) -> Result<(), PluginHostError>;
}
```

- Errors carry no path, no plugin text and no key material; the UI shows
  the manifest's own name and publisher from the review.
- **Stand-in.** `InMemoryPluginHost` in
  `crates/application/src/stand_ins.rs` (with `HostCalls`, which counts
  the calls): reviews built from a manifest given by the test, the
  consent rule of `consent_covers`, update and rollback in memory, and
  `fault(id)` to drive the lifecycle.
- **Use case.** `PluginCatalog`
  (`crates/application/src/services/plugin_catalog.rs`) lists, reviews,
  installs or updates, enables, disables, rolls back and uninstalls
  through the port, and computes the capabilities a consent dialog must
  show. It validates a manifest and checks its host API range itself
  before the host acts, installs only with grants that cover every
  capability asked for, never enables on install, enables only a plugin
  whose grants still cover its capabilities, and disables a rolled-back
  version that fails those checks.
- **Adapter.** `openrecord-plugins` implements it: package reading,
  trust store, `plugins.json`, and the component runtime. Running media
  plugins goes through a later port implemented by
  `openrecord-plugin-process`.

### Supply-chain threat model

| Threat | Mitigation |
|--------|------------|
| A malicious or compromised publisher ships harmful code | Signature by a known key; capability consent; components sandboxed; media plugins need a trusted key and an explicit "runs with your rights" consent; revocation through the index |
| The registry or the network is compromised | Packages and the index are signed; HTTPS is not relied on for integrity; sequence numbers and expiry stop replay of an old index |
| A package is changed on disk after install | Hashes checked before every load |
| An update adds powers quietly | Added capabilities need consent again; updates are applied by the user |
| A look-alike identifier or publisher | The UI shows identifier, publisher and signature state; registry admission rules are the owner's |
| A sandbox escape through a wasmtime bug | LTS line with security backports; re-audit on advisories; no ambient authority; plugin thread separate from real-time work |
| CPU, memory or event floods | Epoch deadlines, `ResourceLimiter`, bounded queues, storage quotas, log rate limit |
| A native plugin crashes or hangs | Separate process, job object, rings that never block the host, heartbeat |
| Malformed IPC or packages | Bounded fields, refusal of unknown messages, fuzzing |
| A media plugin reads or sends the user's data | Not prevented in version 1: a process is not a sandbox. Signed and trusted publishers only, and said plainly at install |
| Arbitrary silent code execution | Nothing installs, updates or enables without a user action; no install from web links |

## Options considered

### Control-plane isolation

#### Option A — wasmtime with the component model (chosen, candidate dependency)

- Pros: sandbox with no ambient authority; WIT gives a versioned,
  language-neutral interface; epochs and `ResourceLimiter` bound CPU
  and memory; Tier 1 on the three x86_64 desktop targets; an LTS line.
- Cons: a large dependency with monthly majors and security advisories
  (17 fixed in 51.0.1); compile time at plugin load; aarch64 Windows is
  Tier 3.
- License: Apache-2.0 WITH LLVM-exception, allowed by `deny.toml`;
  transitive tree not checked.

#### Option B — native dynamic libraries with a C ABI

- Pros: fastest calls; familiar to OBS plugin authors.
- Cons: a crash or a bug in a plugin takes Open Record down; no
  isolation at all; per-platform builds. Rejected for every kind.

#### Option C — Rust dynamic libraries

- Cons: Rust has no stable ABI across compiler versions, which
  `TASK.md` 12.1 excludes. Rejected.

#### Option D — an embedded scripting language

- Pros: small plugins are quick to write.
- Cons: one language only; sandboxing depends on the interpreter;
  no media path. Not chosen.

### Media plugins

#### Option A — separate processes with shared memory rings (chosen)

- Pros: a crash stays in the plugin's process; the ADR-0016 ring
  already shows the pattern; any language.
- Cons: one block of audio latency; copies through shared memory; not a
  sandbox.

#### Option B — media plugins as components

- Pros: sandboxed.
- Cons: none of the WASI interfaces read for this ADR reaches the GPU,
  and every block crosses the canonical ABI by copy; not measured, so
  not chosen for now. A later ADR may move simple
  audio effects there.

### Signatures

#### Option A — Ed25519 and SHA-256 through `ring` (chosen)

- Pros: already in `Cargo.lock`; small keys and signatures.
- Cons: `ring` needs a C compiler to build, already accepted for RTMPS
  (ADR-0023, `crates/streaming/Cargo.toml`).
- License: `Apache-2.0 AND ISC` on crates.io; both are in the
  `deny.toml` allow list.

#### Option B — OS code signing (Authenticode, Apple notarisation)

- Pros: the OS checks executables too.
- Cons: does not cover component files or the manifest; different on
  each OS; ties publishers to each OS vendor's certificate process. May
  be added for media plugin executables later.

## Consequences

- Positive: plugins cannot crash Open Record; components get only the
  powers the user granted; no plugin depends on Rust's ABI; every
  install and update is verified and asked for.
- Media plugins remain trusted code. The install text says so.
- wasmtime would become the largest dependency; it needs the owner's
  acceptance, a transitive licence check and a monthly watch of
  advisories on the LTS line.
- Audio effects in media plugins add one block of latency.
- No registry exists until the owner decides on keys and operation.
- `PluginsPort` stays unused beside the new port; removing it is the
  owner's call.
- Done on this branch (`TASK.md` 2.6c.2): the domain module
  (`crates/domain/src/plugin/`, commit `12da93d`), `PluginHostPort` with
  its stand-in and the `PluginCatalog` use case (commits `39a0853` and
  `e76107c`), with unit tests.
- The domain module fixes limits this ADR does not state, to confirm
  with the ADR: name and publisher at most 64 characters with no control
  character and no format character (Unicode general category Cf, the
  list in `manifest.rs`), licence at most 128 bytes of printable ASCII,
  memory from 64 KiB to 512 MiB (default 64 MiB), call budget from 1 to
  1000 ms (default 50 ms), and a storage quota from 1 byte to 1 GiB.
- Refusing format characters stops a name or publisher that reads in
  reverse (bidirectional overrides and isolates) or hides characters
  (zero-width characters, U+FEFF). It also refuses the joiners U+200C
  and U+200D, which some scripts and emoji sequences need: whether to
  allow them is the owner's call. It does not stop look-alike letters
  from other scripts; the threat model above leaves those to what the
  UI shows and to the registry's rules.
- Follow-ups: the WIT file; package reading and the trust store; the
  component runtime behind a cargo feature until wasmtime is accepted;
  the process crate; the SDK, templates and examples (12.5).

## Verification

This ADR is a design. What was checked: `crates/plugins`,
`crates/application/src/ports/plugins.rs` and `destinations.rs`,
`xtask/src/architecture.rs`, `deny.toml`, `rust-toolchain.toml`,
`Cargo.lock` (`ring` 0.17.14 reached through `rustls` from
`openrecord-streaming`, by `cargo tree -i ring`), and
`docs/research/upstream-audit.md`.

### Not verified

- Only the domain module, the port, its stand-in and the use case are
  implemented, with unit tests; no package is read, no signature is
  checked and no plugin runs.
- Whether wasmtime's API lets the host list a component's imports
  before instantiating it, as the install check needs.
- WASI 0.3 support in the wasmtime 48 line.
- The wasmtime pages read describe 51.0.1 or the latest release:
  `ResourceLimiter`, the epoch APIs and the support tiers were not
  checked for the 48 line this ADR picks.
- The licences of wasmtime's transitive dependencies.
- Job object limit flags and handle inheritance details for the media
  process.
- AppContainer for a process without package identity.
- The cost of component calls for chat and event rates, and of audio
  effects through a ring.

## Compliance and license notes

This section is analysis for the owner, not legal advice.

- **wasmtime** is a proposed dependency only. Its licence,
  Apache-2.0 WITH LLVM-exception, is in the `deny.toml` allow list;
  its transitive dependencies were not checked, and `cargo deny` must
  pass before it is added. Adding it is the owner's decision.
- **`ring`** is already shipped through `rustls`; using it directly adds
  no licence. crates.io gives `Apache-2.0 AND ISC`, both allowed.
- **Plugins are third-party software** with their own licences. The
  manifest carries a licence field (an SPDX expression) and the install
  screen shows it; Open Record does not interpret it. Whether the
  registry accepts only some licences is an owner decision.
- **Signing keys and the registry** carry operational and legal duties
  (custody, revocation, terms for publishers). They are flagged for the
  owner and not decided here.
- Nothing in this ADR changes the project licence.

## References

Read on 2026-12-13 with a documentation fetcher; dates and versions are
the pages' own.

- wasmtime, Security: <https://docs.wasmtime.dev/security.html> (no
  version shown).
- wasmtime, Release process:
  <https://docs.wasmtime.dev/stability-release.html>.
- wasmtime, Tiers of support:
  <https://docs.wasmtime.dev/stability-tiers.html>.
- wasmtime 51.0.1, `ResourceLimiter` and `Config`:
  <https://docs.rs/wasmtime/latest/wasmtime/trait.ResourceLimiter.html>,
  <https://docs.rs/wasmtime/latest/wasmtime/struct.Config.html>.
- crates.io, wasmtime (max stable 51.0.1, 52.0.0-rc.1 newest):
  <https://crates.io/api/v1/crates/wasmtime>.
- wasmtime licence (`main`, 2026-12-13):
  <https://github.com/bytecodealliance/wasmtime/blob/main/LICENSE>.
- Component Model, WIT and Why the Component Model:
  <https://component-model.bytecodealliance.org/design/wit.html>,
  <https://component-model.bytecodealliance.org/design/why-component-model.html>.
- WASI: <https://wasi.dev/>, <https://wasi.dev/releases>.
- Microsoft, Job Objects (updated 2025-07-16):
  <https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects>.
- Microsoft, AppContainer isolation (updated 2025-07-10):
  <https://learn.microsoft.com/en-us/windows/win32/secauthz/appcontainer-isolation>.
- Microsoft, Creating Named Shared Memory (updated 2025-03-12):
  <https://learn.microsoft.com/en-us/windows/win32/memory/creating-named-shared-memory>.
- RFC 8032, Edwards-Curve Digital Signature Algorithm (January 2017):
  <https://www.rfc-editor.org/rfc/rfc8032.html>.
- crates.io, `ring` 0.17.14:
  <https://crates.io/api/v1/crates/ring/0.17.14>; docs.rs,
  `ring::signature` and `ring::digest` 0.17.14:
  <https://docs.rs/ring/0.17.14/ring/signature/index.html>,
  <https://docs.rs/ring/0.17.14/ring/digest/index.html>.
