# ADR-0220: An opt-in adaptive resource policy that never lowers a recording without leave

- **Status:** Proposed
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 13, "Implement opt-in adaptive resource
  policy; never silently degrade recording quality without configured
  policy" and "Implement bounded pools, texture reuse, zero-copy where
  supported, idle resource release and adaptive preview quality";
  ADR-0015 (resource monitoring), ADR-0034 (the preview stops while its
  canvas cannot be seen), ADR-0090 (one encoder for a recording and a
  stream, its rate switched), ADR-0095 (preview quality), ADR-0162
  (output meters).
- **Code:** `crates/application/src/services/adaptive_policy.rs`,
  `crates/application/src/services/program_output/stream_bitrate.rs`,
  `AdaptivePolicyPreferences` in `crates/application/src/ports/preferences.rs`,
  `crates/storage/src/preferences.rs` (format 17).

## Context

Open Record measures system CPU and GPU (ADR-0015), the video encoder's
load and the frames the program pipeline lost (ADR-0162), and each
stream destination's dropped frames and congestion. Nothing acts on
those figures: on a loaded machine the user has to lower the preview or
the stream by hand. `TASK.md` asks for a policy that adapts, only when
the user opts in, and never lowers a recording's quality silently.

A recording and a stream of the program share one encoder (ADR-0090):
the stream's rate control is in force while a stream runs. Lowering the
stream's bitrate while a recording runs lowers the recording's bitrate
too. A policy that only "lowers the stream" would therefore degrade the
recording without saying so.

## Decision

**Preference.** `AdaptivePolicyPreferences` holds `enabled` (off by
default), `may_lower_recording` (off by default) and
`stream_floor_percent`, the lowest share of the stream's configured
bitrate the policy may reach (25 to 100, 50 by default). The
preferences store gains `adaptive_policy` and `save_adaptive_policy` as
default methods (a store that does not keep it reads it as off), and
`preferences.json` format 17 keeps it as `adaptive_policy`, `null`
until changed. A floor out of bounds is refused, and makes a file
corrupt.

**Decisions apart from actions.** `AdaptivePolicy` holds no thread and
no clock. It reads a `LoadReading` (system CPU, busiest GPU engine,
encoder load, the running totals of lost frames and of destination
drops, and whether a destination is congested), built with
`LoadReading::from_samples` from a `ResourceSnapshot`, an
`OutputSnapshot` and the destinations' statuses, together with which
outputs run (`OutputsNow`). A reading is:

- loaded when CPU is at or above 90 %, the GPU or the encoder at or
  above 95 %, a running total of lost or dropped frames grew, or a
  destination is congested;
- eased when every figure measured is below 70 % CPU or 75 % GPU and
  encoder, and nothing was lost;
- steady in between, which restarts both counts;
- unknown when nothing was measured, which neither counts nor restarts
  anything.

These limits are the policy's own choices, not measured properties of a
machine. A total that went down (a new output) is a new baseline, not a
loss.

After three loaded readings in a row it takes one step down, cheapest
for the user first: the preview's level (Full, Reduced, Lowest, that is
at most 3/4 and 1/2 of its size on each side) while the preview is
drawn, then the stream's bitrate by 15 % of its configured value down
to the floor. After ten eased readings in a row it takes one step up,
the stream first, then the preview. Three loaded readings at about one a
second lower within seconds; ten eased ones make it slower to raise, so
it does not swing.

**The recording.** The stream's bitrate is lowered only while no
recording runs, unless `may_lower_recording` is set. When a recording
joins a stream the policy lowered without that leave,
`ProgramOutputs::start_recording` first switches the encoder back to
the stream's configured bitrate and waits for the switch, under the
same lock, before attaching the recording; if the encoder does not
switch back, the recording does not start rather than record at the
lowered bitrate. The policy also restores the stream at its next
reading. Taking the leave back, or turning the policy off, restores at
once. No step changes a recording's own rate control: a recording alone
is never touched, with or without leave.

**Within the destinations' limits.** `ProgramOutputs::set_stream_percent`
asks the launcher for the stream's rate control with a lower
`max_kbps`, the path already used for the destinations' documented
limits, and refuses when the launcher does not lower it. It never goes
above the bitrate the stream started at, which already respects those
limits. A new stream starts at its configured bitrate.

**Announced and logged.** `AdaptiveRunner` applies each step through
`PreviewLoadControl` and `StreamRateControl`, logs it with numbers and
tags only, and hands it to an `AdaptiveAnnouncer`. `AdaptiveChange`
carries the step, the reason and whether a recording shares the
encoder, and gives an English sentence; the interface may word it in
the user's language from the same fields. A step that could not be
applied is taken back, logged as a warning and not announced.

**Idle resources.** Already in place and not changed here: the preview
stops while its canvas is covered, minimised, hidden, cloaked, on a
display that is off or in a locked session (ADR-0034, `TASK.md` 13.2d),
and stopping it closes the captures it opened; a switched-off canvas
preview opens no capture (ADR-0166); the program pipeline and its
capture stop when the last output leaves.

## Consequences

- The decisions and the stream's bitrate change are tested with fake
  monitors and fake pipelines: off by default nothing happens under any
  load; without leave no stream step is taken while a recording runs and
  a recording that joins a lowered stream starts after the switch back;
  steps go back up when the load falls.
- Not wired yet: the desktop has to sample the load about once a second
  on a background thread of its own (with its own `ResourceMonitor`,
  since percentages cover the time since that monitor's previous
  sample; `AdaptiveRunner::sample` takes one reading), implement
  `PreviewLoadControl` by calling `PreviewQuality::cap` with
  `PreviewQuality::for_level` on the UI thread (the cap is kept apart
  from the user's saved choice), show each announcement, and add the
  switch to Settings. The studio's program view draws at
  `PreviewQuality::drawn`; the preview stage still reads the user's
  choice alone, so its cap has no effect until it does too. Until then
  the policy does nothing in the app.
- The preview step lowers the preview's size, not its frame rate: the
  program preview's frame rate is fixed when it is built
  (`PreviewConfig::frame_rate`), and the `ProgramPreview` port has no way
  to change it while it runs.
- The stream layout handed to the destinations keeps the bitrate the
  stream started at; destinations that announce a bitrate in their
  metadata announce that one.
- Never run against a real encoder or a loaded machine: whether a 15 %
  step relieves a real encoder, and how a hardware encoder reacts to
  many rate switches, are not measured.
