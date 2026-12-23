# ADR-0085: SRT passphrase credential kind

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-21
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 9.3b (SRT passphrase credential kind), 9.2c (SRT
  transport); ADR-0014 (destinations and credential storage), ADR-0023
  (stream transports, requirement 5 of the SRT section).
- **Code:** `crates/application/src/ports/destinations.rs`
  (`CredentialKind::SrtPassphrase`, `CredentialKind::ALL`),
  `crates/application/src/services/destinations.rs`
  (`validate_srt_passphrase`, `SrtPassphraseChange`,
  `DestinationService::{add_with_srt_passphrase,
  update_with_srt_passphrase, edit_with_srt_passphrase,
  has_srt_passphrase}`, `PublishTarget::srt_passphrase`),
  `crates/storage/src/credentials.rs` (entry name and label).
- **Supersedes / superseded by:** none. Completes the "SRT passphrases
  have no credential kind yet" item of ADR-0014's threat model.

## Context

Restream generates a passphrase for every SRT stream, and Amazon IVS
needs one unless the channel allows insecure ingest (ADR-0014, catalog
restrictions). ADR-0014 refuses an SRT URL that carries `passphrase` or
`streamid`, so the secret cannot land in `destinations.json`, but left
no other place for it: an SRT destination that needs a passphrase was
saved and resolved without one. ADR-0023 lists the credential kind as a
prerequisite of the SRT transport, with the same redaction rules as a
stream key.

## Decision

- **Kind.** `CredentialKind::SrtPassphrase`, stored through the existing
  `CredentialStore` port. The OS adapter names it
  `<profile>/destination-<id>/srt-passphrase` (Windows target
  `OpenRecord/<user>`, local persistence) and labels it
  `Open Record SRT passphrase for destination <id>` on Linux, as
  ADR-0014 does for the other kinds. `CredentialKind::ALL` lists every
  kind; the service deletes all of them when a destination is removed
  and before a new identifier is used.
- **Validation** (`validate_srt_passphrase`). Surrounding whitespace is
  trimmed, as for a stream key. The rest must be 10 to 80 bytes, the
  range libsrt documents for `SRTO_PASSPHRASE`
  (`docs/API/API-socket-options.md` in Haivision/srt, read on
  2026-12-21), without control characters. Spaces between other
  characters are kept: libsrt takes any string, and on a custom server
  the passphrase is chosen by whoever runs the listener. Problems are
  fixed messages (`PassphraseProblem`) that never repeat the value.
  Amended on 2026-12-23: the app takes 79 bytes at most (`ed764b2a`).
  FFmpeg, OBS and the SRT library Open Record uses refuse 80, so a
  destination could be saved with a passphrase no stream can use.
- **Only SRT.** A passphrase given for a destination that does not use
  SRT is refused (`DestinationError::SrtPassphraseNeedsSrt`) before
  anything is stored.
- **Optional.** A passphrase is never required: an SRT ingest may run
  unencrypted (Amazon IVS with insecure ingest allowed, a local
  listener). The catalog has no field saying which platforms require
  one, and adding it is left to the SRT transport track, which can also
  report a refused handshake per destination.
- **Ordering** follows ADR-0014. `add_with_srt_passphrase` stores the
  stream key, then the passphrase, then the destination; if the
  passphrase or the destination fails to save, the secrets already
  stored are deleted again (a failed deletion is logged with the
  destination identifier and the kind only).
  `update_with_srt_passphrase` and `edit_with_srt_passphrase` apply the
  key change, then the passphrase change (`SrtPassphraseChange::Keep`,
  `Replace`, `Remove`), then save the destination; a later failure
  keeps the earlier changes, as `update` already did for the key.
- **Leaving SRT.** When a stored SRT destination is edited to another
  protocol, its passphrase is deleted even with `Keep`, so it does not
  linger under a destination that can no longer use it. A destination
  that was not SRT and stays so does not touch the credential store on
  edit, which keeps ADR-0014's promise that `update` with `Keep` works
  without a store.
- **Resolution.** `PublishTarget` gains `srt_passphrase`, loaded under
  the service lock with the stream key, and only for SRT: other
  protocols cost no extra store read (each read can prompt on macOS and
  Linux). Its `Debug` output prints `Secret(<redacted>)`.
- **Existing API.** `add`, `update` and `edit` keep their signatures and
  behave as `..._with_srt_passphrase` with no passphrase and `Keep`.

## Options considered

### Option A: a separate credential kind (chosen)

- Pros: ADR-0014 and ADR-0023 already asked for it; the passphrase gets
  the store's access control and the existing redaction for free.
- Cons: one more store entry per SRT destination, and every
  `PublishTarget` literal gained a field.

### Option B: the passphrase in the stream key, as `streamid|passphrase`

- Pros: no new kind, no change to the service API.
- Cons: an ad hoc format the user must type, which breaks on a stream ID
  that contains the separator, and a key field that means different
  things per protocol.

### Option C: allow `passphrase` in the SRT URL

- Rejected: the URL is written to `destinations.json` and shown in
  `Debug` output, which ADR-0014 forbids for secrets.

## Consequences

- The Settings form (UI track, `crates/ui/src/views/settings/destinations`)
  still has no passphrase field, and both its URL check and the
  service's `UrlProblem::SrtSecretInQuery` still tell the user to put an
  SRT passphrase in the stream key field. The form should call
  `add_with_srt_passphrase` and `edit_with_srt_passphrase`, and both
  messages should then point to the new field.
- The Settings demo credential store
  (`crates/ui/src/views/settings/destinations/demo.rs`) deletes only the
  stream key and the token; it can use `CredentialKind::ALL`.
- Nothing consumes `srt_passphrase` yet: SRT destinations still fail
  with `UnsupportedProtocol` until the SRT transport (TASK 9.2c) exists.
- A hand-edited settings file that changes a destination's protocol away
  from SRT leaves its passphrase in the store until the destination is
  removed; it is never sent, because only SRT reads it.

## Verification

Run on Windows 11 Pro 10.0.26300, through the in-memory credential store
and keyring-core's mock store only; the OS store was not used.

- `cargo test -p openrecord-application`: 455 passed. 11 new tests in
  the destination service (39 there in all) cover the passphrase
  (validation bounds counted in bytes, refusal for non-SRT,
  storage apart from the destination, resolution and `resolve_enabled`,
  keep, replace and remove, deletion when leaving SRT, no store access
  when editing a non-SRT destination, no stale passphrase inherited,
  removal, rollback when the destination or the passphrase fails to
  save, and redaction of `PublishTarget`, `SrtPassphraseChange` and the
  errors), and one checks `CredentialKind::ALL`.
- `cargo test -p openrecord-storage`: 138 passed, 3 live tests ignored
  and not run (entry name, label, no collision between kinds).
- `cargo test -p openrecord-streaming`: 127 passed after the
  `PublishTarget` literals gained `srt_passphrase: None`.
- `cargo clippy --all-targets -- -D warnings` for
  `openrecord-application`, `openrecord-storage`, `openrecord-streaming`
  and `openrecord-ui` (unchanged, compiled against the new API), and
  `cargo check -p openrecord-desktop`; `cargo fmt --all -- --check`;
  `cargo run -p xtask -- check-architecture`.
