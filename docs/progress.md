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
- Commit / PR: see the initial commit series on `main`.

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
