# ADR-0015: Resource monitoring with the operating system's own counters

- **Status:** accepted (2026-12-12, on merge into `main`; see
  "`unsafe`" and "Sampling cost" for the two decisions taken then)
- **Date:** 2026-12-12
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 13 ("Instrument process CPU, RAM, GPU engine
  utilization, VRAM, …"). Implements the port
  `crates/application/src/ports/resources.rs` in the platform adapter
  layer of [ADR-0002](0002-hexagonal-architecture.md). Follows the
  `unsafe` policy of [ADR-0008](0008-windows-display-capture.md).
- **Supersedes / superseded by:** none

## Context

The `ResourceMonitor` port defines one `ResourceSnapshot` with eight
optional fields:

- process and system CPU, "since the previous sample, as a percentage
  of all logical cores";
- process private committed memory;
- system memory used and installed;
- process and system GPU busy, defined as the busiest GPU engine;
- process dedicated video memory.

The port says nothing may be estimated: a field the adapter did not
measure is `None`. Until now only an in-memory fixture implemented it.

Constraints:

- **No change to the port.** `ResourceSnapshot` is `Copy` and built
  with struct literals elsewhere, so a new field would break other code.
- **No new crates in `Cargo.lock`.** No SDK or binary downloads.
- **Cost.** About one sample per second, without disturbing capture
  and encoding.
- **Verification.** Only Windows can be verified here: Windows 11 Pro
  10.0.26300 with an fr-FR display language, 16 logical processors,
  64 GiB RAM, an NVIDIA RTX 3090 Ti, an AMD Radeon iGPU and a Parsec
  virtual display adapter. Only the `x86_64-pc-windows-msvc` Rust
  target is installed. Adding another one would be a download.

## Decision

We implement the port as `openrecord_platform::SystemResourceMonitor`
in `crates/platform/src/resources/`. Each field comes from the
operating system's own counters:

| Field | Windows | Linux | macOS |
|---|---|---|---|
| process CPU | `GetProcessTimes` Δ ÷ (elapsed × `GetActiveProcessorCount(ALL_PROCESSOR_GROUPS)`) | Δ(`utime+stime`) of `/proc/self/stat` ÷ Δtotal of `/proc/stat` | `getrusage` Δ ÷ (elapsed × `hw.logicalcpu`) |
| system CPU | `GetSystemTimes`: (Δkernel + Δuser − Δidle) ÷ (Δkernel + Δuser) | (Δtotal − Δ(idle+iowait)) ÷ Δtotal | `host_statistics(HOST_CPU_LOAD_INFO)` ticks, wrapping `u32` deltas |
| process memory | `PROCESS_MEMORY_COUNTERS_EX.PrivateUsage` (commit charge) | `RssAnon + VmSwap` | `task_vm_info.phys_footprint` |
| system memory used | `ullTotalPhys − ullAvailPhys` | `MemTotal − MemAvailable` | (internal − purgeable + wired + compressor pages) × page size |
| system memory total | `GetPhysicallyInstalledSystemMemory` (installed) | `MemTotal` (usable, not installed) | `hw.memsize` |
| GPU busy % | PDH `\GPU Engine(*)\Utilization Percentage` | `None` | `None` |
| process VRAM | DXGI `QueryVideoMemoryInfo` LOCAL `CurrentUsage` | `None` | `None` |

On other operating systems every field is `None`.

### CPU normalization

**Windows process CPU** divides by elapsed wall-clock time ×
active logical processors, not by `GetSystemTimes`.

- `GetSystemTimes` covers only the calling thread's primary processor
  group on machines with more than 64 processors (documented), whereas
  `GetProcessTimes` sums all threads.
- Each CPU counter is paired with an `Instant` taken right after it.
  Before this fix, the first sample's PDH and DXGI setup (about 0.4 s)
  fell inside the CPU interval: 2 busy threads read 8.4–8.8 % on 16
  logical processors instead of 12.5 %.

**Windows system CPU** uses the documented fact that `GetSystemTimes`
kernel time includes idle time.

- It is `None` when there is more than one active processor group,
  where the figure would cover only one group.
- It is time-based CPU, like `\Processor(_Total)\% Processor Time`, not
  Task Manager's frequency-scaled "% Processor Utility".

**Linux** divides ticks by ticks, so USER_HZ cancels out. `/proc/stat`
already sums every online CPU. `guest` and `guest_nice` are excluded
from the total, so that guest time, which the kernel also counts as
user time, is not counted twice. proc_pid_stat(5) says so for `utime`,
and `account_guest_time` in `kernel/sched/cputime.c` adds guest time
to `CPUTIME_USER` (or `CPUTIME_NICE`) as well as to `CPUTIME_GUEST`
(or `CPUTIME_GUEST_NICE`).

**Shared rules.** The first sample returns `None` for every rate. A
counter that goes backwards restarts the baseline, a zero denominator
waits for the next sample, and results are clamped to 0–100.

### GPU busy percentage (Windows)

- **One query.** A single PDH query with one wildcard counter, added
  with `PdhAddEnglishCounterW` and read with
  `PdhGetFormattedCounterArrayW(PDH_FMT_DOUBLE | PDH_FMT_NOCAP100)`.
- **Valid values only.** Items are kept only when PDH marks them
  `VALID_DATA` or `NEW_DATA`.
- **Aggregation.** Instance names
  (`pid_<pid>_luid_0x…_0x…_phys_<n>_eng_<n>_engtype_<type>`) are
  parsed into a process id and an engine. Following Task Manager's
  definitions:
  - an engine's load is the sum over processes;
  - the system figure is the busiest engine;
  - the process figure is this process's busiest engine.

  Results are clamped to 100. The process figure is `Some(0.0)` when
  the counter has instances but none belong to this process.
- **Unrated instances give `None`.** An instance that appeared since
  the previous collection has no valid value yet, so its share of the
  interval is unknown. If any instance has no value, the system figure
  is `None`; if one of this process's instances has none, the process
  figure is `None` as well. Leaving such instances out instead made the
  first sample under the live test's load read 0 % for the process and
  4.9 % for the system while the load ran at about 17 %. How often
  the figures are `None` on this machine:
  - idle, 90 samples at 1 s (a temporary debug print, not committed):
    one sample had 14 unrated instances of 868, the other 89 had none;
  - a 60 s probe while a short Direct3D 11 process started 5 times,
    about every 10 s: the system figure was `None` in 6 of 60 samples,
    one about 1 s after each start and one more. The observer's own
    process figure was never `None`.
- **Re-expansion is measured, not documented.** The
  `PdhAddEnglishCounterW` remarks say wildcards are not expanded when
  the counter is added, and they describe an expand-then-add procedure
  for individual counters. We instead format the wildcard counter
  directly, which `PdhGetFormattedCounterArrayW` documents as its
  purpose. On this machine the system figure computed from that array
  matched Get-Counter's figure over all 854 instances (see
  Measurements). Instances created after the query was opened also
  appeared: the live test's engine instances had no value on their
  first collection, then read 14.5–20.1 % in three runs.
