# ADR-0479: A stop waits for nothing it can be told

- **Status:** Proposed
- **Date:** 2027-01-01
- **Authors:** BuuDevOff
- **Related:** ADR-0019 (the audio engine and its threads), ADR-0020
  (sound cut at the last picture), ADR-0022 (tracks), ADR-0013 (durable
  checkpoints).
- **Code:** `run_mixer`, the tap pump and `shutdown` in
  `crates/audio/src/engine.rs`; `ProgramPipeline::stop`, `StageEnds` and
  `STOP_POLL` in `crates/application/src/services/program_output.rs`;
  the stop of the pipeline in
  `crates/application/src/services/recording.rs`.
- **Tests:** `a_block_reaches_its_tap_without_waiting_for_the_pumps_period`
  in `crates/audio/tests/tap_wake.rs`; the recordings read back in
  `apps/desktop/src/recording/sound_tests.rs`.

## Context

A recording ends with the sound up to its last picture. The engine mixes
a block of 10 ms once its end is 30 ms old, so that every device has
delivered it; that wait belongs to the sound and is not touched here.
After it, three waits were only periods:

- the thread that hands mixed blocks to the tracks slept 10 ms between
  two looks at its queue, so a block waited up to 10 ms after it was
  mixed;
- the stop looked every 5 ms whether the stages had ended, twice in a
  row (the pipeline, then the file), and every 10 ms for a recording on a
  pipeline of its own.

And what a stop waited for was not in the log.

## Decision

1. The mixer wakes the thread of the taps after each block. That thread
   still wakes by itself at its period: a tap added, removed or closed is
   seen as before, and a wake that is lost costs one period.
2. Stopping the engine wakes that thread before joining it.
3. A stop looks every millisecond whether its stages have ended.
4. A stop writes in the log when the capture, the canvas, the encoder,
   the fan-out and the sound were each seen finished, how long the file
   took to drain, and how long the finished file took to write.

## Consequences

- A stop is shorter by the part of those periods it used to fall in;
  measured figures are in `docs/benchmarks/obs-2027-01-01-mem/`.
- The file is the same: same cut, same tracks, same durations, same
  checkpoints and the same syncs to the disk.
- Blocks reach the encoders of a recording and of a stream up to 10 ms
  sooner, all the time.
- The thread of the taps is woken a hundred times a second instead of
  waking itself a hundred times a second.
- During a stop, the stopping thread wakes every millisecond for a few
  tens of milliseconds.

## Alternatives considered

- A shorter wait of the engine before it mixes a block: it would take
  from the margin the devices have to deliver, and sound could be lost.
- Fewer syncs to the disk when the file is finished: the file would be
  ready sooner and be less sure after a power cut.
- A channel that the stop waits on instead of looking: the four stages
  are threads of different kinds, and a millisecond is below what is
  measured.
