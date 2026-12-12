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

### Audio mix cost per 10 ms block (ADR-0021)

AMD Ryzen 7 7800X3D, Windows 11 Pro 10.0.26300, rustc 1.100.1, release
build, 2026-12-12. Reproduce with
`cargo test --release -p openrecord-audio --test bench_mix -- --ignored --nocapture`.

Four loopback inputs on simulated devices (two at 48 kHz stereo, two at
44.1 kHz stereo that need sample-rate conversion), drift correction on
as in production, so every input goes through the resampler; a Master
bus fed by every input; N stereo tracks, each fed by every input
(4 + 4N connections, gain 0.5, faders 0.8); meters on every node. Each
run times `run_block` alone (pull from the input rings, resample, render
the graph, meter) over 60,000 blocks (10 minutes of audio) after 300
blocks of warm-up. The benchmark thread runs at normal priority, not
with the mixer thread's MMCSS "Pro Audio" class, so the maximum column
includes preemptions by the operating system. "Allocations" counts the
benchmark thread's allocations inside the timed calls; "preallocated
bytes" is the engine's own count of what it allocates up front (mixer
buffers, parameter bank, meter bank, rings); "graph bytes" is the size
of the compiled graph; "heap after warm-up" is the whole test process's
live heap.

Output as printed:

| tracks | run | min µs | median µs | p95 µs | max µs | mean µs | % of real time | allocations | preallocated bytes | graph bytes | heap after warm-up |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 1 | 73.40 | 76.40 | 131.20 | 1153.4 | 89.95 | 0.899 % | 0 | 507904 | 46904 | 3732682 |
| 1 | 2 | 72.60 | 75.00 | 128.30 | 1783.1 | 86.95 | 0.869 % | 0 | 507904 | 46904 | 3732682 |
| 1 | 3 | 72.60 | 74.90 | 125.10 | 641.1 | 85.31 | 0.853 % | 0 | 507904 | 46904 | 3732682 |
| 2 | 1 | 74.30 | 78.10 | 129.40 | 711.9 | 89.90 | 0.899 % | 0 | 507904 | 54840 | 3741354 |
| 2 | 2 | 73.80 | 77.10 | 130.60 | 694.6 | 88.35 | 0.883 % | 0 | 507904 | 54840 | 3741354 |
| 2 | 3 | 73.80 | 76.90 | 129.00 | 5581.7 | 88.84 | 0.888 % | 0 | 507904 | 54840 | 3741354 |
| 6 | 1 | 79.20 | 84.40 | 139.90 | 693.9 | 96.13 | 0.961 % | 0 | 507904 | 86584 | 3777226 |
| 6 | 2 | 79.60 | 84.80 | 137.50 | 686.3 | 95.44 | 0.954 % | 0 | 507904 | 86584 | 3777226 |
| 6 | 3 | 80.30 | 85.60 | 138.60 | 3240.4 | 96.98 | 0.970 % | 0 | 507904 | 86584 | 3777226 |
| 8 | 1 | 82.30 | 86.60 | 144.80 | 1156.7 | 99.90 | 0.999 % | 0 | 507904 | 102456 | 3797482 |
| 8 | 2 | 83.10 | 87.40 | 143.40 | 3169.0 | 100.04 | 1.000 % | 0 | 507904 | 102456 | 3797482 |
| 8 | 3 | 82.00 | 86.10 | 143.50 | 972.6 | 98.82 | 0.988 % | 0 | 507904 | 102456 | 3797482 |
| 16 | 1 | 92.80 | 98.70 | 159.20 | 3273.2 | 111.91 | 1.119 % | 0 | 507904 | 165944 | 3872714 |
| 16 | 2 | 93.40 | 97.60 | 161.00 | 3099.5 | 111.32 | 1.113 % | 0 | 507904 | 165944 | 3872714 |
| 16 | 3 | 93.00 | 99.00 | 161.70 | 4133.3 | 113.18 | 1.132 % | 0 | 507904 | 165944 | 3872714 |

The median is about 74 µs plus about 1.5 µs per track (four stereo
connections and a meter each): about 76 µs with one track and about
98 µs with sixteen, about 1 % of the 10 ms budget. How the fixed part
splits between resampling, reading the input rings and the Master bus
was not measured. The spread between p95 and the maximum is scheduling, not work:
it is not reproducible from run to run. Not measured: a real device
backend, the mixer thread at its real priority, and taps.

### AAC encode cost per 10 ms block (ADR-0022)

AMD Ryzen 7 7800X3D, Windows 11 Pro 10.0.26300, rustc 1.100.1, release
build, 2026-12-12. Reproduce with
`cargo test --release -p openrecord-audio-codecs --test bench_aac -- --ignored --nocapture`.

The Media Foundation AAC-LC encoder (`MfAacEncoder`) encodes 60 s of
synthetic audio (a tone per channel plus low noise) fed in 480-frame
engine blocks, as a recording feeds it; each row times `feed` + `drain`
per block. The encoder emits a packet every 1024 samples, so about one
block in two does the coding work: the median is mostly buffering and
the p95 is the cost of a block that codes a frame. The last row runs
six stereo encoders one after the other on the same thread (a recording
runs each on its own thread). Three runs; the third as printed:

| setting | min µs | median µs | p95 µs | max µs | mean µs | % of real time | packets | bytes/s |
|---|---|---|---|---|---|---|---|---|
| 1 ch, 96 kbit/s | 1.8 | 2.6 | 58.2 | 1126.8 | 26.7 | 0.267 % | 2813 | 12004 |
| 2 ch, 160 kbit/s | 3.1 | 4.8 | 148.1 | 1229.9 | 65.0 | 0.650 % | 2813 | 20008 |
| 6 ch, 768 kbit/s | 8.6 | 12.0 | 367.8 | 1245.8 | 162.4 | 1.624 % | 2813 | 96025 |
| 6 × 2 ch, 160 kbit/s | 19.2 | 35.2 | 792.9 | 7304.1 | 332.9 | 3.329 % | 16878 | 120046 |

Across the three runs the share of real time was 0.263 to 0.269 % (mono),
0.649 to 0.664 % (stereo), 1.622 to 1.633 % (5.1) and 3.33 to 3.49 % (six
stereo tracks). The output rate matches the requested bitrate (20,008
bytes/s for 160 kbit/s). Not measured: the first-frame start-up cost of
an encoder (it is opened before the recording starts), other CPUs, and
the encoder under the load of a running capture.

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
