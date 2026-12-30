# ADR-0014: Destinations, platform catalog and credential storage

- **Status:** accepted
- **Date:** 2026-12-12
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 9 (destination registry, capability
  matrix, manual stream keys, secure credential storage, redacted logs)
  and section 3 (versioned settings, atomic writes, OS credential
  stores). Builds on [ADR-0002](0002-hexagonal-architecture.md); the
  atomic write follows the durability rules of
  [ADR-0013](0013-durable-checkpoints-and-recovery-journal.md).
- **Supersedes / superseded by:** none

## Context

Open Record streams to several platforms at once. Before a stream can
start, the application must know, for every destination the user
configured, which platform it is, which server to publish to and which
stream key to send. That data has three different natures:

- **Platform facts** (protocols, servers, limits, eligibility rules) are
  public, change rarely and must not be guessed: a wrong ingest URL or an
  invented limit fails at the worst moment.
- **The destination list** (platform, channel name, protocol, optional
  server URL, enabled flag) is user data. It must survive restarts and
  crashes, and a damaged file must not silently lose it.
- **Stream keys and OAuth tokens** are secrets. Anyone holding a stream
  key can broadcast on the user's channel. They must not reach a settings
  file, a log, an error message or `Debug` output.

The base commit already had the ports for the last two
(`DestinationRepository`, `CredentialStore`, `Secret` in
`crates/application/src/ports/destinations.rs`) with in-memory stand-ins,
and an empty catalog. `openrecord-storage` has `#![forbid(unsafe_code)]`.

## Decision

### Platform catalog (`crates/domain/src/platform.rs`)

- Every value comes from an official page of the platform, read on
  2026-12-12; the module documentation lists the URLs per entry and the
  candidates that were dropped because no official page could be read
  (Trovo, DLive, Rumble, Bilibili, Kuaishou, SOOP, Picarto, Nimo TV, VK
  Video Live, CHZZK). Vendor blogs count only when the vendor publishes
  them on its own domain; OBS's service list, forums and third-party
  guides are never used.
- The catalog holds 23 platforms plus the custom server, which is always
  last.
- **Ingest.** An endpoint with a URL is a fixed server printed on an
  official page. An endpoint with an empty URL means the protocol is
  documented but the platform issues the server per account, stream or
  event, and `restrictions` says where it comes from. No endpoint at all
  means the pages print no URL scheme: the user pastes the server URL.
- **Limits** are set only when width, height, frame rate and bitrate are
  all documented; partial figures go into `restrictions`. **Orientation**
  is portrait or both only when vertical ingest is documented. **Brand
  colour** comes only from a hex value on an official brand page, and is
  the neutral `UNBRANDED_RGB` otherwise (22 of 23 entries today).
- Additive helpers: `Protocol::ALL`, `Protocol::scheme()` (`https` for
  WHIP, RFC 9725 section 5), `UNBRANDED_RGB`, and
  `PlatformInfo::{is_custom, supports, endpoints, default_url}`.

### Destination service (`crates/application/src/services/destinations.rs`)

`DestinationService` is the one place that adds, edits, removes and
resolves destinations, over `Arc<dyn DestinationRepository>` and
`Arc<dyn CredentialStore>`. One lock serialises every read-modify-write,
and every read that pairs a destination with its key (`has_stream_key`,
`resolve_publish_target`, `resolve_enabled`): without it, a concurrent
remove and add could reuse the identifier between the lookup and the key
read and pair one destination's URL with another's key.

- **Validation**, as pure functions usable by the UI for inline feedback:
  - the platform must be in the catalog, and a platform that only accepts
    OAuth is refused until OAuth exists;
  - the channel name is trimmed and must be 1 to 100 characters without
    control characters;
  - a platform that documents endpoints accepts only their protocols; the
    custom server and platforms that document none accept any protocol;
  - without a URL, the platform must document a fixed server for the
    protocol;
  - a URL must be ASCII, at most 2048 bytes, without whitespace or control
    characters, use the protocol's scheme (WHIP: `https`, or `http` only
    to `localhost`, `127.0.0.0/8` or `[::1]` for local receivers), have a
    host and an optional port from 1 to 65535, for RTMP and RTMPS a path
    (the application, ADR-0023), and carry no `user:password@`, no `#`
    fragment and, for SRT, no `passphrase` or `streamid` parameter;
  - a stream key is trimmed and must be 1 to 1024 bytes without whitespace
    or control characters (1024 UTF-8 bytes fit the 2560-byte limit of
    Windows Credential Manager as UTF-16).
