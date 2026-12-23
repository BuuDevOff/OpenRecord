# ADR-0300: The delay taken on, changed and let go while the stream runs

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 17.2c, 17.2d, 17.5b to 17.5e, 17.6b, 17.6c; ADR-0089 (stream
  delay), ADR-0121 (replay buffer), ADR-0212 (packet store), ADR-0213
  (output timeline), ADR-0223 (ring file), ADR-0224 (leak guard,
  fallback, slate), ADR-0230 (controller), ADR-0231 (lanes fed by a
  cursor), ADR-0258 (Go Live), ADR-0282 (guard and plan in Go Live).
  Specification:
  [`docs/architecture/instant-delay.md`](../architecture/instant-delay.md)
  § 6, § 8 and § 13.
- **Code:** `crates/application/src/services/live/delay.rs`
  (`InstantDelay`), `live/delay/change.rs`, `live/delay/pumps.rs`
  (`DelayPumps`), `live/delay/lane.rs` (`StreamLane`),
  `live/delay/clip.rs` (`ClipSpan`, `ClipSaver`), `live/ending.rs`,
  `services/streaming/cursor_lane.rs` (`LiveLane`),
  `services/delay_timeline/output.rs` (`OutputTimeline::after`),
  `services/packet_store.rs` (`StoreWriter::move_to`),
  `services/packet_store/hook.rs` (`StoreHook::refit`),
  `ports/live.rs` (`GoLive::stop_delayed`), `ports/instant_delay.rs`,
  `apps/desktop/src/delay_clips.rs`,
  `crates/ui/src/views/production/delay_control.rs`.
- **Supersedes / superseded by:** none. Replaces, in ADR-0258, "Fixed
  while live" and the `CursorFeed` behind Go Live, and in ADR-0282 the
  `ProtectedLane` and its rule that every fault suspends the lane.

## Context

ADR-0258 put Instant Delay in the app with one delay per stream, read at
Go Live: a change while live was refused in words. The controller of
ADR-0230 did everything the specification asks for (activation, raise,
skip, catch-up, return to live, the four stops) and drove no real lane,
because none existed: only `CursorFeed` fed one, and it plays one delay
from a stored keyframe and nothing else. Four things were missing: a lane
under the controller, a way to take a lane from the producers while it
streams, storage that grows with the delay, and a stop that waits.

## Decision

**One controller per delayed destination.** `DelayPumps` runs a
`DelayController` over the shared store for each lane, every 5 ms on the
scheduler's one thread. `CursorFeed` no longer runs in the app.
Commands go through each controller's mailbox, so the latest target wins
and nothing blocks. A lane that connected again tells its controller,
which seeks a stored keyframe at least the target old: the target, not
the delay it had, so reconnections never add up to a longer delay.

**The lane under the controller.** `StreamLane` holds the leak guard and
the output timeline of one connection. Every packet passes the guard,
which reads the media clock itself and the capture time the store holds,
never the controller's word for either. A stream that starts delayed is
guarded from before anything stored: nothing of it was public. The audio
that covers a splice is read back from the store and sent after the
keyframe. The slate plays when one is given.

**A lane taken over while it streams.** `StreamingService::start_fed`
hands back every lane, the ones the producers feed included. A delay
asked while live takes them over under the queue's lock: the producers'
packets are left out from that moment, and the lane says the last times
it was given, which the output timeline goes on after. The connection
stays. The protection boundary is the media clock read after the lanes
were taken, so nothing captured since was sent. A stream whose channels
stream other canvases refuses a delay in words: the program's store does
not hold their content.

**Storage that moves.** `StoreWriter::move_to` moves the store onto
another medium while it runs: the writer copies what is held a few
megabytes at a time between two looks at its queue, at the same
positions, then reads and writes go to the new medium. No cursor,
keyframe or epoch changes. A raise past what the storage holds checks the
free space, makes a larger ring file and moves; the old file goes with
its last reader. A refusal leaves the delay as it was. The file is made
without the lock the readouts and the stops take, and the interface sends
its commands from the background executor, one after the other: a disk that
slept keeps neither the window nor the end of the stream waiting. What the
old file cannot read any more is left as a hole in the new one. When the
new one refuses what is copied to it, the store stays on the old one, the
readout says its storage failed, and the delay asked again makes another.

