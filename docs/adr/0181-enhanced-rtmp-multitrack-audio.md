# ADR-0181: Enhanced RTMP multitrack audio for the VOD track

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.1i (separate monitoring, recording, live
  streaming and VOD routing), 6.1j (an independent mix per streaming
  destination); ADR-0023 (stream output, RTMP and RTMPS), ADR-0136
  (separate output mixes and audio per destination, its section 5),
  ADR-0152 (destination mixes on the program pipeline), ADR-0014 (the
  platform catalog).
- **Code:** `PlatformInfo::rtmp_audio_tracks` in
  `crates/domain/src/platform.rs`;
  `PublishTransport::target_capabilities` in
  `crates/application/src/ports/streaming.rs` and its use in
  `plan_target` (`crates/application/src/services/streaming.rs`);
  `target_caps` in `crates/streaming/src/transport.rs`, `MediaPlan` in
  `crates/streaming/src/connection.rs`, `aac_multitrack_sequence_start`
  and `aac_multitrack_frame_header` in `crates/streaming/src/flv.rs`,
  `ConnectParams::multitrack_audio` in `crates/streaming/src/message.rs`.
- **Supersedes / superseded by:** none. It answers the last bullet of
  ADR-0136's "Not done yet" ("No transport carries a second audio
  track") for the platforms whose catalog entry takes one.

## Context

ADR-0136 and ADR-0152 plan, encode and select a VOD track for each
destination: its own mix is its track 0 and the VOD track its track 1.
The RTMP transport carried one audio track (`max_audio_tracks: 1`), so
the VOD track was dropped before it reached any platform. RTMP's legacy
FLV audio tag has no track field. The Enhanced RTMP specification
(veovera, v2) adds a multitrack audio packet that carries a track id;
FFmpeg's FLV muxer and demuxer implement it, and OBS sends the "Twitch
VOD Track" as a second audio track.

A server that does not know Enhanced RTMP audio may reject or
misread the extra packets, so they must only go to a platform known to
take them, and every other destination must receive exactly what it
received before.

## Decision

### 1. The catalog says how many audio tracks a platform takes

`PlatformInfo::rtmp_audio_tracks` (domain) is the number of audio tracks
the platform's RTMP and RTMPS ingest takes. It is 1 for every entry and
for the custom server, and 2 for Twitch: its stream mix and its VOD
track. This value is not taken from a page the catalog lists; see
"What the owner checks".

### 2. The transport answers per target

`PublishTransport::target_capabilities(target)` is a new port method
with a default: what the transport carries over the target's protocol.
The streaming service plans each destination with it, so the queue and
the connection of a destination carry as many of its audio tracks as
the transport carries to it. Every existing transport and fake keeps
its behavior without a change.

`RtmpTransport` overrides it: the capabilities of RTMP
(`RTMP_CAPS`: H.264, HEVC, AV1, AAC) with `max_audio_tracks` set to the
catalog entry's `rtmp_audio_tracks` (1 for a platform outside the
catalog). `capabilities(protocol)` still says one track, which is what
RTMP carries to an unknown server.

### 3. The wire format

For a connection that carries more than one track:

- **Track 0** stays in the legacy AAC tag: `0xAF 0x00` and the
  `AudioSpecificConfig`, then `0xAF 0x01` before each raw frame. A
  connection of one track is therefore byte for byte the one sent
  before this ADR.
- **Track n (1 to 255)**, its index in the destination's layout as its
  track id:
  - SequenceStart: `0x95`, `0x00`, `mp4a`, `n`, the
    `AudioSpecificConfig`;
  - one CodedFrames message per AAC frame: `0x95`, `0x01`, `mp4a`, `n`,
    the raw frame.
  - No MultichannelConfig packet is sent: the `AudioSpecificConfig`
    already holds the channel configuration.
- Every audio message goes on chunk stream 4 of the published stream,
  with the packet's own decoding time in milliseconds counted from the
  first video keyframe, as the first track always did. The sequence
  starts of all tracks follow the video sequence header, before the
  first keyframe; packets of every track before the first keyframe are
  dropped, and a packet of a track past those the target takes is
  dropped.
- **`connect`** gains, for such a connection only,
  `audioFourCcInfoMap: { mp4a: 2 }` (CanEncode) and `capsEx: 2`
  (Multitrack). A connection of one track sends neither.
- **`onMetaData`** describes track 0 only, as before.

No allocation is added per packet: the multitrack header is written
into the message buffer the connection already reuses, and the frame
still goes from the packet to the chunks without a copy (ADR-0051).

### What the specification is relied on for, to be checked by the owner

The specification was not read for this ADR (no page was fetched). Each
point below says where it comes from; the owner checks each against
the Enhanced RTMP v2 text.

