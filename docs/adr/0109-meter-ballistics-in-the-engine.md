# ADR-0109: Meter ballistics in the engine

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.1q (track isolation, solo monitoring and
  real-time stereo meters) and 6.5 (stereo meters, peak hold, clipping
  indicator). Code in `crates/application/src/ports/audio_meters.rs`
  (`AudioMeterLevels`, `MeterLevels`, the timing constants),
  `crates/audio/src/meters/levels.rs` (the ballistics and
  `MeterLevelsReader`), `crates/audio/src/meters.rs` (`MeterBank::write`),
  `crates/audio/src/engine.rs` (`AudioEngine::meter_levels`) and
  `apps/desktop/src/sound.rs` (`AppAudio::meter_levels`), drawn by
  `crates/ui/src/views/production/mixer/meter.rs` (`StripMeter`) through
  `AudioServices::levels`. Tests in
  `crates/audio/src/meters/levels.rs`,
  `crates/audio/tests/meter_levels_solo.rs`,
  `crates/ui/src/views/production/mixer/meter.rs` and
  `crates/ui/src/views/production/mixer/tests.rs`. Builds on
  [ADR-0019](0019-real-time-audio-engine-and-threading.md) (the mixer
  thread and its real-time rules),
  [ADR-0021](0021-audio-routing-model-and-graph-engine.md) (meters per
  node, solo) and [ADR-0074](0074-audio-in-the-app.md) (the mixer strips).
- **Supersedes / superseded by:** none

## Context

The engine's meters (`AudioMeterSource`) report, per read, the highest
sample, the RMS and the count of samples at full scale since the
previous read of the same reader. The mixer strips turn that into what
they draw (`crates/ui/src/views/production/mixer/meter.rs`): a bar that
falls back at 24 dB/s, a hold mark kept 1.5 s, and a clipping indicator
that stays lit until pressed. That works, but:

- the ballistics advance by the time of a UI tick, so what a strip shows
  depends on how often the UI reads, and a read that comes late merges
  two ticks into one;
- the RMS covers whatever span lay between two reads, not a fixed
  window;
- the clip latch lives in one view: another reader (a second window, a
  remote control, a test) does not see it, and cannot clear it.

## Decision

The engine runs the ballistics itself, on the mixer thread, in sample
time, for every metered node (inputs, buses, tracks, destination mixes,
post-fader), per channel, in the same write that already feeds
`AudioMeterSource`:

- **peak**: rises at once to the block's highest sample and falls at
  `METER_FALL_DB_PER_SECOND` (24 dB/s, 0.24 dB per 10 ms block);
- **peak hold**: stays at the highest peak for `METER_HOLD_SECONDS`
  (1.5 s, 150 blocks), then falls at the same rate, never under the peak;
  only the part of a block past the hold time falls;
- **RMS**: one-pole mean square per block with a time constant of
  `METER_RMS_SECONDS` (300 ms); a steady sine reads its amplitude over √2;
- **clip latch**: one bit per channel, set when a sample's magnitude is
  1.0 or more (an infinite sample counts, NaN is skipped), cleared only by
  a reader.

Levels under -200 dBFS are negative infinity, so a falling level reaches
silence in finite time and no denormal is carried.

The state lives in the existing `MeterSlot` atomics (the mixer is the
only writer of the ballistics; a reader only stores 0 to the clip latch)
and is reset when the slot is given a new target. Nothing is allocated,
locked or logged; the `no_alloc` test renders its meters armed.

The new port `AudioMeterLevels` reads it: `levels(&mut Vec<MeterLevels>)`
gives the state at the end of the last block, the same for every reader;
`clear_clip(target)` and `clear_all_clips()` put indicators out for
every reader. `AudioMeterSource` and `MeterReading` stay as they are
(the UI uses them).

Solo is unchanged: it stays after-fader listen at unity on Monitor buses
(ADR-0021, `audio_plan::apply_solo`), not solo-in-place, and never
changes a recorded track, the streaming mix or a destination mix.

## Consequences