- **Full wildcard, not pid-scoped.** The full wildcard serves both
  fields in one collection. The pid-scoped partial wildcard
  (`pid_<pid>_*`) works here but is not in the documented path
  grammar.

### Process video memory (Windows)

- **Source.** `IDXGIAdapter3::QueryVideoMemoryInfo(0, LOCAL).CurrentUsage`,
  summed over the adapters that pass all three checks below.
- **Adapter checks.**
  1. Hardware only: software and remote adapters, and adapters without
     `IDXGIAdapter3`, are skipped.
  2. Discrete only: the adapter's NON_LOCAL budget must be non-zero. On
     a UMA adapter the LOCAL group is system memory (the
     `D3D12_MEMORY_POOL` remarks), so it must not be counted as video
     memory. That a UMA adapter reports a zero NON_LOCAL budget comes
     from secondary sources, not Microsoft documentation; it held for
     the AMD iGPU here.
  3. Known to PDH: the adapter's LUID must have GPU engines in the same
     sample's PDH collection.
- **Why the third check.** DXGI listed the RTX 3090 Ti twice here
  (LUIDs `0x153EB` and `0x1DBBF`, identical budgets; the second entry
  is probably the Parsec virtual display). Summing both reported
  528.9 MiB for a 256 MiB render target. Only `0x153EB` has GPU engines
  in PDH.
- **Consequence.** The VRAM figure depends on PDH: it is `None` on the
  first sample and whenever PDH is unavailable.