- **Errors** (`DestinationError`) never repeat a channel name, a URL or a
  key, and convert into `ApplicationError`.
- **Identifiers.** A new destination gets the largest identifier plus
  one. Before storing a key under a new identifier, the service deletes
  any secret already stored under it, so a secret left by a crash is never
  inherited.
- **Ordering.** `add` stores the key, then the destination, and deletes
  the key again if the destination fails to save. `remove` deletes the
  stream key and the OAuth token first and keeps the destination if that
  fails, so our own failures never leave a secret without its destination.
  `update` applies the key change, then saves the destination.
- **Resolution.** A key leaves the service only in a `PublishTarget`,
  returned by `resolve_publish_target` and `resolve_enabled` when a stream
  starts. (`has_stream_key` also reads the key from the store, to answer
  yes or no, and drops it at once; the UI should not call it for every row
  on every render, because each read can prompt on macOS and Linux.) The
  stored destination is validated again before it is resolved, because
  the settings file can be edited by hand.
  `PublishTarget` keeps the server URL and the key separate; the
  streaming adapter composes them as its protocol requires. Its `Debug`
  output redacts the key and shows only the scheme and host of the URL,
  because a key pasted into the URL path cannot be detected. A missing key
  is an error except for the custom server. `resolve_enabled` returns one
  result per enabled destination, so one broken destination does not stop
  the others.

### Destination file (`crates/storage/src/destinations.rs`)

- **Location.** `openrecord_storage::config_dir()`: the local, not
  roaming, per-user config directory of `dirs::config_local_dir`, then the
  application directory. That is `%LOCALAPPDATA%\OpenRecord` on Windows,
  `~/Library/Application Support/OpenRecord` on macOS and
  `$XDG_CONFIG_HOME/openrecord` (or `~/.config/openrecord`) on Linux.
  `OPENRECORD_CONFIG_DIR` replaces it for tests and smoke runs. The file
  is `destinations.json`.
- **Format.** Pretty-printed JSON with a final newline:
  `{"format":"openrecord.destinations","version":1,"profile":"<16 hex>","destinations":[...]}`,
  each destination with `id`, `platform`, `channel`, `protocol` (`rtmp`,
  `rtmps`, `srt`, `whip`), `ingest_url` and `enabled`. The serde types are
  private to the adapter, so the domain stays free of serde. Unknown
  fields are ignored when reading and lost on the next write, so any
  change that adds a field must raise `version`.
- **Profile.** The file carries a random 16-hex-digit profile identifier
  (std's `RandomState`, seeded from the OS, over the process id and the
  time; it must be unique, not secret). Secrets are stored under it, so a
  test directory or a second profile never overwrites or deletes another
  profile's keys.
- **Atomic write.** Each write goes to `<file>.tmp-<pid>-<n>` created with
  `create_new` (mode `0600` on Unix), is flushed and synced, then renamed
  over the file with `std::fs::rename` (`rename(2)` on Unix, `MoveFileExW`
  with a `SetFileInformationByHandle` fallback on Windows). The directory
  is then synced on Unix; std has no directory sync on Windows, as in
  ADR-0013. On error the temporary file is removed and the previous file
  is untouched. The directory is created on the first write (mode `0700`
  on Unix). Temporary files left by a crash are ignored, not deleted.
- **Consistency.** One lock covers each change, and memory is updated
  only after the write succeeded, so `list()` always matches the file. A
  path opens once per process (`AlreadyOpen` otherwise).
- **Damage.** A missing file is an empty list, and opening creates
  nothing. A file that does not parse, has the wrong `format`, a version
  below 1, duplicate identifiers, an unknown protocol, a malformed
  platform identifier or a malformed profile is corrupt: it is moved to
  `destinations.json.corrupt-<unix seconds>` (then `-1`, `-2`... because
  `rename` replaces an existing file on Windows) and the list starts empty
  under a new profile. If it cannot be moved, opening fails, so it is
  never overwritten. A version above 1 is refused and the file is left
  byte for byte as it was.

### Credential store (`crates/storage/src/credentials.rs`)

- **Backend.** `keyring-core` 1.1 with one store crate per system,
  declared per target in `crates/storage/Cargo.toml`:
  `windows-native-keyring-store` (Credential Manager, without its regex
  search feature), `apple-native-keyring-store` with `keychain` (login
  keychain), and `zbus-secret-service-keyring-store` with `crypto-rust`
  (Secret Service over pure-Rust D-Bus: no libdbus, no OpenSSL). The
  adapter holds its own store object and never installs keyring-core's
  process-wide default store. The platform FFI lives in those crates, so
  `openrecord-storage` keeps `#![forbid(unsafe_code)]`. Other systems get
  a fixed "unavailable" error; there is no plaintext fallback.
