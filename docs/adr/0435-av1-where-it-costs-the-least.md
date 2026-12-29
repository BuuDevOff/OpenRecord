# ADR-0435: Recordings are in AV1 where the card encodes it

- **Status:** Proposed
- **Date:** 2026-12-29
- **Authors:** BuuDevOff
- **Related:** ADR-0262 (a recording shares the stream's encoder), ADR-0343
  (a codec for recordings alone), ADR-0349 (recordings on their own), ADR-0360
  (AV1 on NVIDIA cards), ADR-0369 (what a report measures).
- **Code:** `RecordingCodec` in `crates/application/src/ports/recorder/codec.rs`;
  `apps/desktop/src/recording/program_record/chosen_codec.rs`;
  `crates/application/src/services/recording/live_meter.rs`;
  `crates/storage/src/preferences/recording_codec.rs`.
- **Tests:** `program_record_tests/automatic_codec.rs`, `codec_tests.rs`,
  `slow_encoder.rs`, `crates/storage/tests/upgrade.rs`.
- **Supersedes / superseded by:** replaces "H.264 stays what Record uses when
  nothing is chosen" of ADR-0360, for recordings.

## Context

The owner asked for AV1 by default on the cards that encode it, GeForce RTX 40
and later, because it asks less of them (2026-12-29).

One RTX 4090 recorded the same 1080p60 in both codecs: the encoder was busy
5.4 % in AV1, and the card 7.6 % against 8.6 % in H.264. That is one session
each. It agrees with the request and proves little.

A recording in H.264 shares one encoder with the stream and the clips. One in
AV1 needs its own, and composes the picture a second time.

## Decision

1. **`Automatic` is the new default.** A recording is in AV1 when the card
   encodes it and nothing else runs on the program's encoder. While a stream or
   the clips run it shares their encoder, in H.264: one encoder costs less than
   two. A format that does not take H.264 (WebM) gets AV1 in both cases.
2. **A recording that began keeps its codec.** Going live opens the program's
   encoder beside it.
3. **Nobody asked for AV1, so nothing is said when it does not run.** An encoder
   that does not open, or a saved setting it refuses, gives the usual codec
   without a note. A codec chosen by hand still says so.
4. **`Same as the stream` stays a choice**, saved by name. Until now it was the
   absence of a choice, so nobody who had it can be told from someone who never
   opened the page: all of them move to `Automatic`.
5. **A recording on its own is measured while it runs.** Its pictures a second,
   bit rate and encode time were known at its end only, and missing from the
   reports. They would now be missing from most sessions of those cards.

`preferences.json` moves to version 37.

## Consequences

- Without a card that encodes AV1 nothing changes.
- Someone whose clips start with the app never records in AV1 by default.
- A recording in AV1 does not fill the replay buffer; the page says so.
- Some video editors and older players do not read AV1. `Same as the stream`
  brings H.264 back.

## Options considered

- **AV1 while the clips run too:** two encoders and two compositions, which
  costs more than what AV1 saves.
- **AV1 for the encoder shared with the stream:** Twitch, Kick and others do not
  all take it.

## Not verified

No one has played an AV1 file made by a card yet. The automatic choice ran in
tests with a stand-in for the card, not on an RTX 40.