- The engine is the reference for meter timing. The mixer's
  `AudioServices` carries `levels: Arc<dyn AudioMeterLevels>`
  (`NoMeterLevels` without an engine; `AppAudio::meter_levels` in the
  app), and each strip's `StripMeter` draws the engine's peak, hold, RMS
  and clip as given, keeping only its quantisation to quarter-decibel
  steps from -60 dBFS: the peak in a lighter shade behind the solid RMS,
  the hold mark over both. The UI runs no ballistics of its own.
- A strip whose target is not in the levels (no engine yet, a node the
  engine stopped metering) draws an empty, unlit meter. A target whose
  block count has not moved for 15 meter ticks (half a second) is no
  longer rendered: its bars drop to the floor and its clip latch still
  shows.
- **The stale rule is one rule for every view that draws these levels.**
  `STALE_TICKS` (15) in `crates/ui/src/views/production/mixer/meter.rs`
  is the only copy of the number, and `Freshness` there applies it: a
  reading is live until its block count has stood still for
  `STALE_TICKS` ticks of `METER_PERIOD` (33.3 ms), 0.5 s in all, and
  live again as soon as the count moves. The mixer strips
  (`StripMeter`) and the patchbay's link activity
  (`patchbay/meters.rs`, `LinkLevels`) both use it, so a node the
  engine stopped rendering neither keeps a strip's bars up nor keeps
  its links lit at the last level. A view added later that draws these
  levels uses `Freshness` too. The rule is a reader's: the port
  (`MeterLevels::blocks`) only says that a count that stops moving means
  the node is no longer rendered.
- Pressing a strip's clipping indicator (pointer or keyboard) calls
  `clear_clip` with the strip's target, on the UI thread (a few atomic
  stores), and puts the indicator out at once; the next read shows the
  engine's latch, lit again if a block clipped since.
- Two channels of one reading may come from consecutive blocks (10 ms
  apart): the slot is not a snapshot. For a meter this is invisible.
- A clear races a block that clips at the same time: the latch may light
  again at once, which is what the user should see.
- `AudioServices::meters` (`AudioMeterSource`) stays for readers that
  keep their own ballistics; the mixer no longer reads it.

## Evidence

- Unit tests (`meters/levels.rs`): sines read their peak and RMS within
  0.01 dB on each channel; a silent channel stays at negative infinity
  next to one over full scale, and only the loud one latches; the hold
  stays 150 blocks then falls 0.24 dB per block, within 0.001 dB; a
  higher peak restarts the hold; the latch survives 500 quiet blocks and
  reads, is cleared per target and for all; a reused slot starts from
  silence; infinite and NaN samples leave the levels finite.
- Offline engine (`tests/meter_levels_solo.rs`): every node kind reads
  the levels of its signal; a +8 dB input latches its input, track,
  Master and destination meters and not the others, with the hold's
  schedule measured from the last loud block; soloing an input, then a
  track and the Master bus, then letting go leaves every recorded track,
  the streaming mix and a destination mix bit-identical tap frame by tap
  frame over 260 blocks while the Monitor bus hears only the soloed
  nodes.
- Headless UI (`mixer/meter.rs`, `mixer/tests.rs`, 1440 x 900 GPUI
  test window, a fake `AudioMeterLevels`): peak, hold and RMS land in
  the strip as given and stay put while the levels do (no fall in the
  UI); a lower level shows at once; frozen block counts drop the bars
  after 15 ticks (`the_stale_rule_is_half_a_second_of_meter_ticks` ties
  `STALE_TICKS` times `METER_PERIOD` to 0.5 s); the patchbay's links go
  out after the same 15 ticks of a frozen count and light again when it
  moves (`patchbay/meters.rs`,
  `links_go_out_when_the_engine_stops_rendering_by_the_strips_rule`); a
  click and Enter on the indicator each clear the
  engine latch of exactly that strip's target; a folded mixer reads
  nothing. `tests/tests/ui_mixer_meters.rs` checks that every render of
  moving levels allocates the same.
- Not verified: real devices, the strips on screen, the composition
  root's wiring beyond compiling.