- **Naming.** Service `OpenRecord`, user
  `<profile>/destination-<id>/<kind>` with `<kind>` `stream-key` or
  `oauth-refresh-token`. On Windows the target name is
  `OpenRecord/<user>`, following Microsoft's advice to prefix generic
  target names with the vendor, and the persistence is
  `CRED_PERSIST_LOCAL_MACHINE` rather than the crate default `Enterprise`,
  which roams to the user's other computers. On Linux the item gets a
  readable label, `Open Record stream key for destination <id>`; the
  `target` modifier is not used because that store reads it as a
  collection name. The keychain store takes no modifier.
- **Errors** are mapped by variant to fixed messages ("secure credential
  storage is locked or access was denied", "... failed", "the stored
  secret is unreadable", "the secret exceeds the credential store limit",
  "several stored credentials match this destination", and "... is
  unavailable" for everything else). A `keyring_core::Error` is never
  formatted: `BadEncoding` and `BadDataFormat` hold the raw secret bytes,
  which the adapter overwrites before dropping them, and its `Display`
  prints the inner values of some variants. A missing entry is `None` on
  load and success on delete.
- **Lifecycle.** `OsCredentialStore::new(profile)` opens nothing. The
  backend is created on first use and retried after a failure, because a
  Secret Service may start after Open Record. Every call runs under one
  lock: the Windows store crate documents that concurrent operations on
  the same entry are not ordered.

### Threading

Every port call is synchronous and can block: the file is synced on each
write, and the keychain or the Secret Service may show an unlock prompt
while the adapter's lock is held. Callers must use a background executor,
never the UI thread (`docs/architecture/threading.md`). The ports stay
synchronous.

### Composition root

`apps/desktop` opens the destination file and pairs it with
`OsCredentialStore::new(profile)`. Both ports are replaced together or
not at all: when there is no config directory, the file is from a newer
version, cannot be read, or is corrupt and cannot be moved aside, both
stay in memory for the session and a warning is logged. A file moved
aside is logged with its new path. Startup reads the file only. The UI
does not yet build `DestinationService` from `UiServices`; that is the UI
track's follow-up.

## Options considered

### Option A: the `keyring` crate in its `v1` mode

- Pros: one dependency, the most common choice.
- Cons: it installs a process-wide default store, which tests and the
  adapter cannot replace without global state; keyring 4's own
  documentation points applications that want control to `keyring-core`
  and specific stores.
- License: MIT OR Apache-2.0.

### Option B: `keyring-core` and one store crate per system (chosen)

- Pros: an explicit store object, a mock store for tests, store crates
  maintained by the same project, no unsafe code in our crate, and no
  C library on Linux.
- Cons: three target-specific dependencies; the Linux and macOS stores are
  compiled only by CI.
- License: MIT OR Apache-2.0 for every new crate.

### Option C: call Credential Manager, the keychain and D-Bus directly

- Pros: no third-party store code.
- Cons: needs `unsafe` FFI in `openrecord-storage`, whose
  `forbid(unsafe_code)` must stay, and three implementations to maintain
  and audit.

### Option D: a plaintext or locally encrypted file as fallback

- Pros: works on headless systems without a credential store.
- Cons: plaintext keys are readable by anything that reads the user's
  files; an encrypted file needs a key stored somewhere, which is the
  original problem. Rejected: when no store is available, the operations
  that touch it fail with a clear message (see Consequences).

## Threat model

- **Assets.** Stream keys and OAuth refresh tokens are high value: they
  let anyone broadcast on, or act for, the user's channel. The
  destination list is medium value: it reveals which channels the user
  runs.
- **Covered.**
  - Secrets stay out of the settings file, logs, error messages and
    `Debug` output. Tests check the `Debug` output of `PublishTarget`
    (also with a key pasted into its URL path or query),
    `StreamKeyChange`, `DestinationService`, `OsCredentialStore` and a
    destination; the `Display` of every rejected channel, URL and key
    error; the `Display` and `Debug` of every store error mapped from an
    injected error that carries the secret; and, through
    `DestinationService` over the JSON repository, that the raw file
    holds none of the keys added or replaced.
  - keyring-core logs at `debug` level, through the `log` crate, the
    entry of every password read, write and delete. The desktop's
    `tracing-subscriber` forwards `log` records (its `tracing-log`
    feature), so with a `debug` filter those lines can appear; they carry
    the credential's `Debug` (Windows: target name and persistence;
    Secret Service: label, service and user; keychain: service and
    account), never the secret. The three store crates and
    `secret-service` log nothing on the paths used here.
  - The OS store protects secrets with its own per-user access control:
    Credential Manager, the login keychain, and the Secret Service
    collection, reached over a Diffie-Hellman encrypted session
    (`EncryptionType::Dh` in the store crate, `crypto-rust`).
  - Keys are loaded only at stream start, never listed.
  - URLs with a user name or password, and SRT URLs carrying a passphrase
    or stream ID, are refused, so those secrets cannot land in the file.
  - On Unix the file is `0600` in a `0700` directory; on Windows the
    per-user profile ACL applies.
