# ADR-0312: SRT and WHIP publishing

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 9.2, 9.2c, 9.9. Builds on
  [ADR-0023](0023-stream-output-transports-fan-out-and-failure-isolation.md)
  (the streaming port, which deferred both protocols),
  [ADR-0085](0085-srt-passphrase-credential-kind.md) (the SRT
  passphrase), [ADR-0136](0136-separate-output-mixes-and-audio-per-destination.md)
  (a mix per destination) and
  [ADR-0310](0310-opus-encoder-and-opus-tracks.md) (the Opus encoder).
- **Supersedes / superseded by:** takes the place of ADR-0024, which
  ADR-0023 reserved for SRT and never wrote

## Context

A destination could be saved with SRT or WHIP as its protocol and then
failed with `UnsupportedProtocol` as soon as the stream started. ADR-0023
deferred both because each needs a library: SRT a retransmission protocol
with its encryption, WHIP a whole WebRTC stack. The owner allowed those
libraries on 2026-12-22, with their licences checked first.

Forces:

- a connection runs on the one thread that owns it, behind
  `PublishTransport` and `PublishConnection`, without an async runtime;
- no tool installed by hand: no CMake or NASM a contributor must have;
- `deny.toml` lists the licences that may ship;
- a slow destination must drop whole pictures, by the application's
  congestion policy, and never disturb the others;
- stream IDs, passphrases and tokens never reach a log.

## Decision

### The crates

- **SRT: `srt-protocol` 0.5** (Apache-2.0). The protocol of `srt-rs`
  without its I/O: handshake version 5, AES encryption, retransmission,
  latency. Written in Rust, published since 2020, released this month,
  and, with the two corrections below, it streams to libsrt.
- **WHIP: `str0m` 0.26** (MIT OR Apache-2.0), the one ADR-0023 named: ICE,
  DTLS, SRTP, RTP packets and SDP without I/O. Its cryptography is
  `aws-lc-rs`, its default, because the pure-Rust backend of this version
  builds `aws-lc-rs` as well. `str0m` turns on its assembly built for
  Windows, so NASM is not needed; a C compiler already is, for *ring*.
- `cargo deny check` passes on both graphs with `deny.toml` unchanged.

Neither crate opens a socket or reads a clock. `crates/streaming` does
both, on the thread of the connection, with non-blocking UDP sockets and
pauses of a millisecond, as ADR-0023 does with TCP.

### One transport per protocol

`SrtTransport` and `WhipTransport` stand beside `RtmpTransport`, and
`StreamTransports` picks one by the destination's protocol. The
application's streaming service is unchanged but for one addition
(keyframe requests, below): queues, reconnection with its backoff, status
and counters are the same for every protocol.

| | SRT | WHIP |
|---|---|---|
| Video | H.264, HEVC | H.264 without reordered pictures |
| Audio | AAC, one track | Opus at 48 kHz, one track |
| Address | `srt://host:port[?options]` | `https://…`; `http://` to this computer only |
| Stream key | the stream ID | the bearer token |

Any other codec fails with `UnsupportedCodec` before any I/O, and only
that destination.

### SRT

- Caller mode, live. A small MPEG transport stream muxer in the crate
  writes PAT, PMT, Annex B access units with a delimiter and ADTS audio,
  seven packets to a datagram. An in-house muxer of 400 lines is less
  than any crate found would have saved.
- The address options are read by the domain (`stream::srt`), so the form
  and the transport agree: `latency` in milliseconds (20 to 8000, 120
  without one), as `srt-live-transmit` writes it, `pbkeylen`, and `mode`
  and `transtype` when they ask for a live caller. FFmpeg and OBS write
  `latency` in microseconds; such a value is out of range and refused
  with the range, rather than taken for minutes.
- `send` returns once the packet left and less than about the latency
  (750 ms at least) of the stream waits to be confirmed. A link too slow
  for the stream therefore fills the destination's queue, and pictures are
  dropped by group, before the protocol gives packets up, which it does
  a quarter later than the latency.
- Packets leave at four times the stream's bitrate, 8 Mbit/s at least, so
  a keyframe does not leave in one burst.
- Two habits of the library are corrected around it, in the connection,
  because a libsrt server minds them:
  - it stamped the second handshake packet with the server's clock, so the
    server placed the media too early and held nothing back: the latency
    was lost;
  - it did not answer a server that announces a key of its own after the
    handshake, as recent libsrt does, which then closes the connection
    after three seconds.
