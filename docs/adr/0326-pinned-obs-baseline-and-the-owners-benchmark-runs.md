# ADR-0326: A pinned OBS baseline, and the owner's benchmark runs in one command each

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 15; ADR-0015 (resource monitor),
  ADR-0221 (the harness), ADR-0281 (the scenarios and the OBS protocol).
- **Code:** `tests/examples/bench/` (`watch.rs`, `results.rs`,
  `quality_matrix.rs`, `record.rs`), `tests/src/planes.rs`,
  `SystemResourceMonitor::for_process` in `crates/platform/src/resources/`,
  `tools/bench/`, `docs/benchmarks/budgets.json`.
- **Supersedes / superseded by:** none; extends ADR-0221 and ADR-0281, and
  replaces two points of the latter: the OBS version, and `typeperf`.

## Context

What is left of the benchmarks needs a machine with nothing else to do,
its hardware GPU, a window on screen and OBS Studio: only the owner has
them. ADR-0281 described those runs, but left the owner to set up OBS by
hand for nine scenarios, to run `typeperf` with counter names that a
French Windows does not know, to add up per-process GPU columns in a
spreadsheet, and to copy counts out of two logs. The app's own log did
not hold the counts it was to give: a program pipeline logged only
whether it was healthy. The OBS version was "the latest on the day", so
no baseline was specified.

## Decision

1. **The reference is OBS Studio 33.0.3** (published 2026-11-22), the
   Windows x64 archive with SHA-256
   `18a68c32…1c107` (in full in `tools/bench/owner-run.ps1`), unpacked beside
   the results in OBS's portable mode, so an installed OBS and its
   settings are never touched. Moving to another version is a decision
   that makes every comparison again.
2. **Its settings are files.** `tools/bench/obs-profile` holds the
   profile of the protocol (canvas, 60 fps, BT.709, NVENC H.264 P4, low
   latency, CBR, 2 s keyframes, no B-frames, look-ahead off, spatial AQ on,
   fragmented MP4), filled in per scenario by the script. A test keeps them
   equal to the settings of Open Record's own NVENC runs.
3. **`bench watch` samples both applications from outside** with the
   harness's own sampler: `SystemResourceMonitor::for_process` reads
   another process by its number, with the counters the app's Performance
   panel uses, by their English names on any Windows. It opens the process
   with the right to read its counters and nothing else. The one figure
   that differs is video memory: DXGI tells a process only its own, so
   another's comes from Windows' `GPU Process Memory` counter. Each sample
   now also keeps the busiest engine of each type (3D, copy, video encode,
   video decode).
4. **`bench attach-log` reads what each application counted** in its own
   log. For that, a program pipeline that stops logs its frames and
   latencies on one line, and a stream that ends logs one line per
   destination, by number. Only counts are kept in the results, never a
   line of a log.
5. **`bench report` puts the runs side by side** and names what must be
   redone before a sentence is written: a run on a busy machine, fewer
   than three runs, one application alone.
6. **NVENC and hardware preview scenarios are in the harness**, behind
   `--hardware`. Without it they are refused, so no session or CI job
   starts one by accident.
7. **`bench quality-matrix` compares encoders at equal bitrates**: a clip
   encoded offline, every frame, by rav1e, NVENC and x264 (as OBS sets it),
   decoded, and scored with PSNR, SSIM and VMAF, beside the bitrate each
   one reached and a crop of the same frame for the eye. x264 and VMAF
   come from the installed ffmpeg, run as a program: nothing is linked or
   shipped.
8. **Budgets are a file, and `bench check` applies them.** Those that
   follow from the frame rate or from what a correct run is are set now.
   Those that depend on this hardware are written as a multiple (1.2) of
   the owner's first idle run and compare nothing until it exists.
9. **`tools/bench/owner-run.ps1` is the only thing to remember**: one
   step, one command. It downloads and installs nothing.

## Options considered

- **`typeperf`, as ADR-0281 said.** Its counter names are translated by
  Windows; its GPU columns are one per process and engine, frozen when it
  starts, so an engine first used later is missed. Rejected.
- **Driving OBS and the app automatically** (OBS has a WebSocket server,
  the app has none). It would measure without a person, but needs a
  remote control in the app, which no feature asks for. Rejected.
- **The installed OBS.** The owner's machine has 32.2.2, with a profile and
  plugins of its own. Rejected: not a fresh profile, not the latest.
- **Linking libvmaf or writing VMAF again.** ADR-0221 rejected both; an
  installed ffmpeg already has it.

## Consequences

- One run is a minute of the owner's attention and five and a half of a
  machine left alone. One scenario in both applications, three runs each,
  is about 40 minutes; all nine are about six hours, in any number of
  sittings.
- The key names of the OBS profile were checked against the program files
  of the installed 32.2.2, not by opening 33.0.3: the first run checks
  that Settings > Output shows them.
- No hardware scenario, no OBS run and no part of the script that starts
  an application has run yet.
- The app's log has two more lines: one per pipeline, one per
  destination.
