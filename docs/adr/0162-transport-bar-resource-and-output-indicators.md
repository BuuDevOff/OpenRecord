# ADR-0162: Transport bar resource and output indicators

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 11.6 ("Implement bottom transport controls:
  stream, record, replay, screenshot, timers and compact resource
  indicators") and 13.1a. Code in
  `crates/application/src/ports/resources/outputs.rs` (`OutputMeters`,
  `OutputSnapshot`, `DroppedFrames`, `FreeSpace`, `NoOutputMeters`),
  `crates/application/src/services/recorder_space.rs`
  (`SpaceWatchedRecorder::free_space`), `crates/ui/src/services.rs`
  (`UiServices::output_meters`) and
  `crates/ui/src/views/production/indicators/` (levels, sentences,
  the readout). Tests in those files. Builds on
  [ADR-0063](0063-storage-layout-formats-migrations-and-recording-library.md)
  and [ADR-0084](0084-disk-space-monitor-and-emergency-reserve.md) (the
  recorder's space watch and its levels), and on the compact readout of
  `TASK.md` 11.6b.
- **Supersedes / superseded by:** none

## Context

The transport bar's readout showed four figures of Open Record: CPU,
GPU, RAM and video memory, in muted text, the same whatever they read.
Nothing said when a figure was a problem, and nothing showed what the
outputs themselves go through while they run: the encoder's load, the
frames the program pipeline loses, the disk space left where the
recording is written. `docs/design/visual-direction.md` had a Dropped
chip "designed, not built".

The figures exist in several places. The resource monitor gives the
process and system figures. The canvas loop counts the frames it lost
(`PacingStats::frames_lost`). The recorder's space watch reads free
space every 2 seconds and keeps its level under the limits set in
Settings. No port reads a hardware encoder's load. The existing ports
the UI uses are frozen.

The bar has no spare room: at the smallest window (926 px of tab) the
status line already shrinks to nothing while a recording and a stream
run, and the full bar from 1200 px was 1 px short of room for the
stream's Retry.

## Decision

1. **A new port, `OutputMeters`**, beside `ResourceMonitor`, sampled
   with it about once a second on the background executor. Its
   `OutputSnapshot` holds three optional figures: the encoder's load
   (only a real encoder engine load, never the GPU's overall load
   passed off as it), the frames the program pipeline lost with the
   frames it handled over the same span, and the free space with its
   level as the recorder's watch last read it. `NoOutputMeters` reports
   nothing; `UiServices::in_memory()` uses it, so every build and test
   without a wired adapter shows nothing made up.
   `SpaceWatchedRecorder::free_space` gives an adapter the watch's last
   reading.
2. **Levels from thresholds**, pure and tested at each boundary:
   - CPU and GPU: Open Record's share is the figure; the level follows
     how busy the whole computer is (all cores; the busiest GPU
     engine), high from 85 %, very high from 95 %. A computer busy with
     other work starves the outputs as much as Open Record would.
   - Memory: Open Record's memory is the figure; the level follows the
     share of the computer's memory in use, high from 90 %, very high
     from 95 %.
   - Encoder: high from 85 % of its load, very high from 95 %.
   - Dropped frames: the count since the outputs started is the
     figure; the level follows whether it rises from one read to the
     next (high), and by more than 1 % of that interval's frames (very
     high). A cumulative count would otherwise stay coloured for the
     rest of the session.
   - Disk: the level of the recorder's watch (low, under the stop
     level), so it follows the limits the user set and never disagrees
     with the line under Record.
   A figure not measured, a priming sample and stopped sampling are
   quiet.
3. **How a level shows.** Normal figures stay muted. A high figure is
   in full text over a 2 px amber line; a very high one in error text
   (4.5:1 on every surface, `tokens/contrast.rs`) over a red line. The
   lines are drawn out of the flow, so nothing moves. Colour is never
   the only sign: each figure has a tooltip with one sentence that says
   what it measures, how high it is and what to do, and the readout's
   accessible name gives every figure with its level in words
   ("CPU 12 %, high"), its accessible description every sentence.
4. **What fits.** The compact bar (under 1200 px) keeps CPU and RAM. A
   full bar keeps four figures, as before: idle, CPU, GPU, RAM and
   video memory; while the outputs report, dropped frames and the disk
   take the places of video memory and the GPU's engines (the encoder's
   load before the GPU's), which the Performance panel shows. Whatever
   a readout leaves out that is high is marked by a dot on its top
   right corner, a badge that takes no room. Its tooltip names what it
   marks in one short line ("Also high: GPU 100 %; disk 1023 MiB."),
   which fits the smallest window; the sentences stay in each figure's
   tooltip and in the accessible description. Dropped frames show only
   while recording or live, as the design had it.
5. **Texts are made per sample**, when the figures change, never while
   drawing; an unchanged sample redraws nothing.

## Options considered

- **Colour the figure's text amber.** The amber of the meters is only
  checked at 3:1 against the panels; 11 px text needs 4.5:1. Rejected
  for a line under the figure, and error text for very high.
- **One tooltip on the whole readout.** The bubble is one line; the
  sentences of five figures do not fit a 926 px window (one sentence
  alone measured 818 px wide with the test fonts). Each figure has its
  own, and the badge's names what is left out, with its figure.
- **A fifth figure in the full bar.** Measured in the headless test:
  the readout grew from 344 to 416 px and the bar ran 20 px past a
  1200 px window with a stream and a recording running. Rejected for
  the four-figure rule.
- **Show the GPU's overall load as the encoder's.** It mixes the
  composition and the encoder; a high figure would send the user to
  the wrong setting. Left as a dash until an adapter reads the encode
  engine.
- **A second set of disk thresholds in the UI.** It could disagree
  with the watch that stops the recording; rejected.

## Consequences

- The composition root wires an `OutputMeters` adapter; until it does,
  the outputs' indicators never show and the four resource figures
  behave as before, with their levels and tooltips.
- A keyboard user reaches the figures' sentences through the
  readout's accessible description and the Performance panel it opens;
  the per-figure tooltips follow the pointer only.
- The thresholds are proposals, to be checked against real sessions
  with dropped frames (`TASK.md` 13).

## Not done here

- The adapter in `apps/desktop` (owned by another lane at the time):
  free space from `SpaceWatchedRecorder::free_space`, dropped frames
  from the program canvas's `PacingMeter`, no encoder load.
- An encoder engine load reading (NVENC or the Video Encode engine of
  the Windows GPU counters).
- The outputs' figures in the Performance panel's Output section.

## Verification

- Unit tests of each threshold's boundaries, of the dropped frames'
  rise and share, of the disk's levels, of priming and stopped
  sampling, of the figures each bar keeps and of the sentences.
- Headless GPUI tests (nothing on screen): each indicator drawn with
  its level while a recording runs, left out while nothing runs, the
  tooltip of every figure and of the badge above it and inside the
  window at 926 and 1200 px, the badge of the compact bar, and the bar
  fitting with a recording at 99:59:59, a
  stream on two channels (one failed) and every indicator in alarm at
  926, 1199, 1200, 1279, 1280, 1359, 1360 and 1440 px.
- Not verified: anything on screen, a real adapter, Linux and macOS.
