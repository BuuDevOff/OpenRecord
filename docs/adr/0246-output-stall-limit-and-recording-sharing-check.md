# ADR-0246: The output stall limit, how outputs end, and when a recording shares the stream's encoder

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 7 (independent recording and stream
  encoder profiles, shared packets only for compatible destinations;
  output lifecycle, flush, cancellation, reconnect and error propagation
  without blocking unrelated outputs); ADR-0023 (stream lanes, which
  never wait), ADR-0072 (the program pipeline shared by Go Live and a
  recording), ADR-0090 (Record and Go Live on one encoder), ADR-0124
  (encoder profiles and the packet fan-out).
- **Code:** `crates/application/src/services/program_output.rs`
  (`RECORDING_STALL_LIMIT`, `ProgramOutputs::with_recording_stall`, the
  fan-out's send to a recording), `program_output/ended.rs`
  (`RecordingEnd::Stalled`), `crates/application/src/services/encoder_profiles.rs`
  (`PacketFanOut::with_stall_limit`, `VideoEncodeHub::with_stall_limit`,
  `OutputEnd`), `encoder_profiles/sharing.rs` (`recording_encode`,
  `RecordingVideo`, `SharingMismatch`).
- **Supersedes / superseded by:** amends the backpressure paragraph of
  ADR-0072 if accepted.

## Context

The stream never holds a recording back: a destination queues or drops
its own packets (ADR-0023). The reverse was not true. The program
pipeline's fan-out sent each packet to the recording's muxer with a
blocking send (ADR-0072), so a disk that stopped taking data (a USB
drive spinning up, an antivirus scan holding the file, a network share
that went away) held the fan-out, and with it every destination, for
as long as the disk stalled. Viewers saw a frozen stream for a fault of
the file. The encoder hub of ADR-0124 had the same rule for its
reliable outputs.

Outputs also ended without saying how: an output of the hub saw its
queue close whether the pictures had ended, the encoder had failed, or
the encode had been abandoned.

Finally, the owner chose (2026-12-21) that Record and Go Live together
use the stream's encoder (ADR-0090), but nothing said when a recording
can take the stream's packets: the app decides by backend alone (NVENC
shares, rav1e does not), and a recording that asks for another codec,
size or container would silently get the stream's.

## Decision

### 1. A recording holds a stream back for at most the stall limit

While a stream is attached to the program pipeline, the fan-out waits
for room in the recording's queue for at most `RECORDING_STALL_LIMIT`
(3 s; `ProgramOutputs::with_recording_stall` sets another). Past it the
recording is taken off the fan-out: its muxer writes what its queue
held and ends, `RecordingClock::ended` reads `RecordingEnd::Stalled`
("The recording stopped because its disk stopped taking data, so the
stream could go on; what was recorded was kept."), the recorder stops
it at once as it does for a write failure, and its report reads
`Failed`. The stream never notices beyond the wait.

A recording alone keeps waiting as long as its disk takes: holding it
back costs no other output, and the capture drops raw frames upstream
as before (ADR-0006). The limit bounds one wait, measured from the
moment the queue (64 packets in the app, about two seconds) is full, so
a disk must take nothing for about five seconds before the cut.

Three seconds was chosen between two harms: a longer wait freezes the
stream longer; a shorter one ends recordings on disks that merely
hiccup. A muxer slower than real time that never stops for the whole
limit is not cut off; it slows the stream instead, and the capture
drops frames. A rule over a sliding window would catch it and is left
for later.

### 2. The same rule for the encoder hub, and every output says how it ended

`PacketFanOut::with_stall_limit` and `VideoEncodeHub::with_stall_limit`
apply the rule to the hub's reliable outputs while another output
shares the encode; without a limit nothing changes. Every output reads
`OutputEnd` once its queue ended: `Finished` (the pictures ended and
the encoder's last packets were flushed to it), `Encoder(error)` (its
encoder failed: every output of that encode ends, no other encode is
touched), or `Stalled`. An output that leaves drops its receiver; a
send waiting on its queue returns at once, so leaving never holds the
others.

### 3. When a recording shares the stream's encoder

`recording_encode(stream, recording, switches_rate)` compares what a
recording asks for (`RecordingVideo`: its pictures, its container, the
codec, size and frame rate it fixes, `None` following the stream, and
its own rate) with the stream's `VideoProfile`. It shares when:

- it records the same pictures, and what it fixes equals the stream's;
- its container takes the stream's codec (the matrix of ADR-0070);
- its rate is the stream's, or the encoder switches rates while it runs
  (ADR-0090 section 1).

The GOP, preset and latency follow the stream. Otherwise it gets an
encoder of its own, `RecordingVideo::own_profile`, which the hub opens
apart, and every `SharingMismatch` is listed for the log and the user.

## Consequences

- A disk fault can no longer freeze a live stream for longer than the
  limit; a recording that stalls while live ends with its file kept and
  says why.
- A recording whose disk stalls while live is lost from the cut on,
  where it used to resume when the disk came back. Recording and
  streaming to one slow disk at once is the case that pays.
- The app does not yet call `recording_encode`; it still decides by
  backend. Until it does, a recording on the program pipeline takes the
  stream's codec and size whatever its settings ask (the desktop lane
  owns that wiring).
- No port changes: every item is new and additive in the services.

## Verification

- `program_output::stall_tests`: a writer blocked while live is cut off
  after the limit while the destination gets every frame, and the
  report is `Failed` with the packets in order; a recording alone is
  not cut off after four limits and writes every frame once its disk
  comes back.
- `crates/streaming/tests/live_pipeline.rs`: the same over loopback
  with the RTMP transport and an in-process RTMP server, fed in real
  time: every frame reaches the server on one connection, none dropped.
- `encoder_profiles` tests: a stalled reliable output cut off while a
  lossy one gets every packet; one alone waits past the limit; leaving
  frees a waiting offer; a flush gives held-back packets to every
  output; an encoder failure ends its own outputs only; the hub cuts a
  stalled recording off a shared encode.
- `encoder_profiles::sharing_tests`: sharing, a fixed-rate encoder, every
  mismatch listed, WebM refusing H.264, and the hub running one encoder
  for a sharing recording (the same bytes) and two otherwise.

Not verified: a real disk stalling under the app, the app's NVENC path,
and the stall limit's value against users' disks.