- `finish` gives the server the latency to play the end before saying
  goodbye, up to 1.5 s: libsrt forgets what it still holds then.
- The passphrase's upper bound goes from 80 to 79 bytes: neither FFmpeg
  nor this library takes 80.

### WHIP

- RFC 9725: the offer is posted with the token, redirections are followed
  (never from HTTPS to HTTP), and the session is deleted at the end, when
  the media server cannot be reached, and when it is lost, before the next
  offer. The two requests go over the
  crate's own TCP and TLS link, so an abort stops them at once and they
  trust what RTMPS trusts.
- The offer names the profile and level of the stream, and lists this
  computer's own address towards the endpoint as its only candidate. That
  reaches a media server with a public address through a NAT; no STUN or
  TURN server is asked.
- A keyframe the server asks for goes to the shared encoder, at most once
  every two seconds, through a new method of the port with a default,
  `PublishConnection::take_keyframe_request`. A destination behind an
  Instant Delay does not pass it on: the encoder is ahead of it.

### The sound of a WHIP destination

The program encodes AAC. When a pipeline opens, each enabled WHIP
destination gets the mix it would publish encoded in Opus too, once per
mix, by whichever encoder of the build makes Opus. Nothing is encoded in
Opus while no such destination is on. A destination turned on while a
pipeline runs gets its sound at the next start; Go Live during a recording
starts one for it, with an encoder of its own (ADR-0321).

## Options considered

- **libsrt through a binding** (MPL-2.0): the reference, but a CMake and
  C++ build on every system, OpenSSL or Mbed TLS with it, and unsafe code
  of ours or of a small binding crate. The Rust library talks to it, which
  was the point.
- **`srt-runtime`, `kodecs-srt`**: also Rust without I/O; months and weeks
  old. `kodecs-srt` is worth another look: it uses the same releases of
  the cryptography crates as the rest of the graph.
- **The `webrtc` crate**: async, with its own sockets.
- **libdatachannel**, as OBS uses: C++ and CMake.
- **`ureq` for the two requests**: already in the graph, but it takes
  neither an abort nor our certificate verifier.
- **AAC or transcoding inside the WHIP transport**: browsers do not
  decode AAC over WebRTC, and an encoder in a transport would hide work
  from the pipeline's counters.

## Consequences

- Positive: both protocols reach the app with reconnection, status and
  isolation they did not need to bring.
- Negative: about 50 more packages in the graph, some in two versions
  (`aes`, `hmac`, `digest`), and `aws-lc-sys`, C and assembly, next to
  *ring*.
- Limits, accepted for now:
  - WHIP estimates no bandwidth. A link too slow for the stream loses
    pictures and asks for keyframes; the congestion policy does not see
    it. `str0m` has an estimator, which needs the bitrate to follow it.
  - The emergency slate of an Instant Delay has no Opus silence: a WHIP
    destination gets its picture alone. The delay's timeline times the Opus
    track like the AAC ones; it has to, since every delayed destination
    times all the tracks of the stream.
  - One audio track on SRT, though a transport stream holds more: no
    ingest documents a second one.
  - SRT listener and rendezvous modes, and bonding, are not offered.

## Verification

`crates/streaming/tests/srt_publish.rs` streams to a listener on loopback
made of the same crate (every picture and sound compared, encryption,
wrong passphrase and stream ID, one datagram in ten lost, a server that
hangs up or goes silent, reconnection through the service), and to ffmpeg
over libsrt with a passphrase, whose file must decode without an error.
That last one is skipped where ffmpeg is missing or has no SRT.

`crates/streaming/tests/whip_publish.rs` streams over HTTPS to an endpoint
on loopback made of the same crate: what arrives is compared (nine frames
in ten at least, since WebRTC may lose some), and the requests, a
redirection, refusals, an unknown certificate, keyframe requests and
reconnection are checked. Its Opus packets are made by the test.

`apps/desktop/src/transports_tests.rs` checks that the app's own streaming
service reaches both protocols from a saved destination, and
`sound_opus_tests.rs` that its audio plans the Opus track, over encoders
in name only, and that the app's own encoders have one for Opus.

Not verified: any platform (Restream, Dailymotion, Cloudflare, Amazon
IVS), a network with real loss or a NAT, a WHIP server by anyone else
(FFmpeg only sends WHIP), and a real Opus encoder through a session.
