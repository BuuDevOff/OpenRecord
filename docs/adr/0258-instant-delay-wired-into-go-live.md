# ADR-0258: Instant Delay wired into Go Live

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 17.3e (activation, free space, crash sweep),
  17.4c (lanes fed by a cursor), 17.5 (controller and scheduler), 17.10a
  (quick control); ADR-0089 (proposed), ADR-0212 (packet store),
  ADR-0223 (ring file), ADR-0225 (saved delay), ADR-0230 (controller),
  ADR-0231 (lanes fed by a cursor), ADR-0236 (store hook and quick
  control), ADR-0242 (ring folder). Specification:
  [`docs/architecture/instant-delay.md`](../architecture/instant-delay.md)
  § 3.6, § 6.1, § 11 and § 12.
- **Code:** `crates/application/src/services/live/delay.rs`
  (`InstantDelay`), `live/delay/pumps.rs` (`DelayPumps`), the
  `DelayStorage` port in `crates/application/src/ports/packet_store.rs`,
  `LiveService::with_delay` and `LiveService::start_stream` in
  `crates/application/src/services/live.rs`,
  `apps/desktop/src/instant_delay.rs` (`RingStorage`, `compose`); tests
  in `live/delay/tests.rs`, `live/delay/pumps/tests.rs`,
  `live/delay_tests.rs` and `apps/desktop/src/instant_delay_tests.rs`.

## Context

The pieces of Instant Delay were built and tested apart: the packet
store and its dormant hook, the ring file with its free-space check,
the output timeline, `CursorFeed` and `StreamingService::start_fed`, the
controller, the settings page with its saved target, and the quick
control with its port. The shipped app used none of them: nothing set
the hook on the program outputs, nothing made a ring file, no stream
was fed from the store, and the quick control had no Instant Delay to
drive. The controller drives a `DelayLane`, and no `DelayLane` over a
streaming lane exists: only `CursorFeed` feeds a real lane.

## Decision

**One delay per stream, fed by cursors.** The delay a stream gets is
the saved target of the Instant Delay settings (ADR-0225), read at Go
Live. With a target set, `LiveService` starts the stream with every
destination handed over to a cursor (`start_fed`, the relay's lane
too), then calls `InstantDelay::start_delayed` with the stream's rates.
That sizes the medium, takes a `Holder::Delay` hold on the hook (the
store wakes, its writer starts and the pipeline's tap begins an epoch
and asks for a keyframe) and starts one scheduler thread,
`openrecord-delay-scheduler`. With no target, the stream starts as
before (`start_routed`) and nothing of the delay runs.

**The scheduler.** Every 5 ms the thread calls `DelayPumps::step` with
the media clock the capture stamps frames on: one `CursorFeed` per
destination, made once the stream's first stored keyframe (at or after
the store's position at the start) is the delay old. Each feed's first
splice is therefore at a keyframe captured after the start and at least
the delay ago, never at older content of the same encoder session. A
cursor opened with the delay at the start keeps that content in the
store until the feeds' cursors do. A step never waits: the lanes queue
or drop as before (ADR-0231).

**Activation and its refusal.** Setting a delay (the quick control or
Settings) checks the storage through the new `DelayStorage` port: the
folder the user chose or the default, the ring file's estimate at the
highest rate a stream takes (12 Mbit/s of video, four AAC tracks), and
the free space against the disk-space levels of the preferences.
Nothing is created; a refusal is a sentence for the screen, never a
path. Go Live checks again, at the stream's bitrate cap, before the
pipeline starts or any destination connects, so a full disk refuses the
start without a connection a platform would see drop. Right after the
start the ring file is made for the stream's own rates
(`FsDelayRing::activate`, which removes a crash's rings, checks the
space again and preallocates the file); when it cannot be made the
stream is stopped and Go Live fails with the sentence. When the stream
stops, the thread is joined, the cursors close and the hold is dropped:
the store lets go of the medium and the ring file is deleted.

**Dormant at start-up.** The composition root calls
`instant_delay::compose` once: it removes the rings a crash left in the
chosen and the default folder (a folder read), gives the views the
`DelayFolderService` and the Instant Delay, and sets the dormant hook
on the program outputs, which costs the fan-out one atomic load per
packet. No thread, no memory of the store and no file exist until a
stream starts with a delay set.