- **Not covered.**
  - Malware running as the same user can read the OS store like Open
    Record does.
  - Secrets can reach swap, hibernation files or crash dumps. Wiping on
    drop is best effort (`Secret`, and the adapter's handling of rejected
    bytes).
  - A key the user pastes into the URL path (`rtmp://host/app/KEY`) cannot
    be told apart from a path and lands in the file, and in the derived
    `Debug` output of `Destination`, `DestinationDraft` and
    `CheckedDestination` (only `PublishTarget` hides the path).
  - Two Open Record processes on the same file: the last writer wins.
  - Keychain or Secret Service unlock prompts block the calling thread.
  - SRT passphrases have no credential kind yet. An SRT URL that carries
    a `passphrase` or `streamid` parameter is refused, so neither reaches
    the file. Nothing else stops an SRT destination whose platform needs
    a passphrase (Restream generates one for every SRT stream; Amazon IVS
    needs one unless the channel allows insecure ingest): it is saved and
    resolves without a passphrase, and will fail to connect. A separate
    `CredentialKind` is the streaming track's follow-up.

## Consequences

- Positive: destinations survive restarts and crashes; stream keys live
  in the OS store; one service owns validation and ordering; the catalog
  cites its sources.
- **Identifier reuse.** Removing the destination with the largest
  identifier and adding another reuses that identifier. Anything keyed by
  `DestinationId` (per-destination audio mixes in `TASK.md` 6.1, canvas
  assignment) must drop its state when a destination is removed.
- **Orphans.** When a corrupt file is moved aside, the old profile's keys
  stay in the OS store. They match the file if the user restores it, and
  are never deleted, because nothing can tell whose they are. Keys stored
  under a profile whose file was never written (a crash between storing a
  key and the first save) are orphans too. Cleanup is future work.
- **Local, not roaming.** The list and its keys stay on one computer, so
  a roamed list never points at keys that did not roam. Users with a
  roaming Windows profile do not find their destinations on their other
  computers.
- **In-memory fallback.** When the file cannot be used, changes are lost
  at exit and only a log line says so; the UI should show it.
- **No credential store, no destination changes.** `add` deletes stale
  secrets under the new identifier, `remove` deletes secrets before the
  destination, and resolving loads the key. Without a working store (for
  example Linux without a Secret Service), no destination can be added,
  removed or resolved, not even a custom server without a key; listing,
  `set_enabled` and `update` with `StreamKeyChange::Keep` still work. This
  is the price of never inheriting or orphaning a secret.
- **Temporary files.** A temporary file left by a crash stays on disk; a
  later process with the same process id skips its name.
- **Blocking ports.** The UI track must call the service off the UI
  thread.
- **Merging.** `Cargo.lock` gains the new crates and will conflict with
  other tracks; regenerate it at merge. `deny.toml`'s zbus advisory
  entries (RUSTSEC-2026-0370 to 0372) are justified as "transitive via
  GPUI", but zbus now also comes from the Secret Service store; the
  justification text needs updating.

## Verification

Run on Windows 11 Pro 10.0.26300 (x86_64-pc-windows-msvc), rustc 1.100.1:

- `cargo test -p openrecord-domain`: catalog invariants (identifiers,
  https sources, URL schemes, plausible limits) and `Protocol::scheme`.
- `cargo test -p openrecord-application`: 27 service tests over the
  in-memory ports, covering validation, ordering, rollback, resolution,
  isolation, redaction (including a key pasted into the URL), concurrent
  adds, and key reads under the service lock (a probe store that fails
  when the lock is removed from `has_stream_key`).
