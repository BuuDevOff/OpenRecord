# ADR-0240: Render latency producers, frames lost by stage and the Stats panel

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 13.1e and 13.1e.3; ADR-0002 (layers),
  ADR-0027 and ADR-0034 (sampling while seen), ADR-0050 (encode loop
  latency), ADR-0088 (media pipeline metrics), ADR-0132 (live pacing
  counters), ADR-0162 (transport bar indicators).
- **Supersedes / superseded by:** none

## Context

ADR-0088 put the media figures in `openrecord-telemetry`
(`MediaMetrics`), fed from the reports a recording or a pipeline gives
when it stops and from the audio engine's and the destinations'
counters. Three things were missing for `TASK.md` 13.1e.3:

- Nothing produced a render time. `record_render_latency` existed, but
  no stage of the render path timed itself, and no frame carried its
  capture time as far as the composed output.
- Frames lost were one sum, and only once a pipeline stopped: a panel
  read while streaming showed nothing.
- Nothing showed the figures. The Performance drawer's Output section
  read "Not available yet", and `openrecord-ui` cannot reach the
  telemetry crate (an adapter) at all.

## Decision

1. Two additive ports in `ports/resources` (application):
   - `RenderMetrics`, the write side for hot paths:
     `frame_composed(took)`, `capture_composed(since_capture)` and
     `capture_presented(since_capture)`. Each call takes a `Duration`
     and must be a fixed-size update, with no allocation, lock or wait.
     `NoRenderMetrics` ignores them.
   - `MediaMeters`, the read side for the UI: one `MediaSnapshot` of
     plain numbers (p50, p95, p99 and maximum of each latency, frames
     lost by stage, audio underruns, upload in bytes per second).
     `NoMediaMeters` reads nothing, so every figure is a dash.
2. The program canvas is the first producer.
   `ProgramCanvas::with_render_metrics` records, for each frame it
   delivers, its frame time: from the start of the slot's work (the
   inputs polled, the scene laid out, filtered and composed) to the
   frame queued. Each display or window frame the inputs take keeps its
   capture time until a delivered frame uses it. That frame then records
   the time from capture to output, once: a picture held and composed
   again on later slots adds nothing. Stills, slideshows and video files
   carry no capture time and add no sample. Both times are on the media
   clock that stamps the captures. A capture stamped after the canvas's
   clock counts as zero.
3. `MediaMetrics` keeps the frames lost by stage: capture (for the
   program, the program canvas's own queue and compose failures),
   canvas (late and skipped slots), encoder (inputs skipped while busy)
   and network (the destinations' congestion drops). `frames_lost`
   remains their sum, so the recording log and earlier figures agree.
   It implements `RenderMetrics` with three more histograms of
   ADR-0088's kind (frame time, capture to output, capture to preview).
4. `MediaMeterReader` (telemetry) is the `MediaMeters` the composition
   root hands the UI. Each sample reads the audio engine's and the
   destinations' running totals through closures the desktop gives
   (never waiting on a start or a stop). It adds the frames lost so far
   by the pipeline still running to the stopped totals at read time and
   never stores them. A pipeline's stop report alone adds its losses for
   good, so nothing is counted twice. One reading taken between a stop
   and its report counts that pipeline in neither.
5. The UI keeps the Performance drawer as the Stats panel: process CPU,
   memory, GPU and video memory as before, then a `StatsPanel` entity
   with the frame time and the two render latencies, encode latency
   (p50 / p95 / p99 in ms), frames lost by stage, audio underruns and
   the upload in all. The upload of each live channel follows, by
   name, from the stream statuses the view already reads each second
   (`LinkStatus::Live`'s bitrate), so the metrics stay free of any
   destination. The panel samples about once a second only while it
   is drawn (`SamplerGate`): each sample asks for a redraw, and a
   request no frame answers within two ticks stops the loop until it is
   drawn again.

## Options considered

- **Telemetry types in the UI.** Rejected: the UI may depend on the
  application and the domain only (ADR-0002).
- **Sampling from `ProductionView`'s loop.** That loop runs whenever
  the tab is seen. The panel's own loop reads the meters only while the
  panel is open, and it keeps the hooks in the shared view to a field
  and a child.
- **Live drops through baselines (`TotalDelta`).** A restarted
  pipeline whose first reading exceeds the last one of the previous
  pipeline would count wrongly. Adding the running pipeline's totals at
  read time needs no baseline and no reset.
- **Timing every compose, held pictures included.** Rejected:
  Windows.Graphics.Capture delivers on change, so a still screen would
  read seconds of false latency.

## Consequences

- The capture-to-preview figure has no producer yet. `PreviewFrame` and
  `DrawnFrame` carry no capture time, `ports/program.rs` is frozen, and
  the preview service belongs to another lane. The preview can take its
  inputs' capture times with `Inputs::take_captured`, as the canvas
  does, and the stage can record `capture_presented` when it paints.
  Until then the row is a dash.
- The encode latency, and the frames a busy encoder skipped, come from
  the stop reports only: through a first stream or recording, those
  rows stay a dash or zero until it stops. A pipeline that stops with a
  stream alone hands its report to no one yet; `ProgramOutputs` needs a
  hook for it, and a non-waiting read of the running pipeline's capture
  and pacing counters for `MediaMeterReader::with_live_video`.
- Nothing is fed until the desktop creates one `MediaMetrics`, hands it
  to the program canvas (`with_render_metrics`), feeds it the stop
  reports, and sets `UiServices::media_meters` to a `MediaMeterReader`
  over it.
- The new figures are said through the catalog, in English and French.
  The rest of the Performance drawer (the process and system figures)
  is still English.
- An integration test with a counting allocator checks that recording
  through `RenderMetrics` into `MediaMetrics` allocates nothing. The
  canvas's side (`Inputs::take_captured` walks the inputs in place) is
  not covered by such a test.
