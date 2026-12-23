# ADR-0346: Plugins in one file, and the registry's news

- **Status:** Proposed
- **Date:** 2026-12-23
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 11.9, 12.4 and 12.6; ADR-0064 (packages, trust,
  the registry), ADR-0233 (the package reader and the host), ADR-0290 (the
  question before an install), ADR-0320 (the Marketplace).
- **Code:** `crates/plugins/src/package/archive.rs` (reader and writer),
  `crates/plugins/src/package.rs` (`read`), `crates/plugins/src/pack.rs`
  (`one_file`), `crates/application/src/services/plugin_news.rs`,
  `crates/ui/src/views/settings/plugins/news.rs`,
  `crates/ui/src/views/marketplace/news.rs`.
- **Supersedes / superseded by:** changes one point of ADR-0233, which
  rejected reading an archive with code of our own and left the single
  file to the owner.

## Context

ADR-0064 describes a package as one file, `<id>-<version>.orplugin`, "zip
or tar", and leaves the container open. ADR-0233 built packages as
folders, because the workspace has no zip or tar reader and because an
archive parser is a large attack surface for a file anybody can send. A
folder is awkward to hand over: it gets zipped, and the user has to
extract it and then find the right file in it.

The registry's list says which versions are new and which are withdrawn.
A withdrawn plugin was turned off when the list was refreshed, and nothing
said so; an update showed only to somebody who found the plugin in the
Marketplace.

## Decision

### The file

1. **An `.orplugin` file is one uncompressed ustar archive**, and exactly
   one such archive exists for a package: the manifest, the signature,
   then each file in the order the manifest lists it, then 1024 zero
   bytes. Owner, date and mode are fixed. Any tar tool lists it.
2. **The reader compares, it does not parse.** After the manifest's
   signature is good, the signed manifest gives every name, size and hash.
   The reader writes the header it expects and compares all 512 bytes. A
   name that leaves the folder, a link, a size that lies, an entry too
   many, twice or out of order are all a header that differs. No name from
   the archive is ever used as a path. The one number taken from a header
   is the manifest's size, held to 64 KiB. That is what answers ADR-0233's
   objection: there is no general archive parser.
3. **It cannot grow.** Nothing is compressed. The file's length must be
   the one the manifest gives, and the 256 MiB limit is checked before any
   file is read or written.
4. **The same checks as a folder**: signature, trust, index, version,
   system, hashes, and a component compiled but not run. Looking at the
   file writes nothing. Installing opens it once, hashes while copying
   into staging, and installs that copy. Update, rollback and the question
   do not know which of the two was picked.
5. **What is installed is what was shown.** The question and the review
   now carry the SHA-256 of the manifest file, which holds the hash of
   every other file. Before, only the manifest's fields and the signature
   state were compared, so another package signed by the same key with the
   same fields and another program could have taken the place of the one
   shown. This holds for folders too.
6. **A publisher makes the file** with `openrecord-plugin-pack one-file`,
   from the signed folder, which stays the form a registry serves. A name
   over 100 bytes, or a folder over 155, does not fit and is refused there.

### The news

7. **Settings > Plugins and the Marketplace say**, for each plugin
   installed, that the registry has a newer version or withdrew the one
   installed. Both read the last list accepted, in memory, when they open.
8. **Nothing connects when a page opens** (ADR-0320, point 4). Check for
   updates, on the Plugins page, reads the list at the user's press, as
   Refresh the list does in the Marketplace.
9. **An update goes through the question.** Its button downloads the
   package, which is then checked and shown under that line. A list
   out of date offers nothing until it is read again.
10. **Reading the news turns nothing off.** The host turns a withdrawn
    plugin off as it accepts the list (ADR-0064) and refuses to turn it on
    again; the news says that it did. `PluginRegistryPort` gains
    `is_withdrawn`, answered from memory, since the shelf leaves withdrawn
    versions out.

## Alternatives considered

| Option | Why not |
|---|---|
| The `zip` or `tar` crate | A new dependency with a general parser: compression, links, long names, sparse files, none of which a package needs. |
| Zip by hand | Two places name each file, and compression brings growth. |
| A container of our own, without names | Smaller by little, and no tool could list it. |
| Read the list as a page opens | ADR-0320 refuses it: opening a page would tell the registry's server that this computer uses it. |
| Turn a plugin off when the news is drawn | Reading a page must not change what runs. |

## Consequences

- A publisher can send one file, and the user picks it without extracting.
- An archive made or changed by another tool is refused, even with the
  same files: only the pack tool's form is read.
- A package with a very long path has to stay a folder.
- A withdrawal is learnt only when the user reads the list. If that is not
  often enough, reading it by itself, with a setting to allow it, is a new
  decision.

## Verification

- `crates/plugins/src/package/archive_tests.rs`: what is unpacked equals
  the folder; thirteen changes to the archive and eight files that are no
  signed package are refused with their reason, writing nothing outside
  staging; a package that says it is larger than allowed.
- `crates/plugins/tests/fuzz_plugin_archive.rs`: mutated files, half with
  their checksums right.
- `crates/plugins/src/host/tests/one_file.rs`: install, update, going
  back, and a file replaced between the question and the install, by
  another package that shows the same too.
- `crates/plugins/src/host/tests/news.rs`,
  `crates/application/src/services/plugin_news.rs`,
  `crates/ui/src/views/settings/plugins/news_tests.rs` and
  `crates/ui/src/views/shell/registry_tests.rs`: the news, the button and
  the question.
- `apps/desktop/src/plugins_one_file_tests.rs`: both through what the app
  gives the interface.

Not verified: the pages on a real screen, a registry over the Internet,
and an `.orplugin` file on Linux or macOS.
