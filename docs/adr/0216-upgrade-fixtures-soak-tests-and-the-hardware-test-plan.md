# ADR-0216: Upgrade fixtures, soak and leak tests, and the hardware test plan

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 14, "Add GPU/audio hardware test plan;
  distinguish mocked CI tests from real hardware tests" and "Add
  long-duration soak tests, resource leak tests, multi-output failure
  isolation, recovery fault injection and upgrade/migration tests";
  ADR-0013 and ADR-0073 (recovery journal), ADR-0014 (settings files),
  ADR-0015 (resource monitoring), ADR-0063 and ADR-0159 (settings
  archive), ADR-0072 (going live while recording).
- **Code:** `crates/storage/tests/upgrade.rs` and
  `crates/storage/tests/fixtures/upgrade/` (with its `README.md`),
  `crates/recovery/tests/upgrade.rs` and
  `crates/recovery/tests/fixtures/upgrade/`,
  `crates/streaming/tests/soak.rs`, `Behavior::discard_media` in
  `crates/streaming/tests/support/fake_rtmp.rs`,
  `SystemResourceMonitor::open_handles` in
  `crates/platform/src/resources/`, and
  `docs/testing/hardware-test-plan.md`.
- **Supersedes / superseded by:** none.

## Context

Every settings file is versioned and each reader migrates older
versions, but the tests of those migrations were written next to the
code, from literals edited with each change, or from today's file with
fields removed. Nothing showed that a file written by an older build,
with all that build put in it, still loads. Two parallel branches had
even written four different files under preferences version 3.

The outputs had fault and isolation tests (`recovery/tests/faults.rs`,
`streaming/tests/fanout.rs`, `streaming/tests/live_pipeline.rs`), but no
run long enough to show that memory and handles stay bounded, and no
test that starting and stopping again and again leaves nothing behind.
The resource monitor read memory but not handles.

Which tests need what (a GPU, an audio device, a desktop session, FFmpeg)
was written only in each test's documentation.

## Decision

**Upgrade fixtures written by the code of their version.** For each
format version of the preferences, audio routing, routing and effect
presets, scene collections, destinations, workspace files and the
recovery journal, the tree of the commit that introduced the version is
taken with `git archive` (never a checkout), a test is added to that
tree's own test module for the run, and its encoder writes the fixture
from that commit's own rich test data (or from its documented example
with the defaults changed). Where the encoder changed again before the
next version (routing version 3 gained its effect presets after its
first commit), the last commit of the version writes a second fixture.
Preferences versions 4 to 6 were written by the merge commits that
joined four branches' version 3, and their fixtures come from those
merges. The fixtures are committed and never edited; the fixtures'
`README.md` names the commit of each one.

The tests open each fixture through the adapter the app uses, in a
temporary folder (a file that does not read is moved aside, so a fixture
is never opened in place), require it to read as more than the defaults,
write it back with today's code and require every value of the old file
at the same place in the new one, in today's version. A settings archive
holding the oldest files imports, and each file then loads. Old
recovery journals read as written, their checksums match the recording,
and the scanner repairs the cut recording they describe. A guard asks
for a fixture of every version older than the one today's code writes,
so raising a version without adding the last one's fixture fails.

**Soak and leak tests over fakes, measured by the resource monitor.**
The program pipeline over fake capture and a fake encoder records and
streams to loopback servers that count media instead of keeping it, so
the test process grows only by what the app's code holds. The process
memory comes from the resource monitor, and a new
`SystemResourceMonitor::open_handles` gives the handles (Windows,
`GetProcessHandleCount`) or file descriptors (Linux `/proc/self/fd`,
macOS `/dev/fd`). It is an inherent method, not a field of
`ResourceSnapshot`, which the UI shows and which stays as it is.

Bounds: after a warm-up, no reading may exceed the highest warm-up
reading by more than 32 MiB of memory, or by 12 handles in the steady
run and 4 over all the cycles of the leak run, so that one handle lost
per cycle fails within the 12 cycles CI runs. Each leak cycle streams to
a new server: a fake server keeps a few kilobytes of each session. A reading the system
does not give is printed and its bound skipped, never passed. CI runs a
15 second steady run and 12 start and stop cycles; ignored variants run
`OPENRECORD_SOAK_MINUTES` minutes (30) and `OPENRECORD_SOAK_CYCLES`
cycles (500). No assertion depends on timing.

**One test plan.** `docs/testing/hardware-test-plan.md` sorts every test
by what it needs: fakes on every system, Direct3D 11 on WARP, Windows
components, FFmpeg, GPU vendors, audio devices, displays and cameras,
long runs, Linux and macOS, other outside resources, with the command of
each.

## Consequences

- A format change now adds a fixture file; old fixtures are never
  regenerated, so a reader that stops accepting an old file fails here.
- Making fixtures needs the old commit to build offline with the
  toolchain of `rust-toolchain.toml`; the commits used here did.
- The soak bounds are slack enough for allocator pools and threads that
  end a little later than the test looks; a leak smaller than 32 MiB over
  the CI run is found only by the long variants.
- The fake RTMP server now releases the threads of ended connections,
  which each held a handle until the server stopped.

## What was checked, and what was not

- On Windows 11: the upgrade tests (storage and recovery), the short
  soak and leak tests, a 5 minute steady run (9000 frames to a recording
  and two destinations; memory 12.3 MB once warm, at most 0.6 MB more;
  handles 204, at most one more) and the 500 cycle run (memory at most
  0.8 MB above the warm reading with no trend, handles at most one
  more). Before each cycle got a new server, the same 500 cycles grew by
  7.6 MB, the sessions the one server kept; the first runs also showed
  the server holding one thread handle per ended connection, now
  released. The 30 minute steady run was not done.
- Linux and macOS: the handle count and the soak tests compile for them
  but were run on Windows only; CI runs them there.
- The settings archive fixture was assembled from the version 1 files,
  not exported by an old build: every build that writes archives writes
  today's versions of the files it holds.
- Upload settings, the OAuth provider file and the pending settings
  request have only had version 1 and have no fixture here.