| Point | Source | Owner check |
| --- | --- | --- |
| The audio tag's high nibble 9 is SoundFormat ExHeader and its low nibble the AudioPacketType | FFmpeg 9.1's FLV muxer output, read byte by byte (see Verification) | to check |
| AudioPacketType 0 SequenceStart, 1 CodedFrames, 4 MultichannelConfig, 5 Multitrack | FFmpeg 9.1 output (0, 1, 4 and 5 seen) | to check |
| After Multitrack, a byte with the AvMultitrackType (0 OneTrack) in the high nibble and the real AudioPacketType in the low one | FFmpeg 9.1 output (`0x00`, `0x01`, `0x04`) | to check |
| Then the FourCC (`mp4a` for AAC) and a UI8 track id; OneTrack has no UI24 size | FFmpeg 9.1 output | to check |
| A stream may send track 0 in legacy tags and later tracks as multitrack | FFmpeg 9.1 does so; whether the specification allows or requires it is not known | to check |
| Track ids are the track's index, the VOD track being 1 | FFmpeg 9.1 gave its second audio stream track id 1; OBS is believed to send its VOD track as the second track | to check |
| No MultichannelConfig packet is needed beside the `AudioSpecificConfig` | FFmpeg 9.1 sends one (`95 04 'mp4a' 01 01 01 00 00 00 04` for a mono track) and this transport does not; FFmpeg's demuxer read both tracks without it, but only mono tracks were tried | to check |
| `capsEx` with the Multitrack bit 0x02, and `audioFourCcInfoMap` with CanEncode 0x02, in `connect` | recollection of the specification only; FFmpeg 9.1's library holds neither name (only `fourCcList`) | to check |
| Twitch takes the VOD track as a multitrack audio track 1 over RTMP and RTMPS | recollection of what OBS sends; no Twitch page was read and no Twitch ingest was reached | to check |

If the owner finds that `capsEx` or `audioFourCcInfoMap` is wrong, they
are removed from `message::connect` alone; if Twitch does not take the
track, its catalog value goes back to 1 and nothing else changes.

## Options considered

### Option A: Enhanced RTMP multitrack audio, gated by the catalog (chosen)

- Pros: the format FFmpeg reads and writes and OBS sends; one
  connection carries both tracks; other platforms unchanged.
- Cons: relies on the points above until the owner checks them.

### Option B: the legacy "additionalMedia" data messages

Older OBS versions are believed to have sent the Twitch VOD track inside
AMF data messages (not checked).

- Cons: a private convention, read by no demuxer the tests can use.

### Option C: a second connection per extra track

- Cons: a platform does not join two connections into one stream; it
  doubles the uplink's connections and their failures.

### Option D: send multitrack audio to every RTMP server

- Cons: a server that does not read Enhanced RTMP audio may drop the
  connection or misread the packets, and the custom server gives no way
  to know; ADR-0136's "own mix first" keeps such destinations whole with
  one track.

## Consequences

- A Twitch destination of a routed stream (ADR-0152) publishes its own
  mix and the VOD track; every other destination publishes its own mix
  alone, with the bytes it sent before. A destination's second track is
  only ever the VOD track: `StreamAudio::audio_selection` lists a
  destination's own mix, then the VOD track unless it is that mix, and a
  stream that is not routed carries one audio track at most
  (`ProgramSound` streams `streamed` alone).
- Adding a platform that takes more tracks is one catalog value.
- `PublishTransport` has one more method, with a default.
- The VOD track's share of the upload is not added to the upload
  estimate (ADR-0179) by this ADR.

### Not done yet

- The custom server cannot opt into multitrack audio: no setting says
  that the user's own server reads it.
- No SRT or WHIP transport exists to carry several tracks (ADR-0023).
- Nothing in the interface says which destinations receive the VOD
  track.

## Verification

- `crates/streaming/src/flv.rs`: the multitrack SequenceStart and frame
  headers equal the bytes FFmpeg 9.1 wrote for the second AAC track of
  a two-track FLV file it made from synthetic tones
  (`95 00 'mp4a' 01 12 08`, `95 01 'mp4a' 01`).
- `crates/streaming/src/message.rs`: `connect` with and without the
  multitrack fields, byte for byte.
- `crates/streaming/src/connection.rs`: a plan sends the tracks its
  target takes, checks the codec and configuration of each, and leaves
  a track it does not carry unchecked.
- `crates/streaming/src/transport.rs`: Twitch over RTMP and RTMPS is
  carried two tracks; YouTube, the custom server and a platform outside
  the catalog one; SRT none.
- `crates/streaming/tests/multitrack_audio.rs`, against the in-process
  server whose receiver parses every audio message into a track id, a
  kind and a timestamp: a Twitch target receives the sequence start of
  each track before the keyframe and each track's frames at their own
  times (10 and 12, 31 and 33 ms), nothing from before the keyframe and
  nothing of a track the layout lacks; a custom target receives, after
  the handshake, every message identical to a single-track stream;
  through `StreamingService::start_routed`, a Twitch destination
  receives its own mix as track 0 and the VOD track as track 1 while a
  custom one receives the streaming mix alone.
- `crates/application/src/services/streaming/tests.rs`: a transport
  that carries two tracks to one destination and one to another over
  the same protocol gives each what it carries.
- `crates/streaming/tests/receiver_e2e.rs`: `ffmpeg -listen 1` (9.1 on
  the machine it ran on) receives H.264 and two silent AAC tracks of
  48 and 44.1 kHz from a Twitch destination; ffprobe finds two AAC
  streams with those rates, 94 and 87 frames decoded, all that was sent.
  It ran on FFmpeg 9.1 only; an older ffmpeg skips it, since which
  release first reads multitrack FLV audio was not checked.
- Not verified: a Twitch ingest or any real platform receiving the VOD
  track; a stereo or 5.1 second track (only mono ones were received); Twitch's handling of `capsEx`; the points of the table above;
  the app's Go Live sending the VOD track (the pipeline wiring of
  ADR-0152 is in place but was not run).
