# ADR-0178: Stream profiles per destination

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 9.4b (canvas assignment, per-destination
  codec, bitrate, frame rate and audio profiles), 9.1a (the platform
  catalog), 9.1b (`DestinationService`); ADR-0014 (destinations, the
  catalog and the credential store), ADR-0072 and ADR-0090 (Go Live on
  the program pipeline), ADR-0124 (encoder profiles and shared packets),
  ADR-0130 (the canvas set), ADR-0136 and ADR-0152 (a mix per
  destination).
- **Code:** `crates/domain/src/stream/profile.rs`
  (`DestinationProfile`, `CanvasChoice`, `StreamCodec`, `AudioProfile`,
  `ResolvedProfile`, `automatic_canvas`, `platform_takes_codec`);
  `crates/application/src/ports/destinations.rs`
  (`DestinationRepository::profile` and `set_profile`);
  `crates/application/src/services/destinations/profiles.rs`
  (`check_encoders`, `StreamProfiles`, the profile methods of
  `DestinationService`); `crates/storage/src/destinations/schema.rs`
  (format 2); `crates/ui/src/views/settings/destinations/stream_profile.rs`
  (the Stream section of the destination form).
- **Supersedes / superseded by:** none.

## Context

A destination held its platform, channel, protocol and server. What it
streams was decided for all of them at once: the program canvas, the
codec the program encoder makes, and the lowest bitrate the platforms
document (ADR-0072). TASK.md 9.4b asks for each destination to choose
its canvas (the Mobile canvas for vertical platforms by default), its
codec, bitrate and frame rate and its audio, checked against the
platform catalog and the encoder capabilities, saved with the
destination and edited in Settings > Destinations with plain refusals.

The domain `Destination` and the service's `DestinationDraft` are built
as struct literals in many places, the UI among them, and other work
changes those files at the same time. Adding a field to either would
touch all of them.

## Decision

1. **A profile beside the destination, not inside it.**
   `DestinationProfile` is a domain value: a `CanvasChoice` (automatic
   or one canvas of the set), an optional `StreamCodec` (H.264, HEVC,
   AV1), an optional video bitrate, an optional whole frame rate and an
   `AudioProfile` (AAC bitrate from 64 to 320 kbit/s, mono or stereo).
   `Default` leaves every choice automatic, with stereo at 160 kbit/s,
   the rate of a stream-only mix (ADR-0136). `Destination` and
   `DestinationDraft` are unchanged.
