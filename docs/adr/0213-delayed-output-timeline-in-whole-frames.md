# ADR-0213: The delayed output timeline in whole frames, and audio at splices

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 17.4a (output timeline per cursor), 17.4b
  (splice rules), 17.4c (lanes fed by a cursor); ADR-0089 § 5 (output
  timeline, proposed), which this ADR refines; ADR-0007 (media clock),
  ADR-0020 (A/V sync), ADR-0022 (AAC frames and priming). Specification:
  [`docs/architecture/instant-delay.md`](../architecture/instant-delay.md)
  § 5 and § 5.1.
- **Code:** `crates/application/src/services/delay_timeline.rs` and
  `crates/application/src/services/delay_timeline/` (`OutputTimeline`,
  `TimelinePacket`, `TrackTiming`, `splice`).

## Context

A delayed cursor sends stored content to a lane in segments (delayed
content, filler replayed from the store, the content after an Instant
Skip), each starting at a stored keyframe. ADR-0089 § 5 asks for one
continuous, monotonic output timeline per cursor: output timestamps are
the stored ones plus an offset, recomputed at each splice in exact
ticks, so that the first DTS of a segment follows the last one by one
frame duration and nothing drifts over 24 hours. The audio splice must
fall on an AAC frame boundary within one frame of the video splice.

Three points were left open:

1. Real packets do not count every track in a time base where a frame
   is a whole number of ticks. The canvas stamps video in nanoseconds,
   where a frame at 60 fps lasts 16,666,666.67 ns, while AAC packets
   count samples. "Previous DTS plus one frame" then needs rounding at
   every splice. If each offset is computed from the last stored tick,
   which is itself rounded, the error adds up.
2. Whether video and audio each get their own offset (each track
   continuous on its own) or share one.
3. What happens to the audio of the old segment, which may run past
   the video cut, against the first audio frame of the new segment.

## Decision

1. **One shift for every track of a segment, in whole video frames.**
   - Output time is stored time plus a shift, computed exactly in one
     common unit: the least common multiple of the layout's time bases
     and frame-duration denominators, kept below 2^62.
   - At a splice the shift is the nearest whole number of video frames
     that puts the keyframe one frame after the last video packet sent,
     and after every presentation time sent.
   - It is raised if needed so that no DTS or PTS repeats or goes back.
   - Each output tick is the stored tick plus the shift rounded down.
   - Content stored on a grid of frames therefore stays on one output
     grid. The output never drifts from that grid by more than the
     rounding of one stored tick, however many splices there are.
   - The first segment has a shift of zero: a cursor at the head of the
     store sends the encoder's own timestamps.
2. **Audio moves by the video's shift.** The A/V alignment of the
   stored content is kept to a tick, instead of making each audio track
   continuous on its own. That alternative leaves a residual of up to
   one AAC frame per splice, which accumulates.
3. **Audio at a splice: covering frame first, overlaps skipped.**
   - The old segment's audio ends at the last AAC frame starting before
     the presentation end of the last video frame sent. That is the
     cursor's duty.
   - The new segment's audio starts at the frame that covers the video
     splice, the nearest boundary not newer than it.
   - The timeline skips frames that end at or before the splice. It
     also skips frames that would overlap audio already sent (one tick
     of slack for stored ticks rounded from samples).
   - The audio content switches within one AAC frame after the video
     splice. It leaves a timestamp gap shorter than one frame and never
     an overlap. Audio DTS stays strictly increasing.
   - The old segment's last frame usually runs past the cut, so the
     covering frame is often skipped as an overlap: the new segment's
     first audio frame may start up to just under two frames after the
     video splice.
   - The cursor sends by capture time, and an encoder that reorders
     frames (B-frames) hands its video over later than the audio of
     the same moment, so the audio sent can run more than one AAC frame
     past the video sent. Then the shift also takes the whole frames
     that keep the frame after the covering one clear of the audio
     sent, so the bound above holds; the video leaves a gap of those
     frames. Revised 2026-12-22 after Media Foundation H.264 with two
     B-frames lost 45 ms of audio at a reconnect.
