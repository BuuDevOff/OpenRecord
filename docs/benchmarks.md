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

## Component measurements so far

Single-component measurements, not scenario results. Windows 11 Pro
10.0.26300, NVIDIA RTX 3090 Ti, release builds, 2026-12-12.

| Component | Measurement | Result | Reproduce |
|-----------|-------------|--------|-----------|
| WGC readback (ADR-0008) | GPU → CPU copy of a 3440×1440 BGRA frame | mean 5.5 ms, max 17.5 ms | `cargo test --release -p openrecord-capture --test wgc_live -- --ignored --nocapture` |
| CPU converter (ADR-0011) | 3440×1440 BGRA → 640×360 I420 | 3.1 ms per frame | `cargo test --release -p openrecord-compositor -- --ignored --nocapture` |
| CPU converter (ADR-0011) | 3440×1440 BGRA → 1280×720 I420 | 6.4 ms per frame | same |
| CPU converter (ADR-0011) | 3440×1440 BGRA → 1920×1080 I420 | 12.2 ms per frame | same |
| Live recording (ADR-0011) | primary display → 640×360 AV1 (rav1e) → fMP4, 5 s | 70 frames captured (the screen changed about 14 times a second), 0 dropped, 0 encoder-busy skips, drain on stop 0.40 s | `cargo test --release -p openrecord-tests --test wgc_recording_live -- --ignored --nocapture` |
| Live recording with the 30 fps canvas (ADR-0012) | same, `LowLatency`, repeats after 50 ms | 99 frames captured, 0 dropped; 99 presented + 46 repeats = 145 encoded (29.0 fps), 4 slots skipped, 0 late; 4.97 s in the file, 23,510 bytes, 3 fragments; drain on stop 0.79 s | same |
| Durable checkpoints (ADR-0013) | live recording as above, sync and journal record at every checkpoint; NTFS on an NVMe SSD (CT2000T700) | 3 runs: sync mean 1.8–2.4 ms, max 4.7 ms; journal record mean 1.3–2.0 ms, max 4.9 ms; 4–5 checkpoints per 5 s; 0 dropped | same as the live recording |
| Idle source to file (ADR-0012) | 30 frames over 1 s then silence, `ZeroLatency`, GOP 15, 500 ms fragments | all 30 frames in complete fragments 1.24–1.26 s after the start (3 runs), while still recording; with repeats off, 15 of 30 after 10 s | `cargo test --release -p openrecord-tests --test recording_pipeline an_idle_source -- --nocapture` |

The converter's cost grows with the output size because of per-pixel
overhead in the area filter; a separable two-pass filter is the obvious
next step. Throughput under continuous full-screen motion is not
measured yet.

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