**What the quick control reads.** `Armed` with the protection
requested while a delay is set and no stream runs; `Priming` with the
time left to build once the stream started; `Delayed` and protected
only once every destination's feed spliced at a keyframe the delay old;
`Failed` when the stream's tracks cannot be timed or its encoder session
ended (nothing is sent then), or when a feed played everything stored
and the next content is 2 s overdue: the store stopped receiving, and
the lane is suspended until the stream stops. The storage health follows
the feeds' gaps, overruns, damaged records and store failures.

**Fixed while live.** The settings are read once, when Go Live begins,
for every canvas and every destination (`InstantDelay::begin`). From
then on a change of the delay, Return to live, or a delay asked while a
stream runs, or starts, without one is refused in words; emergency
protection is refused in words. The delay in force asked again (the
"last delay on" shortcut) changes nothing and is not refused. The controller of ADR-0230 does those
once a `DelayLane` over a streaming lane exists.

## Consequences

- A user who sets a delay and goes live gets every destination delayed
  from the first frame, in stored order, with timestamps that only
  grow; the ring file lives only while the stream does.
- The first keyframe after the start must be the delay old before
  anything is sent: the destinations are connected and silent for the
  delay plus up to one GOP. No filler plays meanwhile (no slate or
  Replay Loop is wired).
- The ring file is sized for the encoder's target bitrate plus a VBV of
  two seconds; a variable-rate encoder that runs above it makes the
  store push out old content, which the feeds see as overruns and the
  readout as degraded storage.
- `command` saves the preferences and reads free space on the caller's
  thread, which for the quick control is the UI's.
- The Save of the Settings page writes the target without the storage
  check; the check comes at Go Live. The page says the saved delay
  applies from the next Go Live and stays the same while the stream
  runs.
- Per-destination delays, Competitive Protection, the leak guard in
  front of the lanes, the slate, the stop choices of § 13 and the low
  free-space warning on screen are not wired.

## Alternatives considered

- **Driving the controller now.** It would need a `DelayLane` that maps
  its segments onto the output timeline and a streaming lane; writing
  it untested against a real lane risked a leak. The feeds already
  release at or after the delay against a loopback RTMP server.
- **Waking the store when the delay is set.** The ring file would exist
  while no stream runs and the store would hold content captured before
  Go Live, which a feed could send. The store wakes at Go Live instead.
- **Making the ring file before the stream starts.** Its size would rest
  on a guess of the bitrate; made right after the start, it is sized for
  the encoder's own rate, and nothing reaches a lane meanwhile.

## Verification

- `live/delay/pumps/tests.rs`: a real store and fake lanes with a
  strict DTS check on a simulated clock: nothing is sent before the
  delay is built, every packet leaves at least the delay after its
  capture, the readout goes from Priming (time left only shrinking) to
  Delayed and protected, nothing stored before the start is sent, and
  tracks a lane cannot time read as failed with nothing sent.
- `live/delay/tests.rs`: counting fakes of the storage, the writer and
  the scheduler threads: nothing made by a new Instant Delay or by
  setting a delay, the target saved and read back (also from Settings),
  a refusal in words saves nothing, a large drop asks first, a delayed
  stream makes one medium and two threads and lets them go at its end
  (twice), a failed medium or scheduler leaves nothing running.
- `live/delay_tests.rs`: `LiveService` on the fake pipeline and
  transport with a manual clock: nothing reaches the destination for
  the first half second, then frames from a keyframe, never newer than
  the delay; the store sleeps again at Stop; too little space refuses Go
  Live before any connection or pipeline; a ring file that cannot be
  made after the start stops the stream and says why; a channel stopped
  and started again while delayed restarts at a stored keyframe, never
  newer than the delay; without a delay the stream is live at once.
- `apps/desktop/src/instant_delay_tests.rs`: the composition starts no
  writer or scheduler thread, makes no file and no store, removes a
  crash's ring and keeps the user's file, and gives the views the
  folder and the Instant Delay; the ring file appears in the chosen
  folder only while delayed and is deleted at the end; too little space
  is refused in words that hold no path, at the command and at Go Live.

Not verified: a real platform's ingest, NVENC or any hardware encoder,
the shipped app on screen, the ring file's I/O under a live stream on a
loaded machine, and timing beyond the tests' waits.