- `cargo test -p openrecord-storage`: 37 unit tests. They cover atomic
  writes (new file, replace, failure before rename, stale temporary
  names), the config path, the schema, the repository (round trip,
  missing file, corrupt file set aside, newer version refused, duplicate
  identifiers, one open per path, failed write, and 8 threads × 25
  upserts with nothing lost, which passed 20 runs in a row), the
  credential adapter against keyring-core's mock store, and
  `DestinationService` over the JSON repository (the raw file holds no
  key). The 3 live tests are ignored.
- `cargo clippy --workspace --all-targets -- -D warnings` and
  `cargo fmt --all -- --check`; `cargo build -p openrecord-desktop`;
  `cargo deny check` (advisories, bans, licenses, sources ok);
  `cargo run -p xtask -- check-architecture`.
- `cargo tree -p openrecord-storage --target x86_64-unknown-linux-gnu` and
  `--target aarch64-apple-darwin` resolve the Linux and macOS stores.
  This resolves dependencies only; nothing was compiled for those
  targets.
- A smoke launch with `OPENRECORD_CONFIG_DIR` under `target/` logged the
  destination file path and created no file or directory.
- `cargo test --workspace --no-fail-fast` passes; the live tests of
  every crate stay ignored.
- In review, the catalog was re-read against the official pages of
  Twitch (ingest list and broadcasting guidelines), YouTube, Instagram,
  Kick, Facebook, X, LinkedIn, Steam, Vimeo (protocols and media kit),
  Dailymotion, Mixcloud, Telegram, Huya, Weibo, Odnoklassniki, TikTok,
  Restream (servers and SRT), Amazon IVS, Amazon IVS Real-Time,
  Cloudflare Stream and Owncast on 2026-12-12: every fixed URL and every
  limit matched the pages (LinkedIn's 30 fps and Twitch's 1080p60 at
  6000 kbps are the pages' encoder settings rather than stated maximums);
  the Kick, Steam and Restream notes were corrected.

Not verified:

- The Linux Secret Service and macOS keychain backends were never
  compiled or run here; only CI would compile them, and this branch has
  not been through CI yet.
- The live tests in `crates/storage/tests/os_credential_store_live.rs`
  are ignored and were not run (no run passed `--ignored`), so the real
  Windows Credential Manager behaviour (target name, persistence, UTF-16
  length limit) is not exercised. `cmdkey /list` shows no `OpenRecord`
  entry; that is consistent with the tests not having run, not a proof,
  because they delete their entries.
- Directory sync on Unix; a Windows rename failing while another program
  (antivirus, an editor) holds the file open.
- Catalog values against live ingests; every catalog fact comes from the
  pages listed in `platform.rs`, read through a documentation fetcher.

## Compliance and license notes

New crates, all MIT OR Apache-2.0: `keyring-core` 1.1.0,
`windows-native-keyring-store` 1.1.0 (Windows),
`apple-native-keyring-store` 1.0.3 with `security-framework` 3.7.0 and
`security-framework-sys` 2.17.0 (macOS),
`zbus-secret-service-keyring-store` 1.0.1 with `secret-service` 5.2.0
(Linux). `dirs` 6.0.0 (MIT OR Apache-2.0) was already in the lock file
through GPUI. `cargo deny check` passes. The catalog stores facts (URLs,
numbers, short restriction sentences in our own words), not copied text.

## References

- RFC 9725, WebRTC-HTTP Ingestion Protocol (WHIP), section 5:
  <https://www.rfc-editor.org/rfc/rfc9725.html>
- Microsoft, CREDENTIALW structure (Persist values, generic target name
  prefix, `CRED_MAX_CREDENTIAL_BLOB_SIZE`):
  <https://learn.microsoft.com/en-us/windows/win32/api/wincred/ns-wincred-credentialw>
- Rust standard library, `std::fs::rename` (replacement and per-system
  behaviour): <https://doc.rust-lang.org/std/fs/fn.rename.html>
- `dirs::config_local_dir`:
  <https://docs.rs/dirs/6.0.0/dirs/fn.config_local_dir.html>
- keyring-rs project (keyring, keyring-core and the store crates):
  <https://github.com/open-source-cooperative/keyring-rs>
- crates.io metadata of `keyring`, `keyring-core`,
  `windows-native-keyring-store`, `apple-native-keyring-store` and
  `zbus-secret-service-keyring-store`:
  <https://crates.io/api/v1/crates/keyring-core> and siblings.
- Platform sources: see the module documentation of
  `crates/domain/src/platform.rs`.
