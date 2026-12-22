# ADR-0267: The Stats panel fed by the app's own producers

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 13.1e and 13.1e.3; ADR-0240 (render latency
  producers, frames lost by stage and the Stats panel), ADR-0088 (media
  pipeline metrics), ADR-0050 (encode loop latency), ADR-0015
  (resource monitor), ADR-0090 (one pipeline for Record and Go Live).
- **Supersedes / superseded by:** none

## Context

ADR-0240 built the parts: `MediaMetrics` and `MediaMeterReader` in
`openrecord-telemetry`, the `RenderMetrics` and `MediaMeters` ports,
the program canvas's frame time and capture to output, and the Stats
panel in the Performance drawer. The app fed none of it: the panel read
`NoMediaMeters`, so every media figure was a dash. Three questions were
left open:

- How a pipeline that stops with a stream alone hands its report, and
  how every report is added exactly once when a recording's report may
  carry the same pipeline's report too.
- Where capture to preview is timed, given that `PreviewFrame` and
  `DrawnFrame` (frozen `ports/program.rs`) carry no capture time.
- Which object the producers record into, and when sampling may run.

## Decision

1. **One hook for every stopped pipeline.** `ProgramOutputs` stops
   each `ProgramPipeline` through one helper that hands its report to
   the hook set with `on_pipeline_stopped`: a recording's stop, a
   stream's, the rollback of a start that failed, and an ended pipeline
   stopped to be replaced. Only the first hook is kept. The desktop
   adds each report with `MediaMetrics::observe_pipeline` there and
   never from `ProgramRecordingReport::pipeline`, so nothing is counted
   twice. The hook runs while the outputs are held: it only adds.
2. **Live frames lost.** `ProgramOutputs::pipeline_counters` reads the
   running pipeline's capture and pacing counters with `try_lock`:
   `None` while none runs or while a start or a stop holds the outputs.
   The desktop hands it to `MediaMeterReader::with_live_video`, and the
   running encoder's latency so far (`pipeline_encode_latency`,
   ADR-0263) to `with_live_encode`.
3. **Capture to preview at publication.**
   `ProgramPreviewService::with_render_metrics(metrics, clock)` records,
   for each display or window frame first shown in a published preview
   frame, the time from its capture to that publication, on the clock
   that stamps the preview's captures (a `SystemMediaClock` has its own
   epoch, so the preview's clock, not the recordings'). Only the
   Production preview records; the studio's Program view and the
   virtual camera's canvas do not, so each figure has one producer.
4. **One `MediaMetrics` for the run.** The desktop keeps it in a
   process-wide `OnceLock` (`stats::media_metrics`): the program canvas
   of the NVENC path records frame time and capture to output, the
   preview capture to preview, the hook the stopped pipelines, and a
   recording on a pipeline of its own (rav1e) its report at its stop.
5. **Nothing samples at launch.** Wiring hands closures over and sets
   the hook; it reads nothing. The reader reads the audio engine (never
   waiting for one still starting), the destinations' statuses and the
   running pipeline's counters only when the panel samples, about once
   a second while it is drawn (ADR-0240). It never reads the resource
   monitor: process CPU, memory and GPU stay with the Performance
   drawer's own sampling, whose first sample opens the GPU query. A
   composition test with counting fakes shows that wiring and sampling
   read no resource counter and start no pipeline.

## Options considered

- **Feeding the recording's report, plus a stream-only hook.** Rejected:
  a pipeline that ended under a recording is stopped when a stream
  replaces it, and its report later rides on the recording's report;
  two feeders would need to agree on which one counts it.
- **The hook on `ProgramPipeline` itself.** Rejected: the launcher in
  the desktop makes the pipelines, and every launcher would have to
  pass the hook on.
- **Threading the metrics through the launchers' constructors.** It
  touches every constructor of the shared recording files for one
  value that is the same for the whole run.
- **Capture to preview at the stage's paint.** Needs a capture time on
  `DrawnFrame`, a frozen port. Publication is the last point the
  application layer sees.

## Consequences

- Stream-only sessions now add their encode latency and the frames
  they lost; the Stats panel shows the frames lost by the running
  pipeline at capture and on the canvas as they happen.
- The encode latency moves while a pipeline runs (ADR-0263); the
  inputs a busy encoder skipped still arrive only when it stops. A test
  records on a rav1e pipeline at 160x90 on the CPU: the latency is read
  while it runs, and once it stops the figures hold its report alone.
- The canvases other than the program's (ADR-0276) have outputs of
  their own. Since 2026-12-22 `CanvasOutputs::on_pipelines_stopped` hands
  their reports to the same hook, whenever their outputs are made, and a
  sample adds the frames lost and the encode latency of every running
  pipeline (`CanvasOutputs::beside`, which makes none).
- Capture to preview measures until publication, not until the stage
  has painted the frame.
- A recording on a pipeline of its own (rav1e without NVENC) has no
  capture-to-output producer: its canvas is not the program canvas.
- The program canvas's figures come from the NVENC path on Windows
  only; elsewhere nothing composes the program yet.
