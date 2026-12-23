# ADR-0347: The ci workflow runs lints and groups of tests side by side

- **Status:** Proposed
- **Date:** 2026-12-23
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 1.7 and section 14; ADR-0035 (the release
  workflow waits for `ci`), ADR-0325 (the lock file in CI and the test
  runner), ADR-0040 (features of a workspace test build).
- **Code:** `.github/workflows/ci.yml`, `tools/ci/groups.py`,
  `tools/ci/linux-deps.sh`, `tools/github/protect-main.sh`.
- **Tests:** `tools/ci/test_groups.py`.
- **Supersedes / superseded by:** amends decision 3 of ADR-0325: `cargo
  clippy --locked` and `cargo test --locked` keep the lock file binding in
  place of `cargo check --locked`.

## Context

One job per system ran the format check, `cargo check`, clippy, the build
of every test and every test, in that order. The last two complete Windows
jobs, both red, took 37 and 48 minutes:

| Step | Run 51210416432: Linux | macOS | Windows | Run 51219338623: Windows |
| --- | --- | --- | --- | --- |
| Checkout, toolchain, packages, format | 0:52 | 0:24 | 0:29 | under 1 min |
| `cargo check` | 2:18 | 4:04 | 3:49 | 5:11 |
| `cargo clippy` | 0:39 | 1:20 | 0:55 | 1:12 |
| Build of the tests | 6:55 | 9:40 | 12:56 | about 16 min |
| Run of the tests | 17:04 | 24:28 | 19:11 | 24:44 |
| Save of the cache | 1:46 | 1:14 | never | never |

- About 290 test programs run one after the other. Of the 1 151 s they
  took on Windows in the first run, `openrecord-audio` had 253,
  `openrecord-tests` 184, `openrecord-encoding` 142, `openrecord-storage`
  126, `openrecord-desktop` 117, `openrecord-streaming` 88,
  `openrecord-ui` 70 and `openrecord-application` 48. The other crates
  share the last two minutes.
- The logs say when a crate starts to compile, not how long it takes, so
  they give no build time per crate. On Windows the last crate to start
  that is not a tool did so after 320 s of 777: more than half of the
  build is our largest crates and the linking of the test programs, with
  full debug information.
- The cache did not help. It was saved only by a job that passed, which no
  Windows job had done. Its key held every `Cargo.toml`, 38 commits in three
  days changed one, and nothing else was accepted in its place. It
  held our own crates and their test programs with debug information:
  2.3 GiB compressed for macOS alone, where GitHub keeps 10 GB for the
  whole repository.
- A clippy error stopped the job before any test: in run 51219338623,
  Linux and macOS answered nothing about the tests.

## Decision

1. **Lints and tests are separate jobs**, on each system. The lint job
   keeps its name, `cargo check / fmt / clippy (<system>)`. `cargo check`
   is gone from it, since clippy compiles the same targets and reports the
   same errors. Its steps no longer stop at the first one that fails, and
   cargo refuses the warnings itself (`CARGO_BUILD_WARNINGS=deny` with
   `--keep-going`): `-D warnings` stopped at the first crate with one and
   said nothing of the crates that use it. This also refuses the warnings
   of cargo itself, such as a dependency that a crate does not use.
2. **The tests run in four groups of crates per system**, `interface`,
   `sound`, `media` and `pipeline`, listed in `tools/ci/groups.py`. That
   script gives cargo the packages of a group and refuses to, for every
   group, while a crate of the workspace is in no group, in two, or gone.
   Its tests also hold the workflow to the same groups on every system.
   The Linux jobs all have FFmpeg and require it, as before.
3. **No debug information and no incremental files in this workflow**, and
   the toolchain's own `rust-lld` links the Windows test programs. These
   are variables of the workflow: the profiles of `Cargo.toml` and the
   release build do not change.
4. **The cache holds the built crates.io crates only**, one entry per job,
   keyed on `Cargo.lock`, the toolchain, the workflow and the groups. It
   is saved by runs on `main`, which every branch can read, and saved even
   when a test failed. From the size of these crates in a local build
   (1.4 to 2.0 GB per group before compression), the fifteen entries should
   take about 5 GB; each save prints the size. Downloaded crates are not
   kept: fetching them again takes seconds.
5. **`ci (every job)` is one check for branch protection.** It passes only
   when every other job of the workflow did.
6. **`cargo test` stays the runner.** ADR-0325 looks at cargo-nextest again
   when running the tests takes more than 15 minutes on a runner, which it
   did. Added up from the slower of the two Windows runs, the longest
   group takes about 7 minutes, so the reasons it gave still hold.

## Options considered

- **One group made of "all the others"** (`--workspace --exclude`). A new
  crate would be tested without a list to keep, but in a group chosen by
  nobody, and nothing would say that a group names a crate that is gone.
- **A matrix computed by a first job.** The list would be in one place, at
  the price of a job everything waits for. A test on the workflow's text
  proves the same.
- **An action that prunes the cache** (`Swatinem/rust-cache`). Cargo puts
  each crate in a folder of its own name, so removing ours is one line.
- **More groups.** An account on the free plan runs 20 jobs at once and 5
  on macOS. One run now has 15 jobs and one that waits for them, five of
  them on macOS.
- **A higher optimization level for our own crates.** It would shorten the
  long audio and encoder tests and lengthen the build. Not measured.

## Consequences

- Measured on the runners, from the start of the first job to the end of
  the last: 17 min 10 s for the first run (51231926803, no cache) and
  11 min 17 s for the next one (51234220460, cached dependencies in the
  test jobs, none yet in the lint jobs). The longest Windows job took 17
  and 11 minutes. Each system ran every test program that run
  51223784832 had run in one job. The twelve caches of the test jobs take
  3.3 GiB.
- On Linux five crates are built again at each run: `fontconfig`'s build
  script watches the folder of the system libraries, which installing the
  packages has just changed.
- One run takes more machine time in total, since the groups share
  dependencies that each of them builds until the cache holds them. Two
  runs at the same time wait for each other's macOS jobs.
- A group is built with the features its own crates ask for, where a build
  of the workspace gives each crate the features any other one asks for.
  A crate that forgot to ask for a feature now fails in CI. Our own crates
  get the same features either way: `render-probe` of `openrecord-ui` is
  the only one a test depends on, and that crate asks for it itself.
- The first run after a change of `Cargo.lock`, `ci.yml` or `groups.py`
  builds every dependency again.
- A panic still says its file and line; a backtrace in a CI log no longer
  does.
- When a group grows much longer than the others, move a crate in
  `tools/ci/groups.py`. The build and the run of the tests are now two
  steps, so the page of a run shows both times.