4. **Typed refusals, nothing silent.**
   - A splice at a packet that is not a video keyframe is refused.
   - A packet or keyframe of another epoch than the connection's is
     refused (`EpochMismatch`, for the fallback of 17.6).
   - A segment whose first video packet is not its keyframe, a packet
     out of order in its track, and an overflow are refused too.
   - The keyframe choice answers `OtherEpochOnly` or `NotFound` instead
     of falling back.
   - Every refusal leaves the timeline unchanged.
5. **An abstract packet description.** The timeline reads epoch, track,
   keyframe flag, pts, dts (ticks of the track's time base) and capture
   time, not the store's records. `TimelinePacket::from_timestamps`
   refuses a timestamp in another time base than its track's instead of
   rounding it.

## Options considered

- **Offset from the last stored tick, exactly (no whole frames).** It
  is exact relative to the rounded stored ticks, but each splice
  carries that rounding forward. In a mutation test, the 24 h sessions
  in nanoseconds drifted past 1.5 ticks within 25 splices. Rejected.
- **Each track continuous on its own.** No audio gap at all, but the
  A/V offset walks by up to one frame per splice. Rejected.
- **Old audio cut at frames ending before the cut.** The switch would
  fall within one frame either side of the video splice, but the old
  content would lose up to a frame of audio that its video still
  shows. Rejected. Either way the gap stays under one frame.

## Consequences

- A lane fed by a cursor sees strictly increasing DTS per track, so its
  DTS check holds across splices (17.4c still has to show it on
  loopback RTMP).
- An audio splice can leave a timestamp gap of up to one AAC frame
  (21.3 ms at 48 kHz). Players and ingest servers are expected to treat
  it as a short hole. This is not verified on real platforms.
- With B-frames, splices must stay at closed-GOP keyframes, as ADR-0089
  says. A segment cut in the middle of a GOP leaves a hole in
  presentation, which the timeline keeps monotonic but does not fill
  (one unit test).
- The cursor must read the covering audio frame, which may be stored
  before the keyframe's record. The store's `seek_keyframe` goes to the
  keyframe's position, so 17.4c has to read a little earlier or index
  that frame's position too.

## Verification

Unit tests and seeded long sessions over a synthetic store in
`crates/application/src/services/delay_timeline/`.

- A simulated 24 h runs at each frame rate (23.976 to 120 fps) with
  44.1 and 48 kHz audio, about 19,500 splices each.
- Random sessions cover other time bases, B-frames, missing frames,
  replays, skips, resumes and refused epochs.
- An independent checker asserts:
  - monotonic DTS and presentation;
  - PTS − DTS kept;
  - every timestamp within 1.5 ticks of the ideal grid (no drift);
  - an A/V offset under one AAC frame;
  - audio gaps under one frame and no overlap at splices.
- Effective delays stay between the target and one GOP more.
- Mutation tests confirmed the checks fail when the shift is not
  rounded to whole frames and when overlapping audio is not skipped.
- `tests/tests/instant_delay_encoders.rs` sends real encoder packets
  through the store hook, the store and a `CursorFeed` on a simulated
  clock, with a reconnect: rav1e AV1 alone, rav1e AV1 with Media
  Foundation AAC, and Media Foundation's software H.264 with two
  B-frames and AAC. Payloads leave byte for byte in stored order,
  nothing before the delay, DTS growing across the splice, PTS − DTS
  and the A/V offset kept, audio under two frames from each splice.
  The H.264 case failed (audio 45.3 ms after the splice) before the
  revision of point 3; `audio_sent_ahead_of_the_video_still_starts_within_one_frame_of_a_splice`
  is its unit test.

Not verified:

- a model only: one frame grid per session, no timestamp jump inside a
  segment;
- the 24 h runs use video in nanoseconds and no B-frames (the random
  sessions of 10 minutes cover the other time bases and B-frames);
- hardware encoder packets (NVENC, AMF, Quick Sync, Media Foundation
  hardware MFTs), 120 fps from a real encoder, and the 24 h runs with
  B-frames;
- audible clicks;
- platform behaviour with the audio gap;
- lanes fed by a cursor.
