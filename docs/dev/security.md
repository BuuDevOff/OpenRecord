# Security model

Part of the [developer guide](README.md). What a change must keep true.
The full analysis is in [`docs/security/`](../security/):

- [`threat-model.md`](../security/threat-model.md): assets, attackers,
  trust boundaries, threats per area with what the code does and the
  gaps left, the privileges the app uses, and the gaps ranked;
- [`plugin-supply-chain.md`](../security/plugin-supply-chain.md): how a
  plugin gets from its author to a running program, and what a registry
  has to do;
- [`privacy.md`](../security/privacy.md): what is sent, to whom and
  when, what is kept on the computer, and how to remove it all;
- [`fuzzing.md`](../security/fuzzing.md): the malformed-input tests of
  every parser of outside data, secret scanning and the dependency
  audit.

Report a vulnerability privately as [SECURITY.md](../../SECURITY.md)
says, never in a public issue.

## Secrets

- Stream keys, SRT passphrases, relay keys and sign-in tokens are kept
  in the operating system's credential store (`OsCredentialStore`,
  [ADR-0014](../adr/0014-destinations-platform-catalog-and-credential-storage.md),
  [ADR-0085](../adr/0085-srt-passphrase-credential-kind.md),
  [ADR-0253](../adr/0253-platform-accounts-on-the-accounts-page.md)),
  never in the JSON files, the logs, crash logs or the clipboard.
- A destination list kept in memory never writes keys to the system
  store, and a saved list never refers to keys kept only in memory: the
  two are replaced together in the composition root.
- A key is sent only to its own server. Secrets in the code are wrapped
  in types (`Secret`) whose `Debug` output hides them.
- `cargo run -p xtask -- check-secrets` fails if a tracked file looks
  like a private key, a stream key or a token. Never commit real keys,
  tokens, recordings or local settings; tests use made-up values.

## Files

- Settings files are versioned and written atomically (temporary file,
  sync, rename; `crates/storage/src/atomic.rs`). A corrupt file is moved
  aside, a newer one refused and left as it was. On Linux and macOS the
  settings folder is created `0700` and its files `0600`.
- Files from outside (imported settings archives, scene files, plugin
  packages, recordings to repair) are read as untrusted: sizes capped,
  formats and versions checked, and every such parser covered by the
  malformed-input tests.
- Recordings are written with a checksummed recovery journal
  ([ADR-0013](../adr/0013-durable-checkpoints-and-recovery-journal.md));
  a recovery scan writes nothing, and a repair only ever writes a copy.

## Logs and crash logs

- Log lines carry keys, counts and file names, never a user path (it
  holds the account name), a window title, a device name, a stream key
  or a token. Errors that can reach a log follow the same rule.
- There is no log file. Crash logs are redacted and the newest ten kept
  ([Troubleshooting](troubleshooting.md#crash-logs)); the redactor says
  what it cannot catch, so panic messages must not hold titles or names
  as plain words.
- Crash and error reports are sent only once the user said yes, at the first
  start or in Settings > Privacy
  ([ADR-0377](../adr/0377-telemetry-only-after-a-yes.md)), and never by a development build
  ([ADR-0367](../adr/0367-crash-and-error-reports-the-user-allows.md)).
  They carry log lines, so the first rule above matters twice.
- Performance statistics and usage statistics each have a switch and a file
  of their own, and are never sent by a development build either
  ([ADR-0369](../adr/0369-telemetry-version-2.md)). A new field needs a line
  in [What the statistics hold](../telemetry.md): a test looks for it.
  They hold figures and the names of parts, never a text the user typed.
- Nothing else is sent. Anything more needs the user's consent first and a line
  in `privacy.md`.

## Network

The app connects only when the user asks, or for the update check:

- **Streams**: RTMPS to destinations that offer it, RTMP otherwise
  (which sends the key in clear; the threat model lists it as a gap).
- **Update check**: GitHub's releases API over HTTPS, or its releases page
  when the API asks to wait (ADR-0378), with no identifier;
  never in a development build or at version `0.0.0`. A downloaded
  installer must match the release's `SHA256SUMS.txt`
  ([ADR-0036](../adr/0036-update-check-against-github-releases.md)).
  Releases are not code-signed yet
  ([policy](../code-signing-policy.md)).
- **Platform sign-in**: OAuth with PKCE through the system's browser and
  a redirect listener that accepts plain HTTP only on a loopback
  address, opened when the user clicks Connect
  ([ADR-0189](../adr/0189-oauth-sign-in-with-pkce-and-a-loopback-redirect.md),
  [ADR-0253](../adr/0253-platform-accounts-on-the-accounts-page.md)).
- **Chat**: joined only when the user opens the chat
  ([ADR-0255](../adr/0255-chat-joined-in-the-app-when-the-user-opens-it.md)).

Launch opens no connection; composition tests check it (for example
`startup_contacts_no_chat_server_and_opening_the_chat_does`). Tests
connect only to 127.0.0.1.

## Privileges

- The app runs with the user's rights. It asks for administrator rights
  only to install or remove the virtual camera, through one Windows
  prompt; the elevated process does that one step and exits
  ([ADR-0033](../adr/0033-virtual-camera-self-install.md)). The threat
  model's section 5.8 lists what that step still trusts.
- `unsafe` code is kept to the crates that call the operating system or
  a driver ([Architecture](architecture.md#crates-and-layers)).

## Plugins

- A plugin is a separate process speaking a strict, size-capped protocol
  ([Plugins](plugins.md#protocol-1)), or a WebAssembly component that
  Open Record runs in a sandbox and that reaches only the interfaces its
  granted capabilities justify
  ([ADR-0311](../adr/0311-component-plugins-in-a-wasmtime-sandbox.md)).
  Both pass the same checks: a malformed frame stops the plugin, a
  malformed call is refused.
- Packages are signed with Ed25519; one nobody vouches for installs only
  after a warning and a box to tick
  ([ADR-0448](../adr/0448-unvouched-plugins-and-the-or-command.md)), a
  publisher key signs only identifiers under its prefix, and files and
  signature are checked again at every start
  ([ADR-0233](../adr/0233-plugin-packages-trust-and-registry.md)).
  Open Record is built with the public key of the site's registry; the
  user's `plugin-trust.json` adds publishers or names another registry.
- The user grants a plugin's capabilities in a permission prompt before
  it is turned on
  ([ADR-0256](../adr/0256-plugins-run-in-the-app-after-a-permission-prompt.md));
  the host refuses calls outside them and enforces quotas.
- On Windows each plugin process runs in a job object with a memory
  limit, a processor cap and only its pipes inherited, and ends with Open
  Record. It has fewer rights than the user: no administrator, almost no
  privilege and low integrity, so Windows refuses it every write to the
  user's files, settings and registry outside its own data folder
  ([ADR-0269](../adr/0269-plugin-processes-in-a-job-object.md)). It is
  not a sandbox: it still reads what the user can read and uses the
  network. On Linux and macOS a plugin process has the user's rights and
  none of these limits.
- No plugin starts on a safe start.

The threat model's plugin, sign-in and chat sections (5.4, 5.6, 5.7)
were written before those features reached the app; the ADRs above say
what the app does now.

## Dependencies

`cargo deny check` (CI's `deny.yml`, policy in
[`deny.toml`](../../deny.toml)) checks licences, advisories, sources and
bans. A new dependency needs an ADR with its licence, and the owner's
agreement; [`docs/licensing/`](../licensing/) holds the licence matrix.