- **Refresh.** Adapters are enumerated again when
  `IDXGIFactory1::IsCurrent()` turns false.

### Threading, setup and failures

- **Construction is cheap.** `new()` creates no OS object. The PDH
  query and DXGI factory are created lazily, on the first `sample()`,
  on the caller's thread. That first sample took 341–483 ms (see
  Measurements), so callers sample from a background thread, never the
  UI thread.
- **Locking.** State is kept behind a `Mutex`; a poisoned lock is
  recovered, since the state is only counters and handles.
- **Setup failures.** PDH or DXGI setup failures leave the GPU fields
  `None`. Each failure is logged once at debug level and retried at
  most every 30 s.
- **Collection failures.** A failed PDH collection rebuilds the query
  on the next sample. A second consecutive failure backs off for 30 s.
- **Formatting failures.** Formatting fails after a query's first
  collection (a rate needs two); that is expected. Two failures in a
  row are logged once at debug level.
- **No secrets.** Logs carry no secrets: adapter names, LUIDs and PDH
  status codes only.

### `unsafe`

**Accepted on merge:** the track rules kept `forbid(unsafe_code)` in
crates that declared it, and `openrecord-platform` did. Win32, PDH,
DXGI and Mach calls cannot be made without `unsafe`, so this ADR takes
the same exception ADR-0008 made for the capture crate: `unsafe` is
allowed in adapter crates only, confined to FFI modules, every block
documented. The exception is accepted on those terms.

- The crate root moves to `deny(unsafe_code)`.
- Only `resources/windows/ffi.rs` and `resources/macos/ffi.rs` allow
  `unsafe`. Both enable `clippy::undocumented_unsafe_blocks`, so every
  block carries a `// SAFETY:` comment.
- The one `unsafe impl Send` is on the PDH query. It is justified by
  the monitor's mutex, and PDH documents no thread affinity for query
  handles.
- Linux uses the standard library only.

### Wiring

`apps/desktop/src/main.rs` replaces `UiServices.resources` with
`Arc::new(SystemResourceMonitor::new())`. Nothing in the UI calls
`sample()` yet.

## Options considered

### Video memory from PDH `\GPU Process Memory(*)\Dedicated Usage`

- Pros:
  - The same provider as the GPU engine counters.
  - It names only real adapters.
- Cons:
  - Per-instance string parsing every sample.
  - Microsoft documents that this counter, and Task Manager's Details
    "Dedicated GPU memory", grow after an application discards and
    re-creates its GPU resources on Windows 10 1709 and later
    (KB4490156).
- Outcome: kept as the independent cross-check of the DXGI figure, not
  as the source.

### D3DKMT statistics, WMI performance classes, ETW, NVML

Rejected:

- D3DKMT statistics come from the display-driver kernel thunk
  interface of the WDK; the documented application APIs above are
  preferred.
- WMI adds a crate and a service round trip for data published by the
  same performance counters.
- ETW is an event trace, not a cheap periodic counter.
- NVML is NVIDIA-only and needs a vendor SDK.

### The `sysinfo` crate

- Pros: one cross-platform dependency for CPU and memory.
- Cons:
  - No GPU data.
  - A new crate.
  - Its own definitions of the fields.
- Outcome: rejected.

### Pid-scoped partial wildcard (`\GPU Engine(pid_<pid>_*)\…`)

- Pros: cheaper collection.
- Cons:
  - It would lose the system figure.
  - It is undocumented.
  - It changes which LUIDs the alias filter sees.
- Outcome: kept as the contingency if the full wildcard proves too
  costly. Not applied (see Measurements).

### Linux GPU from DRM fdinfo

