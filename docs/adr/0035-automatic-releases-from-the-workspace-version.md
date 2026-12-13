# ADR-0035: Automatic releases from the workspace version

- **Status:** proposed
- **Date:** 2026-12-13
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 1 (SemVer, release tags, third-party
  notices), section 14 (release packaging, signing, notes, checksums,
  SBOM) and section 16 (publishing alpha, beta and stable only when their
  gates pass); ADR-0004 (GPUI pin and license audit).
- **Supersedes / superseded by:** none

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
  are cached.
- **Third-party notices:** `cargo-about` 0.9.3 writes
  `THIRD-PARTY-NOTICES.html` for the desktop program's dependencies on
  the three targets (`tools/release/about.toml`), with the license
  allow-list of `deny.toml`, ignoring build and dev dependencies. It
  fails when a license cannot be determined.
- **Archives:** `OpenRecord-<version>-windows-x64.zip`,
  `OpenRecord-<version>-linux-x64.tar.gz` and
  `OpenRecord-<version>-macos-arm64.tar.gz`, each holding the program,
  `LICENSE`, `NOTICE`, `README.md`, `CHANGELOG.md` and
  `THIRD-PARTY-NOTICES.html`, plus `SHA256SUMS.txt`. File times are set to
  the commit time.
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
- The archives are not installers. The Windows installer, the macOS app
  bundle and DMG, the Linux AppImage or Flatpak, signing and
  notarization, an SBOM, and install, upgrade and uninstall tests are
  still open in `TASK.md` section 14.
- The Windows program is a console program: a console window opens next
  to the app. The download table says so until it changes.
- The Linux program is built on Ubuntu 24.04 and needs its glibc or a
  newer one.
- macOS on Intel, Linux on ARM and Windows on ARM are not built.
- Not verified yet: a published release. The run by hand on the pushed
  workflow is the evidence for the build and packing steps; see
  `docs/progress.md`.
