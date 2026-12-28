# ADR-0301: Clips, chosen replays, marked skips and content at another speed in Instant Delay

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 17.6b, 17.6c, 17.7a to 17.7d; ADR-0089 (Instant
  Delay), ADR-0224 (leak guard, fallback and slate), ADR-0244 (Smart
  Flashback and Smart Skip selection), ADR-0282 (guard and fallback in Go
  Live), ADR-0300 (the delay changed while the stream runs), ADR-0302
  (profiles). Specification:
  [`docs/architecture/instant-delay.md`](../architecture/instant-delay.md)
  § 6.6, § 6.7, § 8.2, § 8.4 and § 11.
- **Code:** `crates/application/src/services/delay_protection/clip.rs`
  (`ClipEncoders`, `encode_clip`),
  `services/program_output/clips.rs`, `services/live/delay/fillers.rs`,
  `services/delay_fillers.rs`, `services/delay_flashback/director.rs`,
  `services/delay_cinema` (`stretch`, `marker`, `retimer`, `run`),
  `ports/decoding.rs`, `ports/preferences/delay_effects.rs`,
  `DelayDirector` and `DelayLane::retime` in
  `services/delay_controller/source.rs`,
  `crates/encoding/src/media_foundation/decoder.rs`,
  `crates/audio-codecs/src/aac_decoding.rs`,
  `apps/desktop/src/recording/windows/clips.rs`,
  `apps/desktop/src/instant_delay/effects.rs`,
  `crates/ui/src/views/settings/delay/effects.rs`.

## Context

A delayed stream shows a grey slate while its delay builds, or a loop of
the last moments when the store holds some (ADR-0300): the user cannot
choose what plays. The selections of ADR-0244 chose replays and skips
that nothing played. A gradual decrease dropped the end of each group of
pictures; nothing decoded the stream, so a replay could neither carry a
sign nor be slowed, and a catch-up could not play faster.

## Decision

1. **A second session of the stream's own encoders.** A clip must carry the
   codec configuration the connections announced: new sequence headers in
   the middle of a connection stay refused. The program pipeline keeps the
   settings its encoders opened with, and the launcher says how a second
   video encoder and a converter open beside it (NVENC on the program's
   device with a compositor of its own that uploads the pictures, rav1e and
   the processor otherwise). A clip whose record differs from the
   connection's is not played.
2. **Beside the slate of ADR-0300.** When a stream starts delayed, or a
   delay is taken on while live, a thread named `openrecord-delay-clips`
   encodes the user's clip and ends; the program makes the slate apart. The
   start does not wait for it; a lane sees each clip once it is there. An
   encoder that does not open twice leaves the stream without the clip.
3. **The user's clip** (Balanced and Cinematic): a picture, the first 30 s
   of a video with its sound, or 10 s of a scene. It fills a delay being
   built, and stands in for the slate elsewhere; after a fault, content the
   viewers saw comes first, as § 8.2 orders. What fills a delay leaves at
   once, so **a scene is drawn without anything captured**: a preview of
   its own, over a copy of the collection, that is given no capture port.
   Displays, windows, cameras and capture cards are left out by
   construction, not by a check. The scene is kept with the key of its
   collection: identifiers are per collection (ADR-0129), and the scene of
   the same number in another one was never chosen to leave without delay.
   With another collection open, the last moments play and the page says
   why.
