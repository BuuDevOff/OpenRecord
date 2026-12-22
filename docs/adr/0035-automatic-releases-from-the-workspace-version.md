# ADR-0035: Automatic releases from the workspace version

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-13
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 1 (SemVer, release tags, third-party
  notices), section 14 (release packaging, signing, notes, checksums,
  SBOM) and section 16 (publishing alpha, beta and stable only when their
  gates pass); ADR-0004 (GPUI pin and license audit).
- **Supersedes / superseded by:** none; ADR-0325 adds the SBOM, the
  optional signature and the upgrade and rollback check

## Context

The owner asked for releases built and published by CI, with a build for
each platform. Open Record had no release workflow: `ci.yml` checks,
lints and tests on Windows, Linux and macOS, and `deny.yml` audits the
dependencies. The workspace version is `0.0.0` and the README says there
are no releases yet.

Constraints that shaped the choice:

- `TASK.md` section 16 allows the alpha, beta and stable releases only
  when their acceptance gates pass. A release must be a decision, not a
  side effect of any `feat:` commit.
- `CHANGELOG.md` is written by hand (Keep a Changelog): entries go under
  `[Unreleased]` and move to a version section when it is tagged.
- Several branches are worked on at once and merged into `main` with
  fast-forward merges. A bot commit on `main` after every release would
  make every one of them merge again.
- The repository does not let GitHub Actions open pull requests
  (`can_approve_pull_request_reviews` is false), and changing that is the
  owner's call.
- The binaries link MIT, Apache-2.0, BSD and other licensed crates whose
  license texts must ship with them; `NOTICE` lists only GPUI and the
  Windows crates.
- Nothing is code-signed: there is no certificate.

## Options considered

1. **release-please, as in BTMS.** It reads Conventional Commits, opens a
   release pull request with the next version and its changelog, and tags
   when that pull request is merged (BTMS merges it at once). It needs the
   Actions pull request setting. It writes its own changelog sections
   above `[Unreleased]`, and the merged pull request adds a commit to
   `main` on every release. It would also release on any `feat:` or
   `fix:`, which section 16 rules out for now. Rejected.
2. **Tags pushed by hand trigger the build.** Simple, but the tag and the
   version in `Cargo.toml` can disagree, and the published program would
   report the wrong version. Rejected.
3. **The version in `Cargo.toml` decides (chosen).** Changing
   `[workspace.package] version` to a new version, with its section in
   `CHANGELOG.md`, is the decision to release. CI sees it after the
   commit passes `ci`, builds, and publishes `v<version>` from that
   commit. No pull request, no bot commit, no repository setting.

## Decision

`.github/workflows/release.yml` runs after every `ci` run on `main` that
passed for a push, and by hand.

- **Plan** (`tools/release/release.py plan`): reads the workspace
  version. `0.0.0` means no release yet, and a version whose tag
  `v<version>` exists is done: the run stops there. A new version needs a
  non-empty `## [<version>]` section in `CHANGELOG.md`, or the run fails.
