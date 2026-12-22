# ADR-0040: Headless UI tests on GPUI's test platform

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-13
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 11.3b.1 and 11.10a; ADR-0001 (GPUI), ADR-0002
  (hexagonal architecture, `xtask check-architecture`), ADR-0004 (GPUI
  0.3.0 pin).
- **Supersedes / superseded by:** none

## Context

The views of `openrecord-ui` were tested through their pure models only
(geometry, key maps, state machines). How a view behaves once it is in a
window (which views a frame renders, how often a window redraws, what a
render allocates, how long a frame takes) could only be seen by running
the app, and the owner does not allow automated sessions to open app
windows. The design-system work of section 11 also has to be measured:
the owner wants no needless re-render and no per-frame heap allocation,
and every later change needs a "before" figure to be judged against.

GPUI ships a test platform behind its `test-support` feature:
`TestAppContext` and `VisualTestContext` open windows that are drawn into
memory, run every task on the test thread with a fake clock, take
simulated mouse and keyboard input, and lay text out with a no-op text
system (`NoopTextSystem`, a fixed advance of 0.6 em per character). No
window reaches the screen. The feature is off in the app build, and
turning it on pulls in crates GPUI uses for its own tests.

## Decision

**GPUI's test platform, as a dev-dependency only.** `openrecord-ui` and
`openrecord-tests` declare `gpui = { version = "0.3.0",
default-features = false, features = ["test-support"] }` under
`[dev-dependencies]`. Normal dependencies are unchanged, so the
architecture check, which exempts dev-dependencies because they never
reach a shipped binary, still holds GPUI to the UI layer. Tests use
`TestAppContext` and `VisualTestContext` only, never GPUI's visual test
platform (`src/platform/visual_test.rs`), which renders through the real
platform.

**A render probe behind a feature.** `openrecord-ui` gains the feature
`render-probe`, off by default. Each main view (`Shell`,
`ProductionView`, `ScenesRail`, `PreviewStage`, `SettingsView`,
`RecoveryView`) calls `probe::enter` on the first line of its `render`.
With the feature, that counts the render in a process-wide atomic and,
once a test installs an allocation meter, adds the allocations the render
function made to the view's totals; tests read snapshots and take
differences. Without the feature `enter` returns an empty value and
compiles away. The feature is turned on by `openrecord-tests`, and by
`openrecord-ui` for its own integration tests through a dev-dependency
on itself (`openrecord-ui = { path = ".", features = ["render-probe"]
}`), which Cargo accepts and which applies to test builds only.

**Allocation counting in the test binary.** `tests/tests/ui_render_cost.rs`
installs a counting `#[global_allocator]` that forwards to the system
allocator and counts per thread, as `crates/audio/tests/no_alloc.rs` and
`tests/tests/wasapi_loopback_live.rs` already do. The UI crate keeps
`#![forbid(unsafe_code)]`.

## Options considered

### Option A — GPUI `test-support` as a dev-dependency (chosen)

- Pros: real views, real layout and real input dispatch, deterministic
  (one thread, fake clock); no window on screen; dev-only.
- Cons: about twenty more crates compiled for tests; text is laid out by
  a no-op text system and no asset source is set (`TestAppContext` uses
  `()`), so frame times cover layout and the element tree, not glyph
  shaping, rasterisation, image decoding or the GPU.
- License: every crate added is MIT, Apache-2.0 or both (list below).

### Option B — pure-model tests only

- Pros: no new crate.
- Cons: render counts, redraw causes, allocations per render and frame
  times cannot be measured; regressions in them go unseen.

### Option C — our own fake GPUI platform

- Pros: no third-party test crates.
- Cons: reimplements what GPUI already ships and maintains; would drift
  from GPUI's real window and dispatch code.

### Option D — run the app and watch it

- Rejected: the owner forbids opening app windows from automated
  sessions, and it measures nothing repeatable.

## Consequences

- `cargo test -p openrecord-ui --test headless_smoke` draws the shell
  over `UiServices::in_memory()` in a test window and checks what each
  frame renders. `cargo test -p openrecord-tests --test ui_render_cost
  -- --nocapture` prints the baseline recorded in `docs/benchmarks.md`
  ("UI rendering").
- In a `cargo test --workspace` build, Cargo unifies features across the
  crates it builds, so the probe and GPUI's test support are compiled
  into every test build of the workspace, the desktop binary built for
  tests included. A plain build of `openrecord-desktop` has neither;
  `cargo clippy -p openrecord-desktop -- -D warnings` checks that build.
- `test-support` also lists GPUI's `wayland` and `x11` features, which
  the app build already has through GPUI's default features
  (`cargo tree -p openrecord-desktop -e normal,build -f "{p} {f}"` shows
  `gpui v0.3.0 default,font-kit,wayland,windows-manifest,x11` and
  `openrecord-ui` with no feature). The harness is verified on Windows
  only; Linux and macOS CI will show whether the test platform builds
  there.
- Render counts in test windows are an upper bound of a real window's:
  the test platform draws at the end of every update that dirtied the
  window, where a real window draws at most once per display frame, so
  updates that land in the same display frame are counted separately
  here.
- Numbers come from debug builds (the `dev` profile, opt-level 0 for our
  crates and GPUI). They compare changes with each other, not with a
  release build.

## Compliance and license notes

Crates compiled into test builds by this decision, with the licence
their manifest declares: `proptest` 1.12.0, `proptest-macro` 0.6.0,
`rand` 0.10.5, `rand_core` 0.10.1, `chacha20` 0.10.2, `rand_xorshift`
0.5.0, `unarray` 0.1.4, `futures-concurrency` 7.7.1, `fixedbitset`
0.5.9, `crossbeam-queue` 0.3.14 (MIT OR Apache-2.0); `rusty-fork` 0.3.1,
`wait-timeout` 0.2.1, `quick-error` 1.2.3, `fnv` 1.0.7, `atomic` 0.5.3,
`pollster` 0.2.5 (MIT/Apache-2.0); `postage` 0.5.0 and `convert_case`
0.11.0 (MIT).

`Cargo.lock` also gains entries that are never compiled: GPUI's
`test-support` forwards to its optional benchmark crate through a weak
feature (`bench_metrics?/test-support`), which puts that crate's tree in
the lock file without enabling it. None of these crates appears in
`cargo tree --workspace --target all -e normal,build,dev`: `alloca`,
`anes`, `anstyle`, `borsh`, `borsh-derive`, `c-enum`, `cast`,
`ciborium`, `ciborium-io`, `ciborium-ll`, `clap`, `clap_builder`,
`clap_lex`, `criterion`, `criterion-plot`, `gpui_bench_metrics`,
`itertools` 0.13.0, `oorandom`, `page_size`, `perf-event-data`,
`perf-event-open-sys2`, `perf-event2`, `plotters`, `plotters-backend`,
`plotters-svg` and `tinytemplate`, all MIT, Apache-2.0 or both.

`cargo deny check` passes with `deny.toml` unchanged (advisories,
bans, licenses and sources ok). No existing crate changed version. None
of these crates ships in the app.

## References

- GPUI 0.3.0 `src/app/test_context.rs` (`TestAppContext`,
  `VisualTestContext`) and `src/platform/test/` (the test platform).
- Cargo reference, "Feature resolver version 2" (dev-dependency feature
  unification).
