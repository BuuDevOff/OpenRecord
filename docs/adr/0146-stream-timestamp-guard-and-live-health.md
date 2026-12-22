# ADR-0146: Guard the stream's timestamps and report the live stream's health

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.6 (timestamp validation), 9.7 (isolate slow or
  failed destinations, report congestion and dropped frames); ADR-0023
  (per-destination lanes and the congestion policy), ADR-0072 and
  ADR-0090 (Go Live on the program pipeline, shared with the
  recording), ADR-0100 (timestamp guard before muxing), ADR-0132 (live
  pacing counters).
- **Code:** `crates/application/src/services/program_output/stream_branch.rs`
  (`StreamBranch`, `StreamHealth`), `ProgramOutputs::stream_health`,
  `crates/application/src/ports/live.rs` (`LiveHealth`,
  `GoLive::health`), `crates/application/src/services/live.rs`,
  `crates/ui/src/views/production/stream_health.rs`.
- **Supersedes / superseded by:** none

## Context

ADR-0100 put a timestamp guard in front of each recording's writer. The
stream had none: the fan-out pushed every encoder packet to every
destination, and each destination's lane refused a packet whose time
went backwards (counted as `rejected` in its counters), then sent the
pictures that referenced it, which a viewer's decoder cannot draw. A
rejected video packet also never asked the encoder for a keyframe
(ADR-0100, consequences), so the damage lasted up to the encoder's own
next keyframe.

The Production view showed each destination's status from
`StreamStatusPort`: connecting, live with its bitrate, congested with
the frames its queue dropped, reconnecting with the attempt and the
reason, failed. What happens before the fan-out, the same for every
destination, was not shown while live: the frames the program lost
between the capture and the encoder (`frames_lost_so_far`, ADR-0132)
and packets with bad timestamps. Both cost every destination alike, so
they belong to the stream, not to one channel's row.

The owner decided that Record and Go Live share the stream's encoder
(ADR-0090); nothing here adds an encoder.

## Decision

1. **The fan-out guards the stream's packets once, before any
   destination.** The stream's branch of the fan-out holds its own
   `TimestampGuard` with the default bounds (video track 0, the
   streamed audio track 1). A rejected packet is not pushed; after a
   rejected video packet the pictures up to the next keyframe are not
   pushed either, and the fan-out asks the encoder for a keyframe at
   once, through the request it already uses for a destination that
   goes live. The stream's guard is apart from the recording's: the
   recording's times are shifted to its own start, and either output
   can join or leave the pipeline alone. The guard's report is final
   when the stream leaves the fan-out, and logged then when not clean.
2. **`ProgramOutputs::stream_health`** returns, while a stream runs,
   the guard's report and the pipeline's lost frames since the stream
   joined it. It never waits: it tries the outputs' lock and, while a
   start, a stop or a rate switch holds it, returns the value it read
   last.
3. **`GoLive::health`**, a new method with a default (`None`), returns
   `LiveHealth`: frames lost, packets left out, time jumps and drift
   episodes. Implementations that cannot tell, such as the UI's test
   fakes, need no change. `LiveService` answers it while live. The
   application wires nothing new: the app's `services.live` already is
   the `LiveService`.
4. **The Production view adds it to the stream's summary.** The chip
   keeps its text and width; its accessible name gains a sentence such
   as "the program lost 4 frames", and its dot turns amber, unless a
   failed channel keeps it red, while a count rose since the read
   before. Each channel's row keeps its own congestion, drops and
   reconnections.

## Options considered

### Option A: a guard in each destination's lane

- Pros: no change to the fan-out.
- Cons: the same verdict made once per destination; a lane cannot ask
  the encoder for a keyframe without going through the sink's request
  anyway; the counts land in each channel's counters although every
  channel saw the same packets.

### Option B: one guard in the fan-out (chosen)

- Pros: one verdict for every destination; the keyframe request is at
  hand; the lanes never see a time that does not move forward.
- Cons: a packet the guard rejects is lost to every destination, also
  to one whose lane would have coped. No lane accepted such a packet
  before either.

### Option C: change `LiveStatus::Live`

- Pros: one read gives everything.
- Cons: `LiveStatus` is a port item the UI already matches on; a new
  field breaks every match and every fake. A defaulted method is
  additive.

## Consequences

- A repeated or backward stream timestamp costs viewers at most the
  pictures until the keyframe asked for at once, not until the
  encoder's own next one.
- The Production view shows the program side of a running stream in
  the summary's accessible name and its dot; the time jumps and drift
  are reported, not acted on.
- `FanOutReport::streamed` keeps its documentation ("offered"); a packet
  the stream's guard left out is no longer counted there.
- Not done: the stream ending when every destination failed for good
  (TASK.md 7.7) is not decided here, and the health was not looked at
  on screen nor read with NVENC (the hand-run `program_live` test reads
  it).

## Compliance and license notes

No new dependency.

## References

- ADR-0023, ADR-0072, ADR-0090, ADR-0100, ADR-0132.
