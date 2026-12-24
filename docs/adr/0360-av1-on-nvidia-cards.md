# ADR-0360: AV1 on the NVIDIA cards that encode it

- **Status:** Proposed
- **Date:** 2026-12-24
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 7.1c and 7.2a; ADR-0018 (NVENC), ADR-0051 (packets
  as the muxers store them), ADR-0070 (codecs and containers), ADR-0321 (a
  stream with an encode of its own), ADR-0343 (recordings in VP9).
- **Code:** `crates/nvenc/src/{sys,config,encoder,backend}.rs`;
  `av1_decoder_configuration` in `crates/media-core/src/bitstream.rs`;
  `apps/desktop/src/recording/windows/{av1_recording,stream_encode}.rs`;
  `crates/ui/src/views/settings/recording/codec.rs`.
- **Tests:** `av1_recording_tests.rs`; `av1` in
  `crates/nvenc/tests/nvenc_live.rs`, which needs a GeForce RTX 40 or later.
- **Supersedes / superseded by:** adds to ADR-0018, which left AV1 for
  later, and to ADR-0321, whose AV1 streams came from rav1e alone.

## Context

GeForce RTX 40 cards and later encode AV1. Open Record made AV1 with rav1e
only, on the processor, at about 640×360, on those cards too. The
development machine has an RTX 3090 Ti, which does not encode AV1: nothing
written here can be run on it.

## Decision

### 1. The structure

`NV_ENC_CONFIG_AV1` and the profile's GUID come from the two sources of
ADR-0018, read in the same way. Its size, 1552 bytes, and the offset of
every field used but the bit depths are asserted at compile time against
the layout tests generated from NVIDIA's 12.1 header.

API 13.0 has the bit depths after those fields, where nothing
cross-checks them in AV1. The presets of H.264 and HEVC leave them at 0 on
the RTX 3090 Ti; there, 8 is accepted for both codecs and 10 makes the
driver refuse 8-bit pictures in HEVC, so the driver reads them. AV1 gets 8
where its preset leaves both at 0.

The structure is a member of the same union as those of H.264 and HEVC, so
the sizes handed to the driver do not change.

### 2. What the encoder is asked for

Main profile, 8 bits, 4:2:0. OBUs in the low-overhead format, each with its
size, and the sequence header with every key frame: what rav1e already gives
the muxers and Enhanced RTMP. The packet is copied as it is.

The `av1C` record is its four fixed bytes, the level and the tier read from
the sequence header the driver returns; the muxers and the streams append
the header of the first key frame, as they do for rav1e.

The port's quality and quantizer run from 0 to 51 for every codec. They are
scaled to AV1's own: 0 to 63 for the constant quality, 0 to 255 for the
constant quantizer. The scales are proportional and say nothing of equal
quality between codecs.

No B-frames. A packet of AV1 with B-frames holds pictures that are not
shown, and how the driver stamps such packets was not seen.

### 3. Cards that do not encode AV1 are not touched

AV1 is probed only when the driver lists it, and a failure of that probe
leaves H.264 and HEVC as they were. The limits given for the encoder are
still those of H.264 and HEVC; AV1's are checked when it is opened.

### 4. Where it is offered

- **Recordings:** AV1 joins the codec of recordings in Settings >
  Recording, in every format, on an encoder of the recording's own beside
  Go Live's, at the canvas's size and rate. It is offered only where the
  card encodes it. Chosen and gone, or not opening, the recording is in the
  usual codec and says so; WebM, which does not take that codec, refuses.
- **Streams:** a channel that asks for AV1 gets the card's at the canvas's
  size instead of rav1e's small one. Other cards keep rav1e.
- H.264 stays what Record and Go Live use when nothing is chosen.

`preferences.json` moves to version 32, since an older build does not know
the choice `"av1"`.

## Options considered

- **AV1 as the encoder Record and Go Live share.** One encode less, but the
  platforms that do not take AV1 would each need another.
- **AV1 from AMD's and Intel's encoders** through Media Foundation. Nobody
  here can try them.
- **Waiting for a card to test on.** A friend of the owner has one; the
  test and the build for it are what this decision makes possible.

## Consequences

- A recording in AV1 composes the canvas a second time while live, as one
  in VP9 does, and does not fill the replay buffer.
- A channel in AV1 on an RTX 40 no longer has the software encoder to fall
  back on if the card's refuses.

## Not verified

**No AV1 picture was ever encoded by this code.** Not known until it runs
on such a card: that the driver takes the configuration, that the key
frames carry their sequence header, that every packet is one picture, that
the files and streams play, the speed and the quality.
