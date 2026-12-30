# ADR-0448: The site signs the list, other plugins come with a warning, and the `or` command

- **Status:** Proposed. The owner decided points 1, 3, 4 and 5 (2026-12-30).
- **Date:** 2026-12-30
- **Authors:** BuuDevOff
- **Related:** ADR-0064 (packages and trust), ADR-0233, ADR-0320 (the
  Marketplace), ADR-0346 (one file), ADR-0371 (the installer), ADR-0447 (the
  list on the site).
- **Code:** `crates/plugins/src/{registry,trust,package,added}.rs`,
  `crates/plugins/src/host/marketplace.rs`, `crates/updates/src/release_file.rs`,
  `apps/cli`, `apps/setup/src/path_list.rs`; the signing is in the site's own
  repository.
- **Supersedes / superseded by:** the rule of ADR-0064 that an unsigned or
  unknown program plugin is never installed.

## Context

The site lists plugins whose files stay on GitHub, but nothing signed that
list, so Open Record could not install from it. A plugin nobody vouched for was
refused outright, even its own author's. The owner asked for a list the site
signs, a warning in place of the refusal, and a command that adds a plugin to
the Marketplace.

## Decision

1. **Accepting a plugin on the site signs it.** The registry's key is on the
   site's server, which writes and signs the list again at each decision and
   every day. Open Record is built with the address and the public key. A
   registry named in `plugin-trust.json` takes the place of this one.
2. **The index has a version 2.** A version of a plugin carries the address,
   size and SHA-256 of its `.orplugin` file and the permissions it asks for.
   Fields a build does not know are passed over. A version without a file is
   still vouched for where it is installed, and is not offered. Version 1, a
   folder of packages, is still read.
3. **Permissions are shown before the download**, in the list and in the
   question. A permission this build does not know is shown as it is written.
4. **A plugin nobody vouches for installs after a warning** and a box to tick.
   The host refuses it without that, and keeps the hash of the manifest that
   was accepted: another manifest in its place does not start. Three things are
   still refused: a signature that does not match, a version the registry
   withdrew, and an identifier the registry gave to another key.
5. **`or plugin add`, `delete` and `list`** manage a list of the user's own,
   `plugins/added.json`, which the Marketplace shows under the registry's.
   A source is a GitHub link, a folder or a file. The list gives no trust: the
   install asks as in point 4. What comes from a link is kept with its size and
   hash, and a file changed since is refused.
6. **`or` is a program of its own**, in the terminal's subsystem, beside
   `openrecord.exe`. It never opens the plugin host, which would take the
   place of the one of a running Open Record. The Windows installer adds its
   folder to the machine's PATH and the uninstaller removes it; a PATH that
   cannot be written stops neither.

## Consequences

- Who takes over the site's server can sign a list. That is the price of a list
  that signs itself, against requirement 1 of
  `docs/security/plugin-supply-chain.md`. A person still accepts each version
  with a passkey, and the question before an install stays.
- A lost key needs a new version of Open Record: it has to be in the backups.
- An index lives 30 days, longer than the seven of that document, so that an
  outage of the site stops no install.
- An installed plugin accepted by the user is not updated by the Marketplace:
  they add its new version again, or install it from a file.
- `plugins.json` is written as version 2 once a plugin was accepted this way.
  An older Open Record refuses that file: no plugin runs there.
- The Windows installer is the only one that changes the PATH. The archives for
  Linux and macOS hold `or`, and the user links it where they like.
- An installer older than this one does not know the PATH entry: its
  uninstaller leaves it, leading nowhere.
