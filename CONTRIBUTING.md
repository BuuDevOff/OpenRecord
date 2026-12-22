# Contributing to Open Record

Thank you for your interest in Open Record. This project is in pre-alpha and
the contribution process is deliberately strict: we want the foundation to be
solid before scaling the contributor base.

Before contributing please read:

- [README.md](README.md) — development status and project goals
- [TASK.md](TASK.md) — the authoritative, dependency-ordered roadmap
- [LICENSE](LICENSE) — the draft Source Available license
- [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md)
- [SECURITY.md](SECURITY.md)
- [The developer guide](docs/dev/README.md) — building and testing on
  Windows, the architecture, ADRs, plugins, troubleshooting and the
  security model

## Ground rules

1. **All source code, comments, identifiers, commit messages, PR titles and
   technical documentation are written in English.** Translations of user-facing
   strings live in localization resource files.
2. **No fabricated results.** Never claim that tests passed, that a platform
   was validated, that a benchmark reached a target, or that a feature works,
   without evidence. Record platforms actually tested in
   [`docs/progress.md`](docs/progress.md). "Compiles cleanly" is not
   equivalent to "works".
3. **No OBS code copies.** OBS Studio is a behavioral reference. Its
   GPL-licensed source must not be copied, translated or adapted into Open
   Record while the project is under a Source Available license.
4. **No secrets in Git.** Keys, tokens, credentials, personal recordings and
   local configuration stay out of the repository. See `.gitignore`.
5. **No destructive history rewriting.** No `git push --force` on `main` or on
   shared branches. Ask before amending published commits.

## Development workflow

### 1. Pick or file an issue

- Open Record uses [TASK.md](TASK.md) as the master checklist. Each top-level
  section corresponds to a milestone and each bullet is a task.
- Before starting work, open a tracking issue referencing the relevant TASK.md
  section and describing the subtask you intend to implement.
- If a TASK.md item is too large to deliver as one coherent commit series,
  propose a split in the issue and update TASK.md in a dedicated commit.

### 2. Work on a short-lived feature branch

Branch from `main`:

```sh
git checkout -b <type>/<scope>-<short-description>
```

Suggested branch names mirror Conventional Commit scopes, e.g.
`feat/audio-mixer-strips`, `fix/capture-dxgi-reconnect`,
`docs/adr-encoder-abstraction`.

### 3. Design, implement, test

For every task:

1. **Design.** If the change is non-trivial, write or update an ADR in
   [`docs/adr`](docs/adr/) before the code.
2. **Implement.** Follow the hexagonal architecture: domain crates do not
   import platform or UI crates. Adapters live under `crates/capture`,
   `crates/audio`, `crates/platform`, etc.
3. **Test.** Add unit tests, contract tests for adapters, integration tests
   for application services, and media golden tests where applicable.
4. **Document.** Update rustdoc, developer docs and user docs as required.
5. **Record evidence.** Append a block to [`docs/progress.md`](docs/progress.md)
   using the template at the bottom of [TASK.md](TASK.md).

### 4. Pre-commit checks

Run at least:

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p xtask -- check-architecture
cargo deny check
```

Performance-sensitive changes must include a Criterion benchmark and raw
results recorded under `docs/benchmarks.md`.

### 5. Conventional Commits

Commits follow the [Conventional Commits](https://www.conventionalcommits.org/)
specification with a scope that matches a crate or domain area:

```text
<type>(<scope>): <short imperative summary>

<optional body: why, trade-offs, platform coverage>

<optional footer: refs, breaking changes>
```

Common scopes: `audio`, `capture`, `compositor`, `encoding`, `muxing`,
`streaming`, `recovery`, `storage`, `ui`, `platform`, `plugins`, `telemetry`,
`domain`, `application`, `media-core`, `docs`, `ci`, `build`, `test`.

Examples:

- `feat(audio): add stereo routing matrix`
- `fix(capture): reconnect DXGI duplication after device loss`
- `docs(adr): decide encoder abstraction (ADR-0005)`

Keep commits atomic. A commit that moves files is separate from a commit
that changes their content. A commit must leave `main`-equivalents
buildable.

### 6. Pull request

- Target `main`.
- Reference the TASK.md section and the tracking issue.
- Fill out the PR template, including the completion-evidence block.
- Request review.
- Do not merge your own PR unless the owner explicitly allows it. Required
  checks must be green. Branch protection on `main` is enforced where
  permissions allow.

### 7. After merge

- Delete the feature branch.
- If the work completed a TASK.md checkbox, check it in a follow-up commit
  on `main` referencing the merge SHA.
- Update [`docs/progress.md`](docs/progress.md) with the final commit SHA
  and platform coverage.

## Releases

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
publishes `v<version>` with the changelog section as its notes. A `0.x`
version is a pre-release. Do not call a release alpha, beta or stable
before its gate in
[`docs/progress/release-review.md`](docs/progress/release-review.md#release-gates-and-the-shortest-path-to-each)
passes.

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
files are code-signed once the repository holds a certificate (ADR-0325);
the release notes say whether they are.

To check the build and the archives without publishing, run the workflow
by hand (Actions > release > Run workflow); the files are kept as the
run's artifacts. Either way the Windows installer is installed, upgraded
from an older one, rolled back and uninstalled on the runner, and each
platform gets a bill of materials (ADR-0325).

Nothing is code-signed today. To sign the Windows files, add the
repository secrets `WINDOWS_CERTIFICATE` (the `.pfx` file in base64) and
`WINDOWS_CERTIFICATE_PASSWORD`; the notes then say so once the signatures
verify.

## Architectural guidance

- **Hexagonal / ports and adapters.** `crates/domain` and `crates/application`
  know nothing about GPUI, FFmpeg, WGPU, platform APIs or network. Adapters
  implement traits declared by `application`. The composition root lives in
  `apps/desktop`. These rules are enforced by
  `cargo run -p xtask -- check-architecture` in CI: adapters never depend
  on each other, only `openrecord-ui` may use GPUI, the inner layers use an
  allow-list of third-party crates, and every new workspace crate must be
  classified in `xtask/src/architecture.rs`.
- **Trait-based polymorphism.** Prefer small, focused traits over large ones.
  Keep public APIs minimal; make internal types `pub(crate)`.
- **Error handling.** Use typed errors (`thiserror`) for library crates, and
  user-facing error contexts (`anyhow`) only in the composition root.
- **Concurrency.** No blocking I/O on real-time threads (audio callbacks,
  frame producers, encoder threads). Communicate through bounded channels.
  Prefer explicit cancellation tokens.
- **Observability.** Use `tracing` with structured fields. Redact credentials
  in logs. Opt-in telemetry only.

## Platform coverage

A change is not "cross-platform" because it compiles on three OSes. Every
platform-sensitive change must be executed on at least one supported OS for
each platform family it claims to support. Record the OS version, hardware,
driver and reproduction steps in `docs/progress.md`. Unavailable platforms
are explicit blockers, not silent assumptions.

## License and attribution of contributions

By submitting a contribution you agree that:

1. You have the right to license your contribution under the Open Record
   license in effect at the time of merge.
2. Your contribution may be re-licensed under the final approved Open Record
   license, including variants adopted after the current draft.
3. You preserve third-party copyright notices and licenses, and declare any
   third-party code you include in your contribution.

A formal CLA or DCO may be introduced before the first alpha release.

## Questions

Open a discussion on GitHub if you are unsure before opening a PR. Short
threads are cheaper than large rejected changes.
