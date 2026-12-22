# ADR-0088: Media pipeline metrics in the telemetry adapter

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-21
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 13.1e; ADR-0002 (layers), ADR-0050 (encode
  loop latency histogram).
- **Supersedes / superseded by:** none

## Context

`TASK.md` 13.1e asks for encode and render latency, frame drops, audio
underruns and network throughput. The pipeline already counts most of
these, each in its own report: `EncodeLoopReport` (a
`LatencyHistogram` of feed to packet, frames over budget, inputs skipped
while busy), `PacingStats` and `VideoCaptureMetricsSnapshot` (frames
lost on the way to the encoder), `AudioGateReport` (blocks dropped while
waiting for the video), `AudioEngineMetrics` (underruns and overruns per
source, late mixer blocks, tap overflows) and the stream destinations'
`OutputCounters` (bytes sent, frames and audio dropped). The stopped
reports are final figures; the audio engine and destination counters
are running totals read by a sampler, and they start again from zero
with a new stream or when a source leaves the plan. Nothing gathered
them across recordings and streams, and nothing turned bytes sent into a
rate.

## Decision

1. `openrecord-telemetry` (an adapter) depends on
   `openrecord-application` and reads those report types. The ports
   stay as they are. The one change in the application layer is two
   read accessors on `LatencyHistogram`, `bucket_counts()` and `sum()`,
   so a histogram with the same buckets can merge it exactly.
2. Metric types have a fixed size and take no lock to record:
   - `Counter`: an `AtomicU64`, saturating.
   - `Histogram`: the 21 buckets of ADR-0050 as atomics, with an exact
     sum and maximum. p50/p95/p99 follow ADR-0050's rule (the bound of
     the bucket that holds that rank, capped by the maximum), so its
     figures match the desktop's recording log. A unit test checks that
     it agrees with `LatencyHistogram` on the same samples.
   - `TotalDelta`: turns a running total into its increase since the
     previous reading. A total lower than the last one is a new baseline
     that counts nothing, so a restart never shows as a spike. It may
     lose the increase of the one reading where a source left.
   - `RollingRate`: a ring of 16 `(time, running total)` readings; the
     rate over a 5 s window. The caller gives the time, so tests need no
     clock and no sleep.
3. `MediaMetrics` holds these for the life of the app. Stopped reports
   are added once (`observe_recording`, `observe_pipeline`,
   `observe_encode`). Samplers call `observe_audio_engine` and
   `observe_streams` with what they already read. Each sampler keeps its
   baselines behind a mutex taken once per reading; recording a figure
   is an atomic update.
4. Frames lost are counted as the desktop counts them: dropped at
   capture, late for a slot already presented (except those of a slot
   presented on arrival), slots skipped and inputs skipped while busy.
   Superseded frames are policy, not loss (ADR-0050). The audio gate's
   blocks dropped while waiting for video are kept apart from underruns.
5. Privacy: metrics hold numbers only. Totals are summed over sources,
   taps and destinations before they are stored. No source key,
   destination, endpoint, format, track name or label is kept or
   printed; a unit test checks the `Debug` output.

## Consequences

- No report carries a render time yet. `record_render_latency` exists,
  but nothing calls it. The GPU preview's `PreviewStats` keeps only its
  last map and copy times, and the canvas loop does not time its
  conversion.
- Nothing creates a `MediaMetrics` yet. The desktop has to own one and
  feed it when a recording or a stream stops, and from its audio and
  stream status polls. The UI then reads `snapshot()`.
- With readings at least 5 s / 16 (about 0.31 s) apart, the rate covers
  the whole window; closer readings cover less of it.