**Faults follow the fallback order.** A gap, a damaged record, a new
encoder session or a store that stopped receiving plays content already
broadcast (the controller's Replay Loop) while the protection lets some
out, then the slate, then nothing. ADR-0282 suspended the lane at once,
since its path could play neither. Never live, as before.

**A slate for the stream.** When a stream is first delayed, the program
encodes its slate on a thread of its own, with a second encoder opened
with the settings of the one that runs; the program's own converter
brings the picture to it, so an encoder that takes GPU frames gets one
too (`ProgramLauncher::slate`, `prepare_slate_video_through`). The lane
takes it once it is ready and plays it only when its codec records are
the connection's: no sequence header changes in mid-connection.

**One store for the replay buffer too.** On the program's pipeline the
replay buffer is a cursor of the store the pipeline writes
(`ReplayBuffer::begin_shared`). It holds the store awake, in memory of
its cap's size; while a delay runs, on the delay's storage, long enough
for both. The recorded audio tracks the stream does not carry come after
the stream's in the store and are stored only while the replay holds it;
a delayed lane never carries them. Its window is counted on the capture
clock, so the time a recording was paused counts too. A delay taken on
while live finds the replay's content and fills with it.

**What the viewers do not see.** A skip and a stop can keep what they
leave out. The scheduler opens a cursor before the controller lets go of
the span, and hands the span to a `ClipSaver`. The app writes it on a
thread of its own through the replay's saver: the free-space check, the
emergency reserve, the recovery journal, a file `Delayed <date> <time>`
in the recordings folder, in the container chosen for recordings or in
MP4 when that one does not take the stream's codecs. It is read as it is
written, so twenty minutes take no more memory than a packet. The window
says how it ended and the exit waits for it.

**Stops.** The control's End stream stops at once, as before, whatever
waits. `GoLive::stop_delayed` adds the other two, for the stream or one
channel: play out what was captured before the command, with a
countdown, then end on its own; or stop now and save the rest. Channels
that stream live stop at the command. Stopping again while it plays out
ends it at once, or saves what is left. The stream that played out is
ended by the next read of the status, on a thread of its own, as a lost
one is.

**In the interface.** The quick control's menu, while a stream is
delayed, has two switches (lower little by little; save what is skipped)
and the two stops, for the stream and for each channel when several are
delayed. Both are entries of the menu already there: the bar gets no new
button. A lowering that is a large drop asks first when the setting says
so, a return to live included. The two switches are kept for the
session.

## Consequences

- A delay is added, raised, lowered and removed on the same connection,
  encoder and pipeline.
- Once a stream was delayed, its lanes stay on the store until it ends,
  at most one group of frames behind live after a return to live.
- While a raise or an activation builds with nothing allowed to play
  (no content old enough, and a slate that could not be made or does not
  fit), the lane is silent and the platform may close the connection; the
  lane then reconnects and waits.
- The store's writer thread and hand-off now run whenever a recording or
  a stream does, for the replay buffer, where a lock and a copy on the
  fan-out's thread did the same work before. A burst that fills the
  hand-off leaves a gap in the replay instead of slowing the fan-out.
- The delay on the quick control is saved, as before: it is what the next
  stream starts with.
- While each channel has its own delay, the quick control only takes
  them all off; the delays themselves change in Settings, at the next Go
  Live.
- A fault now repeats what the viewers saw instead of freezing.

## Alternatives considered

- **Making the ring file for 20 minutes at every Go Live.** No move, but
  nearly 2 GB asked of a disk for a 30 s delay.
- **A second store for a raise.** Every cursor, held keyframe and
  replay window would have to be found again in it.
- **Giving the lane back to the producers after a return to live.** Its
  times are ahead of the encoder's by what played as filler: it would
  need a second mapping, for at most two seconds less latency.
- **A dialog on End stream asking what to do with the rest.** A stop
  that asks is a stop that waits: End stream must work at once.

## Verification

- `live/delay/pumps/tests.rs`: over a real store and lanes that refuse
  times going back: a raise fills with what was seen and loses no frame,
  a skip lands within one group and gives its span, a gradual decrease,
  a return to live and a new protection, twenty reconnections, a lane
  taken over with and without content stored, the stops, and every fault
  with nothing sent early.
- `live/delay/lane/tests.rs`, `live/delay/clip/tests.rs`,
  `live/delay_tests.rs` and `live/delay/tests.rs`: the covering audio,
  the slate looped and in place of a delay being built, the clip's
  content; Go Live on the fake pipeline
  with a delay taken on, raised, lowered and let go on one connection
  and one pipeline, finished, finished for one channel, and saved.
- `packet_store/tests/moving.rs` and `packet_store/hook/tests.rs`: the
  move to a larger and a smaller medium between packets, a medium that
  fails, and one store for both holders.
- `crates/streaming/tests/instant_delay_changes.rs`: a delay taken on,
  raised, lowered and let go on one RTMP connection to a loopback
  server, and a stream that finishes with its last frame.
- `replay_buffer/shared_tests.rs` and `program_output/replay_tests.rs`:
  the replay on the shared store, alone, beside a delay and across
  pipelines.
- `apps/desktop`: `recording::windows::slate` (rav1e and AAC give the
  slate the stream's own headers), `instant_delay_tests` (a raise moves to a larger ring
  file, every frame sent, no file left), `delay_clips` and
  `recording::replay` (the clip's file).
- `crates/ui`: `delay_control` (the menu, the switches, the stops).

Not verified: a real platform, how it treats a silent or repeating
stream, NVENC and its slate's headers, the shipped app on screen, a clip of a real twenty-minute
delay, and how viewers perceive a trimmed group.