2. **Automatic means the catalog's answer.** The automatic canvas is the
   first enabled Mobile canvas for a vertical platform (one that
   documents portrait video only, or both with a portrait frame as its
   limit, such as Instagram's 720x1280) and the first enabled PC canvas
   otherwise, then the first enabled canvas. The automatic bitrate is
   the platform's documented maximum; the automatic frame rate is the
   canvas's, lowered to the platform's documented maximum.
3. **Refuse what the catalog rules out, note what it does not
   document.** `DestinationProfile::resolve` refuses a canvas that left
   the set or is turned off, a codec other than H.264 outside a custom
   server (as `platform_takes` already decided for Go Live), a bitrate
   outside 250 to 200,000 kbit/s or above the platform's maximum, a
   frame rate outside 1 to 240, above the platform's maximum or above the
   canvas's, and an audio bitrate that is not one of the AAC rates. A
   vertical canvas on a platform that documents landscape only, and a
   canvas larger than the documented frame turned either way, are kept
   with a `ProfileNote`: the catalog marks those as not documented, not
   as refused. `check_for_platform` runs the rules that need no canvas
   set.
4. **Encoders when they are known.** `DestinationService::set_encoders`
   takes the encoders of this computer as the encoding port describes
   them; from then on a profile is also refused when no encoder makes
   its codec, at the canvas's size, at its frame rate (`check_encoders`).
   Before it is called, profiles are checked against the catalog and the
   canvas set only.
5. **Saved with the destination.** `DestinationRepository` gains two
   provided methods, `profile` and `set_profile`. An upsert keeps a
   destination's profile, a removal forgets it, so an identifier used
   again starts automatic; a store that keeps none answers automatic and
   refuses a save. The JSON file keeps it under `stream` in the
   destination's entry, in format version 2. The file is written in
   version 1 while no destination has a profile, so an older build still
   opens it, and in version 2 once one has, which an older build refuses
   rather than dropping the profiles. A `stream` this build cannot read
   leaves its destination automatic instead of setting the whole list
   aside. A profile with every choice automatic is saved as none.
6. **Go Live on one encoder.** The program pipeline encodes one canvas
   at one rate (ADR-0090). `StreamProfiles` holds what it can apply:
   a destination whose saved profile its platform no longer allows fails
   alone as not configured; the stream's bitrate is the lowest of the
   destinations' bitrates, each its profile's or its platform's maximum;
   a destination whose profile names a codec other than the pipeline's
   fails with `UnsupportedCodec`. A profile's canvas, frame rate and
   audio are saved and checked but not streamed yet.
7. **Settings > Destinations.** The destination form has a Stream
   section: canvas, video codec (only the codecs the platform takes),
   video bitrate (empty for automatic), frame rate (up to the platform's
   maximum), audio bitrate and channels, each a one-stop segmented choice
   except the bitrate field. The form checks the profile as the service
   does and shows the refusal as a sentence once the user tried to save;
   otherwise one line says what will be streamed and what the catalog
   does not document. On save, the profile is checked against the
   canvases as they are then (not as the form read them) before anything
   is written, then saved after the destination.

## Options considered

- **A field on `Destination`.** Simplest to read, but every struct
  literal of `Destination` and `DestinationDraft` in the domain, the
  service, the storage and the UI would change at once, while other
  work edits those files.
- **Refuse every undocumented frame.** Refusing a vertical canvas on a
  platform that documents landscape only would stop TikTok, whose pages
  could not be read in full, and refusing a 1440p canvas on Twitch would
  stop setups that stream today; the catalog says what is documented,
  not what is refused.
- **Apply canvas and frame rate now with a second pipeline.** Each
  profile would get its own encoder (ADR-0124's hub), but the program
  pipeline feeds one encoder from one canvas; feeding several is a
  change to `program_output.rs` that this decision leaves for later.

## Consequences

- Each destination keeps its choices and the form says plainly why one
  is refused, naming the platform, the canvas or the limit.
- A destination file with a profile is not opened by a build older than
  this one; without profiles it still is.
- Until the pipeline runs one encoder per profile, two destinations with
  different bitrates both receive the lower one, and a destination on
  the Mobile canvas receives the program canvas.
- Go Live reads the profiles at each start; a profile changed while live
  applies at the next start.

### Not done yet

- Through a relay (ADR-0179), Go Live does not read the profiles, and
  the upload estimate still assumes each platform's documented maximum.
- The app does not call `set_encoders` yet (`apps/desktop/src/main.rs`).
- A profile's canvas, frame rate and audio bitrate are not streamed.

## Verification

- `crates/domain/src/stream/profile/tests.rs`: the automatic canvas per
  platform and setup, every refusal with its sentence, the automatic
  bitrate and frame rate, the notes, the platform-only rules.
- `crates/application/src/services/destinations/profiles/tests.rs`:
  save, read back, an edit keeping the profile, a removal forgetting it
  for a reused identifier, refusals that save nothing, the encoder check
  by codec, size and rate, a new destination's profile checked before it
  exists, and `StreamProfiles` (bitrate cap, a refused profile failing
  its destination alone, the codec gate).
- `crates/application/src/services/live/tests.rs`, over fake ports and
  a fake transport that opens no socket: a custom server asking for 3500 kbit/s
  beside Twitch starts the pipeline at 3500; a destination asking for
  HEVC on an H.264 pipeline fails with an unsupported codec without
  connecting, at the start and at a retry, while the other goes live.
- `crates/storage/src/destinations/schema.rs` and `destinations.rs`:
  version 1 without profiles, a round trip in version 2, an unreadable
  `stream` leaving its destination automatic, a reopen keeping the
  profile and a removal forgetting it, the file going back to version 1.
- `crates/ui/src/views/settings/destinations/stream_profile/tests.rs`:
  the options per platform and canvas set, the bitrate field, the
  refusals as sentences and the summary line.
- `crates/ui/src/views/settings/destinations/stream_profile/window_tests.rs`,
  headless GPUI windows over in-memory ports: a new custom server saved
  with the profile chosen in the form and shown again by Edit, then put
  back to automatic and forgotten; a bitrate of 12 kbit/s said under the
  section with nothing saved, and the error gone once fixed; a Mobile
  canvas turned off after the form opened refused at save with nothing
  added; Instagram's automatic canvas named Mobile and no HEVC or AV1
  offered to it.
- Not verified: the section on screen; a real encoder list; a stream
  carrying a profile to a server; the Settings > Destinations form's
  Tab order through the new section beyond the existing keyboard test.
