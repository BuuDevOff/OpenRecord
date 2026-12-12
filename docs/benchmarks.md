# Open Record — benchmarks

**Status:** No benchmarks have been run yet. The purpose of this document
is to make the methodology explicit before any numbers are published, so
that comparisons against OBS or any other reference application are
reproducible and honest.

## Non-negotiables

- Raw measurements and reproduction commands are published alongside any
  summary number. A summary without the raw data is not acceptable.
- Comparisons use the same hardware, operating system, drivers, display
  resolution, codec, bitrate (or quality target), audio configuration
  and test clip for every tested application.
- Process resource usage is reported separately from system-wide
  resource usage.
- Each scenario is repeated at least three times and reports the
  minimum, median and p95 of the metric of interest, together with the
  variance.
- Encoder quality comparisons use VMAF and SSIM at matched bitrates, or
  bitrate at matched VMAF. Visual review is noted but does not replace
  objective metrics.
- "Open Record outperforms OBS" is never written here without numbers,
  version pins and a link to the reproduction scripts.

## Reference application

- OBS Studio version: TBD (pinned when benchmarks start).
- Open Record version: pinned per release tag.

## Scenarios (all TBD until measured)

| ID   | Scenario                                   | Resolution | FPS | Duration |
|------|--------------------------------------------|------------|-----|----------|
| S-00 | Idle (app open, no sources)                | —          | —   | 60 s     |
| S-01 | Preview only, synthetic source             | 1920×1080  | 60  | 120 s    |
| S-02 | Recording to MP4, H.264 HW encoder         | 1920×1080  | 60  | 300 s    |
| S-03 | Recording + streaming (local RTMP sink)    | 1920×1080  | 60  | 300 s    |
| S-04 | Dual canvas (PC + mobile) with shared cap  | mixed      | 60  | 300 s    |
| S-05 | 1440p60 recording                          | 2560×1440  | 60  | 300 s    |
| S-06 | 4K60 recording (hardware-dependent)        | 3840×2160  | 60  | 300 s    |
| S-07 | Multistream to 3 local sinks               | 1920×1080  | 60  | 300 s    |
| S-08 | Long soak (resource growth check)          | 1920×1080  | 60  | 4 h      |

## Metrics

- Process CPU percent (per-core and total), RSS / working set, GPU
  engine utilization and VRAM, frame time (p50 / p95 / p99), dropped
  frames, audio underruns, encode latency, upload bandwidth, disk write
  throughput.
- OS, hardware, driver version, codec, encoder preset and settings are
  recorded for every scenario.

## Reproducibility

Each run writes a JSON summary to `bench-results/<date>/<scenario>.json`
and a human-readable report to `bench-results/<date>/<scenario>.md`.
The `bench-results` directory is `.gitignore`d by default; publishable
results are promoted to `docs/benchmarks/<release>/` with a short
README describing the environment.

## Open questions

- Which OBS version is the reference? Pin and document before alpha.
- Where are we allowed to publish anonymous telemetry comparisons? Only
  with user opt-in; see `SECURITY.md` and `TASK.md` section 13.
- How do we keep benchmark hardware comparable between contributors?
  Possibly a small set of `vtable` reference machines with documented
  specifications.
