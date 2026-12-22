# ADR-0086: Reading the plugin manifest file and the capability gate

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-21
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 12.1 (versioned manifest and capability model);
  ADR-0064 (plugin ABI, manifest and capabilities, proposed); ADR-0063
  (file conventions, versioned envelope).
- **Supersedes / superseded by:** none

## Context

ADR-0064 fixes the domain model of a plugin (`openrecord_domain::plugin`)
and shows `openrecord-plugin.json` by one example. It leaves to the
adapter how the file is read: the names of most capabilities, what
happens to a field the build does not know, a key written twice, the
targets a media plugin may name, and the form of `files`. It also says
the host links only the interfaces a granted capability justifies,
without a type that does it.

ADR-0063 rule 1 says unknown fields are ignored when a file is read. That
rule is for files Open Record writes itself. A manifest is written by a
third party and signed: anything this build does not understand in it is
a promise the build cannot check.

## Decision

`openrecord-plugins` reads the manifest with `manifest::decode`, a pure
function of the bytes, and checks it in this order, stopping at the
first broken rule:

1. At most 64 KiB (ADR-0064), checked before parsing.
2. One UTF-8 JSON value: no byte order mark, nothing after the value but
   white space, nesting at most 128 deep (serde_json's limit). **A key
   given twice in one object is refused**, at any depth:
   `serde_json::Value` keeps the last one, so two readers could disagree
   on what a signed manifest says. A small JSON tree with its own visitor
   does this; no new dependency.
3. The envelope: `format` must be `openrecord.plugin` (otherwise "not a
   manifest"), `version` a whole number; 0 is refused, and a version
   above 1 is refused as newer before any other field is read.
4. The fields of format 1 one by one, each present and of its type, in
   the order of ADR-0064's example (`id`, `name`, `plugin_version`,
   `publisher`, `license`, `kind`, `host_api`, `capabilities`, `limits`,
   `entry`, `files`), each with the rules below. Numbers must be whole
   and not negative where a count is meant: `1.0`, `-1` and `1e2` are
   refused. Inside `limits`, a capability object or a file, a field
   format 1 does not define is refused as that object is read.
   - Names on the wire, each from an exhaustive `match`, so a capability
     added to the domain does not build without one: `kind` is
     `component` or `media-process`; capabilities are `read-scenes`,
     `switch-scenes`, `read-output-state`, `control-outputs`,
     `read-chat`, `send-chat`, `notify`, `video-source`, `audio-source`,
     `audio-effect`, `video-filter`, and
     `{"storage": {"quota_bytes": n}}`. An unknown name is refused, not
     skipped: a plugin asking for a power this build cannot show the
     user is not installed.
   - `host_api`: one version, read as `VersionRange::compatible_with`.
   - `limits` may be left out, as may either of its fields, for the
     domain defaults (64 MiB, 50 ms).
   - `entry`: a component has exactly `{"any": path}`; a media plugin
     one path per target and no `any`. Targets are `<os>-<arch>` with
     `os` in `windows`, `linux`, `macos` and `arch` in `x86_64`,
     `aarch64`; any other key is refused.
   - `files`: at most 1,024 (counted before any item is read), each
     `{"path", "size", "sha256"}`: a size up to 256 MiB, a SHA-256 in 64
     lower-case hexadecimal digits (one spelling per digest). Paths
     follow ADR-0064 (relative, `/`, no `.` or `..` segment, no colon,
     no backslash, no control character, unique without case) and,
     because packages are unpacked on Windows too, refuse what Windows
     would rename or refuse: `<>"|?*`, a segment ending in a dot or a
     space, and the device names `CON`, `PRN`, `AUX`, `NUL`,
     `COM1`-`COM9`, `LPT1`-`LPT9` with any extension (so `con.d/x` is
     refused). A path is at most 255 bytes. A file may not sit where
     another file needs a folder (`bin` and `bin/x`).
5. **No other field at the top level**, unlike ADR-0063 rule 1: a new
   field raises the format version, and a newer manifest is refused as
   such.
6. `PluginManifest::validate`.
7. Every entry path is listed in `files`, compared exactly.

Errors name the place in the format (`files[3].sha256`) and never repeat
what the manifest holds: serde_json's messages quote the input, so only
their category and position are kept. Each error maps to
`PluginHostError::Invalid`.

`compatibility::entry_to_run(file, host, target)` checks the host API
first (`HostTooOld` with the version needed, `HostTooNew` when the
plugin's range ended before this host; both `Incompatible` at the port),
then the entry for `Target::current()` (`WrongSystem`). The host API of
this build is `HOST_API_VERSION`, 0.1.0, the WIT package of ADR-0064.

`gate::CapabilityGate::new(manifest, granted)` exists only for a valid
manifest whose capabilities `granted` covers (consent is all or nothing).
It holds what the manifest asked for and nothing granted beyond it: a
grant kept from an earlier version, or a larger quota, gives nothing
(least privilege). The host asks it:

- at link time, `check_imports`: `log` is always allowed; `scenes`,
  `outputs`, `chat`, `notify` and `storage` only when a capability held
  calls into them; a media plugin is never linked as a component;
- at each call, `check(capability)`: reading and switching scenes share
  the `scenes` interface but not a capability; `Storage { quota_bytes: n }`
  asks whether `n` bytes may be kept.

## Options considered

- **Ignore unknown fields (ADR-0063 rule 1).** Keeps older builds able to
  read newer manifests of the same version, but lets a signed manifest
  say something the build silently drops, such as a future network
  capability. Refused for manifests.
- **Derive `Deserialize` with `deny_unknown_fields`.** Refuses duplicate
  fields in structs, but serde's messages quote the input and say little
  about where a list item is; capabilities and entries are maps or
  mixed lists that would need custom code anyway.
- **TOML.** ADR-0064 chose JSON in the ADR-0063 envelope, and
  `serde_json` is already a dependency of this crate.

## Consequences

- A manifest that works today keeps working: format 1 is frozen, and a
  new field or capability raises the format version, refused as newer by
  older builds.
- The caps of ADR-0064 do not agree: a file entry with its 64-digit
  digest takes about 98 bytes at the shortest, so 64 KiB holds about
  660 of them and no valid manifest reaches 1,024 files. The count is
  still checked first. Which cap to change is the owner's call.
- Not done here: hashing the files against `files` and reading the
  package container (`TASK.md` 12.4), the signature, the WIT world and
  linking (12.2, 12.3), and writing manifests (the SDK, 12.5).

## Verification

Unit tests in `crates/plugins` (37): the ADR-0064 example; a table per
rule (cap, JSON syntax, duplicate keys at depth, envelope, every required
field, every type, unknown fields, kinds and capabilities, identifier and
version errors, every domain rule, entry and target rules, path rules,
sizes and digests); every wire name read back; host API boundaries; the
gate's grants, quotas and imports; and errors checked to never contain a
marker written into the manifest.