- **Build:** `cargo build --release --locked -p openrecord-desktop` on
  `windows-latest` (x64), `ubuntu-latest` (x64) and `macos-latest`
  (Apple silicon), with the toolchain of `rust-toolchain.toml`. Each job
  checks the runner's architecture first, so an archive name never lies.
  The release build starts from a clean `target`; only downloaded crates
  are cached. On Windows the target directory is on `C:`. What was
  observed: on the `windows-2025-vs2026` image, one release build under
  `D:\a` failed while rustc wrote LLVM bitcode ("A device which does not
  exist was specified", os error 433), although `D:` is NTFS with 147 GB
  free; the same build then passed with its target on `C:`. The cause is
  not known.
- **Third-party notices:** `cargo-about` 0.9.3 writes
  `THIRD-PARTY-NOTICES.html` for the desktop program's dependencies on
  the three targets (`tools/release/about.toml`), with the license
  allow-list of `deny.toml`, ignoring build and dev dependencies. It
  fails when a license cannot be determined.
- **The program's icon:** the owner asked for the program to carry the
  Open Record logo. `tools/release/icons.py` makes
  `apps/desktop/assets/openrecord.ico`, `.icns` and `.png` from
  `docs/assets/logo.png` (a 1024 x 1024 square centred on it); the files
  are committed.
  - Windows: `apps/desktop/build.rs` compiles the icon, as resource 1,
    and the version information (product name, version, copyright) into
    `openrecord.exe` with `winresource` 0.1.34 (MIT, a build dependency
    only, `toml` feature off). GPUI loads icon resource 1 for its window
    class, so the same icon shows in Explorer, on the taskbar and in the
    title bar.
  - macOS: the archive holds `Open Record.app` (`Contents/MacOS/openrecord`,
    `Contents/Resources/openrecord.icns`, an `Info.plist` with the bundle
    identifier `fr.buudevoff.openrecord`), with an ad-hoc signature made
    on the runner. A bare program has no icon on macOS.
  - Linux: the archive holds `openrecord.png` and `openrecord.desktop`
    next to the program; an ELF program has no icon of its own.
- **Installers:** the owner asked for one file to open per platform.
  Each build job makes and checks its platform's file on its own runner,
  from the files `tools/release/stage.sh` puts together (the program, what
  goes with it above, `LICENSE`, `NOTICE`, `README.md`, `CHANGELOG.md`
  and `THIRD-PARTY-NOTICES.html`):
  - `OpenRecord-<version>-windows-x64-setup.exe`: an Inno Setup 6
    installer (`tools/release/windows/openrecord.iss`; Inno Setup is on
    the Windows runner image). It installs for the current user without
    administrator rights, in `%LOCALAPPDATA%\Programs\Open Record`, or for
    all users when chosen; it adds a Start menu shortcut, an optional
    desktop shortcut and an uninstaller, and closes a running Open Record
    before an update. Its `AppId` is fixed and never changes, so Windows
    sees a new version as an upgrade. It does not install the virtual
    camera. The job installs it silently, checks the program, the license
    files and the shortcut, uninstalls it and checks they are gone.
  - `OpenRecord-<version>-macos-arm64.dmg`: a compressed disk image
    (`tools/release/dmg.sh`, `hdiutil`) with `Open Record.app` and a link
    to Applications. The job mounts it and verifies the app's signature.
  - `OpenRecord-<version>-linux-x64.AppImage`
    (`tools/release/appimage.sh`): one file that runs the program.
    `appimagetool` 1.9.1 and the AppImage runtime of release `20251108`
    are downloaded and checked against pinned SHA-256 sums. The runtime
    becomes part of the file; it is MIT licensed and links musl, libfuse
    (LGPL-2.1), squashfuse, zstd and zlib statically; its license file is
    in the AppImage. The program still takes fontconfig, Wayland or X11
    and xkbcommon from the system: the job extracts the AppImage and
    prints what the program links.
- **Portable archives:** `OpenRecord-<version>-windows-x64.zip` and
  `OpenRecord-<version>-linux-x64.tar.gz` hold the same files, for running
  without installing. File times are set to the commit time. Staged files
  travel between jobs as a tar, which keeps the executable bits.
  `SHA256SUMS.txt` covers every file.
- **The Windows program is a windowed program** in a release build
  (`windows_subsystem = "windows"`): opened from its shortcut, it shows no
  console window. Its log lines then go nowhere; a debug build keeps the
  console.
- **Publish:** the release is created as a draft at the planned commit,
  given its files, then published, which creates the tag; a failure
  leaves at most a draft, which the next run replaces. A published
  release is never changed. A `0.x` version or one with a pre-release
  part is a GitHub pre-release. The notes are the version's changelog
  section and a download table that says, per platform, what has and has
  not been run, that nothing is signed and that the license is a draft.
- **By hand:** Actions > release > Run workflow builds and packs the
  chosen branch, named `<version>-<short commit>`, and keeps the files as
  the run's artifacts for 30 days. It never publishes.
- Only the publish job may write to the repository
  (`contents: write`); the others read. Third-party actions are pinned to
  commit SHAs, as in `ci.yml`.

Releasing is: move the `[Unreleased]` entries to `## [<version>] -
<date>`, set `[workspace.package] version`, refresh `Cargo.lock`, and
push to `main`. `CONTRIBUTING.md` describes it.

## Consequences

- No release happens until someone changes the version; the first
  public release stays the owner's decision. Pushing this workflow is
  inert: the version is `0.0.0`.
- The version in the program, the tag and the changelog section always
  agree.
- Every merge into `main` runs a plan job of a few seconds; builds run
  only for a release or by hand.
- Signing and notarization, an SBOM, a Flatpak, and upgrade tests from
  one published version to the next are still open in `TASK.md`
  section 14. The installers are tested on the runners only: install and
  uninstall on Windows, mounting and the signature on macOS, extraction on
  Linux.
- The AppImage ships the AppImage runtime, which links libfuse (LGPL-2.1)
  statically. It is a separate program from Open Record, with its source
  public at the pinned release, but publishing it is a licensing choice:
  the owner approves it before the first release with an AppImage.
- A release build of the Windows program writes no log anywhere until
  logs go to a file (`TASK.md` section 13).
- The bundle identifier `fr.buudevoff.openrecord` is new and matters
  later (macOS permissions, the camera extension of `TASK.md` 7.9f); it is
  part of this proposal.
- The macOS app is not signed with a Developer ID nor notarized: after
  download, macOS refuses to open it until the quarantine flag is
  removed. The release notes say how.
- The Linux program is built on Ubuntu 24.04 and needs its glibc or a
  newer one.
- macOS on Intel, Linux on ARM and Windows on ARM are not built.
- Not verified yet: a published release. The run by hand on the pushed
  workflow is the evidence for the build and packing steps; see
  `docs/progress.md`.
