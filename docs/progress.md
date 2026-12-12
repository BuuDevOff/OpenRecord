# Open Record — progress log

This file records **actual** completion evidence per task. Nothing is
marked complete here without a real commit, actual test output and an
honest statement of platform coverage and limitations.

Fabricated results — "tests passed on all platforms" without running on
all platforms, "benchmarks hit 1080p60" without measurements, "feature
works" without a demo recording — are not accepted. Record blockers
instead.

Use the template from the bottom of `TASK.md` for each entry.

## Legend

- ✅ — acceptance criteria met, evidence recorded, commit merged.
- 🟡 — partial: some platforms/criteria met, others blocked.
- ❌ — blocked or not started.

## Current status

**Pre-alpha scaffolding.** No runtime behavior yet.

## Entries

### 2026-12-12 — Repository bootstrap and workspace skeleton

- Task / milestone: `TASK.md` §0 (execution contract), §1 (repository and
  governance), §2 (partial: workspace layout and initial ADRs).
- Implementation:
  - Initialized git repository on `main` with `.gitignore`.
  - Added `README.md`, `TASK.md` (renamed from `task.md`), `LICENSE`
    (Source Available draft, awaiting owner approval), `CONTRIBUTING.md`,
    `CODE_OF_CONDUCT.md`, `SECURITY.md`, `NOTICE`, `AUTHORS`,
    `CHANGELOG.md`.
  - Created Cargo workspace with 15 crates and 1 binary application:
    `apps/desktop`, `crates/{domain, application, media-core, capture,
    compositor, audio, encoding, muxing, streaming, recovery, storage,
    plugins, platform, ui, telemetry}` and a workspace-level `tests`
    crate.
  - Declared ports (capture, compositor, audio, encoding, muxing,
    streaming, recovery, storage, platform, plugins) in
    `openrecord-application` and empty service placeholders.
  - Added ADR-0001 (GPUI), ADR-0002 (hexagonal architecture),
    ADR-0003 (Cargo workspace layout).
  - Added `.github` templates for issues and pull requests, plus a
    scaffold CI workflow.
- Tests and actual results:
  - A domain-level smoke test (`tests/tests/smoke.rs`) validates that
    canvas value objects construct and compare correctly.
  - Workspace-wide `cargo check --workspace` status to be recorded in
    the commit creating this entry.
- Platforms verified / not verified:
  - Verified: Windows 11 Pro 10.0.26300 (`cargo check` only).
  - Not verified: Linux, macOS. The skeleton compiles-time gates
    (`cfg(target_os = "...")`) on `crates/capture` and `crates/platform`
    are present but their modules are empty.
- Benchmark evidence: not applicable at scaffolding stage.
- Known limitations / blockers:
  - No GPUI integration yet (ADR-0004 pending).
  - No capture, audio, encoder, mux, streaming or recovery implementation.
  - LICENSE is a DRAFT and requires owner + legal approval before it is
    considered in force. Section 3.5 (commercial use of recordings) and
    section 8.1 (governing law) are open questions for the owner.
  - No CI runs executed yet; the workflow file is a scaffold.
  - The repository uses the default SHA-1 object format.
- Commit / PR: see the initial seven-commit scaffolding series on `main`
  at <https://github.com/BuuDevOff/OpenRecord/commits/main>.

## Checkpoint for the next session

Pick up here. `cargo check --workspace`, `cargo fmt --all --check`,
`cargo clippy --workspace --all-targets -- -D warnings` and
`cargo test --workspace` pass on Windows. Nothing is verified on Linux
or macOS yet.

### Decision items awaiting the owner

Blocking final `LICENSE`:

- License section 3.5 — commercial use of recordings: permitted or
  restricted?
- License section 8.1 — governing law and jurisdiction.
- Whether to require a CLA/DCO before the first alpha release
  (CONTRIBUTING.md defers to a later decision).
- Whether to add a time-delayed OSS conversion clause (BSL-style) or a
  non-compete clause.
- Trademark policy for the name "Open Record" and its logo.

### Immediate next tasks (in dependency order)

Follow TASK.md section 2 ("Research and architecture") first; do not
start section 3 or later until these ADRs land.

1. **ADR-0004 — GPUI version pin.** Audit the Zed/GPUI repository,
   choose a revision, record licensing obligations in `NOTICE`, add
   `gpui = { git = "…", rev = "…" }` to `crates/ui/Cargo.toml` and open
   a minimal window in `apps/desktop`. Acceptance: `cargo run -p
   openrecord-desktop` opens an empty native window on Windows.
2. **ADR-0005 — Encoder abstraction.** Define the encoder trait in
   `crates/encoding` with hardware/software negotiation, bitrate control
   modes and keyframe policy. No concrete backend yet.
3. **ADR-0006 — Capture abstraction.** Define the capture producer
   trait, frame ownership model (GPU texture handle + CPU fallback),
   bounded queue, device-loss contract. No concrete backend yet.
4. **Enforce hexagonal boundaries in CI.** Add a small `xtask` or
   `cargo-deny` rule that fails CI if `openrecord-domain` or
   `openrecord-application` ever gain a dependency on any adapter crate.
5. **Run CI once on GitHub Actions.** Verify the three OS matrix and
   `cargo-deny` succeed before scheduling any implementation work; pin
   `dtolnay/rust-toolchain` and `actions/{checkout,cache}` to reviewed
   SHAs in the same PR.

### Known blockers to resume safely

- Many TASK.md features require signing credentials, authorized provider
  accounts, GPU/audio hardware and platform-licensed codec SDKs that are
  not available in this execution environment. Flag each one as a
  release blocker in its own `docs/progress.md` entry when it becomes
  relevant.

---

## How to add an entry

1. Copy the template below.
2. Fill it in with real results — commits, test logs, `uname -a`, hardware.
3. Commit with a `docs(progress): ...` message.

```text
### YYYY-MM-DD — <short title>

- Task / milestone:
- Implementation:
- Tests and actual results:
- Platforms verified / not verified:
- Benchmark evidence (if applicable):
- Known limitations / blockers:
- Commit / PR:
```