4. **A director per destination** answers the controller at its splices:
   which moments to replay (Smart Flashback over what that destination
   broadcast and the user's exclusions), and which marked span a gradual
   decrease jumps over. The controller still checks a jump against the
   target, and the leak guard every packet. Marks are the user's, from the
   quick control's menu, on the media clock; nothing is analysed.
5. **Content at another speed** (Cinematic only). Stored packets are
   decoded, retimed and encoded again with the stream's settings on a
   thread of its own, at most 3 s ahead of what plays:
   - *replays* with the REPLAY sign or in slow motion (0.25 to 0.9). The
     stored packets of the replay play until a second of the new ones is
     made;
   - *catch-ups* (1.05 to 2) in place of dropped packets. The cursor plays
     on for two groups of pictures while the first second is made, then the
     lane splices into it, and back into the stored content at the last
     keyframe that leaves at least the target.
   Pictures are left out or shown again at the stream's frame rate; the
   sound is stretched with its pitch kept (WSOLA, windows of 40 ms).
   A run that is late by half a second, fails or meets an encoder restart
   is let go of, and stored packets play instead.
6. **Only what the stream sent is replayed.** A delay taken on while live
   may find content from before the stream in the store, which the replay
   buffer kept of a recording. It is older than the protection's boundary,
   so the guard lets it out, and no viewer saw it: replays begin no earlier
   than the stream did.
7. **The guard judges what is made by its newest content.** Every packet
   made carries the capture time of its picture, or of the last sample a
   window of its sound read, and passes the lane's leak guard with it. The
   catch-up leaves 200 ms above the target for what the sound reads ahead.
8. **Channels in step share a run**: the same content at the same speed,
   begun together, is made once.
9. **The profile bounds the work**
   (`DelayEffectsPreferences::within`): Competitive replays the last
   moments and jumps over marks, with no codec opened but the slate's;
   Balanced adds the clip and chosen replays; Cinematic adds decoding.

## Consequences

- A stream that goes live delayed shows the user's clip as soon as it is
  prepared, the slate until then.
- A delayed stream opens one more session of its video encoder for less
  than a second (longer for a clip), and in Cinematic one while an effect
  plays. A GPU that allows no more sessions has neither.
- Decoding is written for H.264 and AAC on Windows. A stream in another
  codec, or on another system, plays its replays and catch-ups from stored
  packets.
- The slate and the clip take their size in memory while the stream is
  delayed: about 1 MB and up to 25 MB at 6 Mbit/s.
- At 1080p60 with software codecs an effect takes one to two cores while
  it plays (`docs/benchmarks.md`); a computer that cannot make it in time
  plays the stored packets.
- A clip loops: its sound restarts at each loop.
- A replay needs content the protection lets out and the store still holds:
  4 s past the delay on its own, the replay buffer's window when it is on.
  A raise without it plays the clip or the slate, as before.

## Alternatives considered

- **New sequence headers for a clip** encoded with other settings: platforms
  differ on headers in the middle of a connection (ADR-0089, open
  question 2). Refused; the record must match.
- **Checking the scene for captures and refusing it:** a scene with one
  camera in a corner would be refused whole, and a kind of source added
  later could be missed. Not giving the drawing a capture port cannot miss
  one.
- **Playing the scene live as filler:** the program composes one scene, so
  a second composition would run through the whole build, on the GPU a game
  uses.
- **A phase vocoder for the sound:** smoother on held notes, and smears the
  attacks of speech and shots; it needs an FFT the application layer does
  not have.
- **Speeding up by timestamps alone:** no codec, but a higher frame rate
  than the stream announced and a sound that rises in pitch. Refused.

## Verification

- `program_output/clips_tests.rs`, `delay_protection/clip.rs`: a clip is
  encoded with the stream's settings and rate, ends with its media or at
  the limit, and nothing opens before one is asked for.
- `crates/encoding/tests/mf_video_software.rs`: stored H.264 decodes to its
  pictures at their own times; Microsoft's H.264 encoder
  writes the same `avcC` for the slate as for a live session, and FFmpeg
  decodes the slate spliced after live pictures on the live headers.
- `delay_fillers/tests.rs`: the picture and the sound of each moment of a
  file; a scene drawn from a copy, its display and camera left out.
- `delay_controller/tests/effects.rs`: the clip, the chosen replays, the
  jump and its refusal below the target, the replay made again, the
  catch-up and every way out of it, with the protection checked.
- `live/delay/pumps/tests.rs`: a channel taken over while live replays
  nothing captured before the stream started, chosen or not.
- `delay_cinema/*`: the pitch, length and level of the stretched sound; the
  picture shown at each moment and the capture time of every packet; a
  shared run; a catch-up that ends no closer than its target.
- `tests/tests/instant_delay_cinema.rs`: the same through Media
  Foundation's software H.264 and AAC codecs, decoded back: numbered
  pictures, a tone, the sign, the stream's own headers; the app's Instant
  Delay whole on the same codecs: the slate then the user's picture while a
  delay builds, an encoder that restarts behind it, a raise with a replay in
  slow motion and a decrease at twice the speed; and the cost of the
  chain at 1080p60 (`docs/benchmarks.md`).

Not verified: NVENC (no test opens it), an effect made in time on an idle
machine at 1080p60, a platform's ingest, the sound of
speech and games at another speed by ear, and the pages in the shipped
window.
