# Releasing

Part of the [developer guide](README.md). For maintainers.

Releases are built and published by `.github/workflows/release.yml`
(ADR-0035). The version in `Cargo.toml` decides: nothing is released while
`[workspace.package] version` is `0.0.0` or already tagged. To release:

1. In `CHANGELOG.md`, move the `[Unreleased]` entries to a new
   `## [<version>] - <YYYY-MM-DD>` section, and leave `[Unreleased]` empty.
2. Set `[workspace.package] version` to `<version>` and run `cargo check`
   so `Cargo.lock` follows.
3. Commit (`chore(release): <version>`) and push to `main`.

When `ci` passes on that commit, the workflow builds the Windows, Linux and
macOS programs, packs them with the license files and checksums, and
publishes the Windows files as `v<version>` with the changelog section as
its notes. A `0.x`
version is a pre-release. Do not call a release alpha, beta or stable
before its gate in
[`docs/progress/release-review.md`](../progress/release-review.md#release-gates)
passes, unless the owner says so, as for the alpha on 2026-12-27 and the beta on 2026-12-30.

**Which number to raise.** Versions follow
[Semantic Versioning 2.0.0](https://semver.org/spec/v2.0.0.html). What a
version promises is what a user or a plugin author has: the settings and
recording files, the plugin protocol, and the command line. No crate is
published, so no Rust interface is promised.

| Change | `0.x` | From `1.0.0` |
|---|---|---|
| Something above stops working, or an older file is no longer read | `0.(x+1).0` | the major number |
| A feature; a new file format version that still reads the older ones | `0.(x+1).0` | the minor number |
| Fixes only | `0.x.(y+1)` | the patch number |
| A build for testers before a version | `-alpha.1`, `-beta.1`, `-rc.1` after it | the same |

The tag is `v<version>`; the workflow makes it, nobody pushes one by hand,
and a published tag never moves.

**What each release carries:** the changelog section, `SHA256SUMS.txt`, a
bill of materials per platform (CycloneDX, ADR-0325), the third-party
notices in every package, and an attestation that the files were built by
this repository's workflow from the tagged commit, checked with
`gh attestation verify <file> --repo BuuDevOff/OpenRecord`. The Windows
files are not code-signed; the release notes say so.

To check the build and the archives without publishing, run the workflow
by hand (Actions > release > Run workflow); the files are kept as the
run's artifacts. Either way `tools/release/windows/check-installer.ps1`
installs, changes and uninstalls the Windows program on the runner, updates
it from the latest published release, then goes back to that release and
updates again, with the settings kept. Each platform gets a bill of
materials (ADR-0325).

To go back to an earlier version on a computer, close Open Record and run
that version's setup: it takes the place of the installed one. This holds
from `0.1.0-alpha.3` on; an earlier setup installs a second copy in the
person's own folder. An older version may not read what a newer one saved.

## The package of the Microsoft Store

Made by hand for now ([ADR-0472](../adr/0472-a-copy-for-the-microsoft-store.md)),
from the folder `stage.sh` fills, or one that holds `openrecord.exe`, `or.exe`
and the documents:

```
python tools/release/windows/store/pack.py stage out --identity <name> --publisher <CN=...> --publisher-name <name>
```

The three names are under **Product identity** in Partner Center. Without them
the package is only for a try: on a computer in developer mode,
`Add-AppxPackage -Register out\package\AppxManifest.xml` installs it and
`Get-AppxPackage *OpenRecord.Try* | Remove-AppxPackage` removes it. Upload the
`.msix` unsigned: the Store signs it.

## Signing the Windows files

Nothing is code-signed. SignPath Foundation did not accept the project
(2026-12-31), so the steps below, written for it, stay off: the workflow skips
them while `SIGNPATH_ORGANIZATION_ID` is not set
([ADR-0434](../adr/0434-windows-files-signed-through-signpath.md),
[policy](../code-signing-policy.md)). They would be turned on this way:

1. In SignPath, add the predefined **GitHub.com** trusted build system and link
   it to the project.
2. Add two artifact configurations, `programs` and `setup`, with the contents
   of the two files of `tools/release/windows/signpath/`. Paste them again when
   they change: `or.exe` is in `programs` since ADR-0448.
3. Keep two signing policies: `test-signing`, and `release-signing` with
   approval by hand.
4. In the repository's settings, add the variables `SIGNPATH_ORGANIZATION_ID`
   and `SIGNPATH_PROJECT_SLUG`, and the secret `SIGNPATH_API_TOKEN`: the token
   of a SignPath user who may only submit.
5. Run the release workflow by hand with **Sign the Windows files with
   SignPath's test certificate** ticked. It publishes nothing.

From then on, a release waits for two approvals in SignPath: the programs, then
the installer made from them. Each waits two hours, after which the run fails and
nothing is published; run its failed jobs again. The notes say the files are
signed only if every signature verifies.