- Pros: documented and dependency-free.
- Cons:
  - Supported only by some drivers (not NVIDIA's proprietary one).
  - Unverifiable here.
- Outcome: deferred.

## Measurements

All on the machine described in Context, with the `resource_probe`
example (`crates/platform/examples/resource_probe.rs`). Other,
unrelated Rust builds ran on the same machine at times, as noted. The
scripts and raw data stay under the ignored `target/` directory.

### Sampling cost

`resource_probe --bench 100`: one sample per second; 100 timed samples
after the first. The machine had 854 GPU Engine instances. With
n = 100, p99 equals the worst sample, so it is not listed.

| Build, run | First sample | Median | p95 | Worst | Samples > 5 ms | Notes |
|---|---|---|---|---|---|---|
| release 1 | 367.5 ms | 1.44 ms | not recorded | **99.6 ms** | ≥ 1 | Earlier probe version: no percentiles, log discarded. Instances 882 before, 854 after. |
| release 2 | 386.9 ms | 1.31 ms | 1.90 ms | 2.40 ms | 0 | |
| release 3 | 379.3 ms | 1.40 ms | 1.90 ms | 2.28 ms | 0 | |
| release 4 | 346.3 ms | 1.39 ms | 1.97 ms | 2.07 ms | 0 | Unrelated builds started near the end (20 compiler processes, CPU 100 %). |
| release, instance churn | 360.9 ms | 1.44 ms | 1.98 ms | 2.39 ms | 0 | 8 short-lived processes using Direct3D 11 started and exited during the run. |
| release, review 1 | 369.4 ms | **1.53 ms** | 1.92 ms | 2.36 ms | 0 | After the unrated-instance rule. No Rust build running at start or end. |
| release, review 2 | 365.8 ms | 1.36 ms | 1.93 ms | 2.01 ms | 0 | Same code; 854 GPU Engine instances before and after. |
| release, accuracy run idle | 483.3 ms | 1.37 ms | n/a | 2.26 ms | 0 | 45 samples, while Get-Counter read the same counters every second. |
| release, accuracy run 4 threads | 396.4 ms | **1.54 ms** | n/a | 2.18 ms | 0 | Same, with 4 of the probe's own threads busy. |
| release, accuracy run 512 MiB | 364.3 ms | 1.42 ms | n/a | 4.83 ms | 0 | Same. |
| release, accuracy run GPU load | 375.1 ms | 1.49 ms | n/a | 1.94 ms | 0 | Same, with the Direct3D 11 load running. |
| debug, single run | 341.1 ms | 3.85 ms | 6.93 ms | 18.4 ms | 10 | Unrelated builds started during the run. |

The budget set when the monitor was designed was a release median
≤ 1.5 ms and worst ≤ 5 ms.

- **Median:** met in six of the seven `--bench` runs (1.31–1.44 ms)
  and missed by 0.03 ms in the seventh (1.53 ms), at 854 instances.
  The budget sits inside the run-to-run spread. The cost grows with
  the number of GPU Engine instances, i.e. processes × engines ×
  adapters.
- **Median under load:** the accuracy runs, whose p95 was not computed,
  ran with Get-Counter reading the same counters every second. One of
  them, with 4 of the probe's own threads busy, had a median of
  1.54 ms, just over budget. A busy process is the application's real
  operating condition, so the median budget is met only with a thin
  margin.
- **Worst:** missed once, in release run 1. Nothing ties that 99.6 ms
  sample to the PDH wildcard collection: that run kept no per-sample
  data, and deliberate instance churn did not reproduce it.
- **Contingency not applied.** The planned contingency for a missed
  budget, the pid-scoped wildcard, was therefore deliberately not
  applied, also after the 0.03 ms median miss of review run 1. Its
  cost (no system GPU figure, a different alias filter) needs evidence
  first. Decision on merge: keep the full wildcard. At one sample a
  second on a background thread, 1.3 to 1.55 ms is about 0.15 % of one
  core; revisit if a profile shows it in the capture or encode path, or
  if the unexplained 99.6 ms sample recurs.
- **Callers sample off the UI thread anyway**, because of the
  first-sample cost.

### Accuracy cross-check

**Method.** A PowerShell script started the release probe and waited
for 3 data rows, which skips the first sample, whose rates are `None`.
Then it took 30 `Get-Counter` samples at 1 s on the same process id,
reading Get-Process for that pid after each sample.

- **Localized counter names.** Get-Counter accepts only localized
  counter names. On this fr-FR system it rejected `\Processor(_Total)\…`
  ("object not found"). The script translated English paths through
  `PdhAddEnglishCounterW` + `PdhGetCounterInfoW`, as the
  `PdhAddEnglishCounterW` remarks describe.
- **What this does and does not verify.** The GPU counter sets keep
  English names on this system, so the monitor's own English GPU path
  needed no translation here. Its behaviour under a localized GPU
  counter set is not verified.
- **Pairing.** Each Get-Counter sample was paired with the probe row
  nearest in time. Get-Counter's period is slightly over 1 s, so the
  pairs drift apart, up to 497 ms (median 180–275 ms); the two 1 s
  windows always overlap by at least half.
- **Pass criterion.** The difference between the two medians over the
  30 pairs. Means and the largest single-pair difference are shown too.
  Single pairs differ more than the tolerance for system-wide figures,
  because other processes' load changed between the offset windows.

Scenarios: idle; `--burn-threads 4`; `--alloc-mib 512` (allocated and
touched); `--gpu-load`, a Direct3D 11 loop clearing a 256 MiB render
target on the RTX 3090 Ti.

| Metric (tolerance) | Reference | idle | 4 threads | 512 MiB | GPU load |
|---|---|---|---|---|---|
| process CPU % (±2) | `\Process(resource_probe)\% Processor Time` ÷ 16 | 0.00 / 0.00 | 24.61 / 24.66 (max 0.58) | 0.00 / 0.00 | 3.22 / 3.27 (max 0.74) |
| process CPU % (±2) | Get-Process `TotalProcessorTime` Δ | 0.00 / 0.00 | 24.61 / 24.64 (max 0.64) | 0.00 / 0.00 | 3.22 / 3.27 (max 0.75) |
| system CPU % (±3) | `\Processor(_Total)\% Processor Time` | 10.25 / 10.29, mean Δ −0.10 (max 6.76) | 36.82 / 37.57, mean Δ +0.34 (max 12.46) | 17.76 / 17.88, mean Δ −0.74 (max 8.29) | 25.68 / 24.67, mean Δ +0.06 (max 10.16) |
| private MiB (±2) | `\Process\Private Bytes` | 9.36 / 9.10 (max 0.55) | 9.30 / 9.30 (max 0.03) | 522.29 / 522.46 (max 0.35) | 319.86 / 319.86 (max 0.00) |
| private MiB (±2) | Get-Process `PrivateMemorySize64` | 9.36 / 9.36 (max 0.55) | 9.30 / 9.30 (max 0.03) | 522.29 / 522.30 (max 0.35) | 319.86 / 319.86 (max 0.00) |
| system used, % of total (±1) | CIM `TotalPhysicalMemory` − `\Memory\Available Bytes` | 42.72 / 42.72 (max 0.13) | 42.77 / 42.76 (max 0.92) | 43.59 / 43.58 (max 1.96) | 43.02 / 43.03 (max 1.78) |
| system total | Σ CIM `Win32_PhysicalMemory.Capacity` | 65 536 / 65 536 MiB | same | same | same |
| process GPU % (±5) | `\GPU Engine` instances of the pid, summed per engine, busiest | 0 / 0 † | 0 / 0 † | 0 / 0 † | 18.15 / 19.00, mean Δ −0.20 (max 3.48) |
| system GPU % (±5) | all `\GPU Engine` instances, summed per engine, busiest | 9.19 / 10.00 (max 3.11) | 10.07 / 10.00 (max 6.42) | 10.49 / 11.00 (max 5.68) | 19.22 / 20.00 (max 4.42) |
| process VRAM (±10 %) | `\GPU Process Memory(pid_*)\Dedicated Usage` | 0 / no instance | 0 / no instance | 0 / no instance | 264.45 / 266.96 MiB (−0.94 %) |

How to read the table:

- Cells read "ours / reference" (medians); "max" is the largest
  single-pair absolute difference.
- † The process had no GPU Engine instance, so the reference is 0 by
  rule and the check is vacuous. Only the GPU-load scenario validates
  the process GPU figure.
- The GPU reference figures computed from Get-Counter were always
  whole numbers (cause not investigated); the monitor's are
  fractional.
- These runs predate the rule that unrated instances make the GPU
  figures `None`. The rule changes only samples in which PDH gives an
  instance no valid value; the accuracy runs were not repeated after
  it.

Every metric passed. Three results are checked against ground truth
rather than another counter:

| Load | Expected | Measured |
|---|---|---|
| 4 busy threads on 16 logical processors | 25 % (ideal) | 24.61 % process CPU |
| 512 MiB allocated and touched | +512 MiB over idle | +512.9 MiB private (9.36 → 522.29 MiB) |
| 256 MiB render target | about 256 MiB | 264.45 MiB VRAM |

**Raw counter not capped.** The raw `\Process\% Processor Time` read
394.5 under 4 threads.

**Not fully independent.** Most references read the same kernel
accounting as the monitor, through different APIs, windows and
normalization. Those checks validate units, normalization, pid
filtering, aggregation and timing, not the OS's accounting itself.

| Monitor figure | Reference | What both read |
|---|---|---|
| process CPU | `\Process` counters and `TotalProcessorTime` | the process's CPU time |
| private bytes | all three references | the process commit charge |
| installed memory | `Win32_PhysicalMemory` | SMBIOS on both sides |
| GPU % | Get-Counter `\GPU Engine` | the same provider |

The only pair from different providers is VRAM: DXGI against PDH.
Their 2.5 MiB (0.94 %) gap is unexplained. KB4490156 does not apply
to it, because no resources were discarded and re-created during the
run.

### Video memory: adapter classification on this machine

From the monitor's debug log:

| Adapter | LUID | Flags | NON_LOCAL budget | Classification |
|---|---|---|---|---|
| NVIDIA GeForce RTX 3090 Ti | `0x000153EB` | 0 | 49 886 187 520 | discrete, counted |
| AMD Radeon(TM) Graphics | `0x0001874D` | 0 | 0 | UMA, not counted (LOCAL budget 50 395 561 984 = system RAM) |
| NVIDIA GeForce RTX 3090 Ti (alias) | `0x0001DBBF` | 0 | 49 886 187 520 | discrete by budget; not counted, no GPU engines in PDH |
| Microsoft Basic Render Driver | `0x00018709` | 2 (software) | n/a | skipped |

PDH listed a `GPU Process Memory` instance for the probe on
`0x000153EB` only.

### Tests

`cargo test -p openrecord-platform` (44 unit tests and 2 integration
tests) and the ignored live test, run on this machine:

- **`cpu_load`:** 2 busy threads read 12.46 %, and 12.16 % in a later
  run. The floor is 6.25 % and the ideal is 12.5 %.
- **`private_memory`:** 9 → 266 MiB for 256 MiB (same in both runs).
- **`windows_gpu_live` (`--ignored`):** under the clear loop both GPU
  figures were `None` on the first collection (the new instances had
  no value), then the process figure read 17.5–19.9 % and the system
  figure 18.7–21.2 %; VRAM rose from 0 to 264 MiB. Before the
  unrated-instance rule, the same first collection read 0 % for the
  process.

## Consequences

- Real CPU, memory, GPU and VRAM figures on Windows, with no new crate
  in `Cargo.lock`. `cargo deny check` stays clean.
- At 854 GPU Engine instances, `sample()` has a release median of
  1.31–1.53 ms in the benchmark runs and 1.37–1.54 ms while another
  reader and the probe's own load ran. The first call costs about
  0.35–0.5 s, and one unexplained 99.6 ms sample was seen. Callers
  must sample on a background executor. The UI consumer does not
  exist yet.
- The GPU figures are `None` for a sample in which PDH gives any engine
  instance no valid value (process figure: one of ours), so the UI
  shows a dash for about a second when a process starts using the GPU
  (6 of 60 samples with a GPU process started every 10 s).
- VRAM depends on PDH (alias filter): it is `None` on the first sample
  and without PDH.
- **"Process memory" differs per OS:**
  - Windows counts committed memory even if untouched.
  - Linux counts touched anonymous memory, resident or swapped, and
    documents the value as imprecise.
  - macOS includes compressed and IOKit memory.

  System total is installed RAM on Windows and macOS but usable RAM on
  Linux. The UI must not compare these values across operating
  systems.
- **Not verified, and stated as such:**
  - **Linux and macOS have never been compiled, linted or tested.**
    Only the Windows target is installed. Their first build is the CI
    run on `ubuntu-latest` and `macos-latest`. The Linux `/proc`
    parsers and two-sample arithmetic are unit-tested on Windows
    through fixtures. `macos/ffi.rs` and `macos/mod.rs` have not been
    type-checked; they rest on the local `libc` 0.2.191 and `mach2`
    0.6.0 bindings, not on Apple documentation pages.
  - Windows machines with more than one processor group (system CPU is
    `None` by design, untested).
  - Windows on ARM.
  - UMA-only laptops. The NON_LOCAL-budget rule comes from secondary
    sources and was checked only on the AMD iGPU here.
  - Hosts with performance counters disabled.
  - Linked multi-node adapters, which are under-reported because only
    node 0 is queried.
  - A GPU counter set with localized names.
- Follow-ups:
  - a UI consumer that samples in the background;
  - the rest of `TASK.md` 13 (latency, frame drops, underruns,
    throughput);
  - Linux GPU through DRM fdinfo;
  - macOS GPU;
  - a root cause for the single 99.6 ms sample if it recurs (the probe
    now lists every sample over 5 ms with its time).

## Compliance and license notes

- `windows` 0.101 (MIT OR Apache-2.0) is now also a Windows-only
  dependency of `openrecord-platform`, for process, PDH and DXGI
  measurements. It was already used by `openrecord-capture`.
- `libc` 0.2 (MIT OR Apache-2.0) and `mach2` 0.6 (BSD-2-Clause OR MIT
  OR Apache-2.0) are macOS-only dependencies. Both were already in
  `Cargo.lock` through GPUI.
- `tracing-subscriber` (a workspace dependency) is a dev-dependency of
  `openrecord-platform`, for the live test's and the probe's debug log.
  The Windows-only dev-dependency on `windows` adds the Direct3D 11
  features used by the GPU load.
- No new package entered `Cargo.lock`, and every license is on the
  `deny.toml` allow-list. `NOTICE` should mention the new use of
  `windows`.

## References

- Microsoft:
  - `GetProcessTimes`: <https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocesstimes>
  - `GetSystemTimes` (kernel time includes idle; one processor group
    above 64 processors): <https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getsystemtimes>
  - `PROCESS_MEMORY_COUNTERS_EX`: <https://learn.microsoft.com/en-us/windows/win32/api/psapi/ns-psapi-process_memory_counters_ex>
  - `MEMORYSTATUSEX`: <https://learn.microsoft.com/en-us/windows/win32/api/sysinfoapi/ns-sysinfoapi-memorystatusex>
  - `GetPhysicallyInstalledSystemMemory`: <https://learn.microsoft.com/en-us/windows/win32/api/sysinfoapi/nf-sysinfoapi-getphysicallyinstalledsystemmemory>
  - `PdhAddEnglishCounterW`: <https://learn.microsoft.com/en-us/windows/win32/api/pdh/nf-pdh-pdhaddenglishcounterw>
  - `PdhGetFormattedCounterArrayW`: <https://learn.microsoft.com/en-us/windows/win32/api/pdh/nf-pdh-pdhgetformattedcounterarrayw>
  - `PdhCollectQueryData`: <https://learn.microsoft.com/en-us/windows/win32/api/pdh/nf-pdh-pdhcollectquerydata>
  - Specifying a counter path: <https://learn.microsoft.com/en-us/windows/win32/perfctrs/specifying-a-counter-path>
  - `IDXGIAdapter3::QueryVideoMemoryInfo`: <https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_4/nf-dxgi1_4-idxgiadapter3-queryvideomemoryinfo>
  - `DXGI_MEMORY_SEGMENT_GROUP`: <https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_4/ne-dxgi1_4-dxgi_memory_segment_group>
  - `D3D12_MEMORY_POOL` (on UMA the local pool is system memory): <https://learn.microsoft.com/en-us/windows/win32/api/d3d12/ne-d3d12-d3d12_memory_pool>
  - KB4490156, GPU Process Memory counters report incorrect values: <https://learn.microsoft.com/en-us/troubleshoot/windows-client/performance/gpu-process-memory-counters-report-wrong-value>
  - GPUs in the Task Manager (busiest-engine definition): <https://devblogs.microsoft.com/directx/gpus-in-the-task-manager/>
- Linux:
  - proc(5) and its `proc_pid_stat`, `proc_stat`, `proc_pid_status`
    and `proc_meminfo` pages: <https://man7.org/linux/man-pages/man5/proc.5.html>
  - The /proc filesystem: <https://docs.kernel.org/filesystems/proc.html>
  - `account_guest_time`: <https://github.com/torvalds/linux/blob/master/kernel/sched/cputime.c>
  - DRM client usage stats (deferred option): <https://docs.kernel.org/gpu/drm-usage-stats.html>
- `windows` crate: <https://github.com/microsoft/windows-rs>
