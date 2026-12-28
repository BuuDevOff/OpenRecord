# ADR-0408: Screenshots at the size of the canvas

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 8.7; ADR-0122 (screenshots are the preview's latest
  frame), ADR-0028 (the preview draws at the size of its view).
- **Code:** `ProgramPreview::picture` in
  `crates/application/src/ports/program.rs`; `ProgramPreviewService` in
  `crates/application/src/services/program_preview.rs`; `ScreenshotService`.

## Context

A screenshot was the latest frame of the preview, and the preview is drawn at
the size of its view to spare the graphics card. In a window of 1024 x 768 on a
Mac the file was 330 x 185 pixels. It changed with the window on every system.

## Decision

The preview port gains `picture()`: what the preview shows, drawn once at the
size of the canvas, 1920 x 1080. The preview's thread draws that one frame
instead of its next one, hands it over, and returns to the size of the view at
the following tick. The screenshot uses it.

The caller waits for one second at most, then takes the newest frame as before.

## Consequences

- A screenshot costs one full-size frame of the preview, and nothing between
  two screenshots.
- That frame is also the one shown for a tick; the view scales it.
- A screenshot still needs the preview to be drawn: with the window minimised
  there is none, and the app says so.

## Options considered

- **Always draw the preview at the size of the canvas**: more work for the
  graphics card in every frame, for a file saved now and then.
- **Take the frame of the recording**: there is none when nothing is recorded.
