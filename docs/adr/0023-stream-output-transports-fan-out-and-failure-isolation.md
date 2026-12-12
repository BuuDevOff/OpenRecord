# ADR-0023: Stream output transports, fan-out and failure isolation

- **Status:** proposed
- **Date:** 2026-12-12
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 9 (9.2 RTMP/RTMPS, 9.5 multistream
  fan-out and per-destination status, 9.6 congestion handling) and
  section 7 (encoded packets). Builds on
  [ADR-0002](0002-hexagonal-architecture.md) (layers),
  [ADR-0006](0006-capture-abstraction.md) and
  [ADR-0007](0007-media-clock-and-encode-loop.md) (std threads and
  crossbeam), and [ADR-0014](0014-destinations-platform-catalog-and-credential-storage.md)
  (destinations, `PublishTarget`, `Secret`, redaction). ADR-0024 (SRT) is
  deliberately not created; see "SRT and WHIP" below.
- **Supersedes / superseded by:** none

## Context

Open Record must publish one encoded stream to several platforms at
once: Twitch, YouTube, Kick, a custom RTMP server. Each destination is
independent. A slow, stalled or rejected destination must never block
the recording, the encoder, or any other destination, and the user must
see per destination whether it is live, reconnecting or failed, and why.

Forces and constraints:

- **Layers (ADR-0002).** The application crate may only use the
  allow-listed third-party crates (async-trait, bytes, crossbeam-channel,
  futures, thiserror, tracing). It has no tokio and no rand. Adapters
  depend on application, domain and media-core only.
- **Secrets (ADR-0014).** Anyone holding a stream key can broadcast on
  the user's channel. The key must not reach a log, an error message or
  `Debug` output. Some services also put tokens in the server URL path,
  and a key pasted into the path cannot be told apart from the path.
- **Licences and builds.** `deny.toml` allows a fixed list of licences
  (no CDLA-Permissive-2.0). Windows CI has no NASM. The toolchain is
  pinned to rustc 1.100.1.
- **No real platform in tests.** Tests connect only to loopback; a
  receiver test with `ffmpeg -listen 1` runs on Linux CI only (ffmpeg is
  not installed on the development machine).
- **Existing contracts.** `ports::streaming::StreamingPort` (an async
  `supported_providers`) had no callers in the main checkout or any
  worktree. `PublishTarget` (ADR-0014) already resolves a destination to
  protocol, server URL and key. `EncodedPacket` carries video codec,
  data, pts, dts and the keyframe flag; `ports/encoding.rs` cannot change
  in this track.

The work is split in three steps on the `track/streaming` branch:
**rtmp** (this ADR, the port and the RTMP/RTMPS adapter), **fanout**
(the application service: queues, congestion, reconnect, status) and an
end-to-end step against a real receiver on CI. The fan-out, reconnect and
status sections below are decided here and implemented in the later
steps.

## Decision

### Layering

Four layers, from the socket up:

1. **Driven port (application, `ports/streaming.rs`).** A synchronous,
   per-destination port, implemented by the adapter:

   ```rust
   pub trait PublishTransport: Send + Sync + fmt::Debug {
       fn capabilities(&self, protocol: Protocol) -> Option<TransportCaps>;
       fn connect(&self, target: &PublishTarget, layout: &StreamLayout,
                  abort: &AbortSignal)
           -> Result<Box<dyn PublishConnection>, PublishError>;
   }
   pub trait PublishConnection: Send + fmt::Debug {
       fn send(&mut self, packet: &StreamPacket) -> Result<(), PublishError>;
       fn service(&mut self) -> Result<(), PublishError>;
       fn finish(self: Box<Self>) -> Result<(), PublishError>;
       fn bytes_sent(&self) -> u64;
   }
   ```

   It replaces the async `StreamingPort` (a reported contract change).
2. **Adapter (`crates/streaming`).** An in-house RTMP/RTMPS client,
   `RtmpTransport`, on std sockets and rustls. No async runtime.
3. **Application service (`services/streaming.rs`, fanout step).**
   `StreamingService` and its session own everything above the socket:
   one queue and one worker thread per destination, the congestion
   policy, reconnects, and the status hub.
4. **Status port.** `StreamStatusPort` gives the UI a snapshot it can
   read without waiting, plus a bounded event channel.

### Port data types

The port wraps existing types instead of changing them:

- `StreamLayout { video: VideoTrackInfo, audio: Vec<AudioTrackInfo> }`,
  with `validate()`. `VideoTrackInfo` carries the codec, size, frame
  rate, optional bitrate, `decoder_config` (avcC, hvcC or av1C) and
  `nal_framing` (`AnnexB` or `LengthPrefixed`).
- `StreamPacket { track: Track, packet: EncodedPacket, disposable }`.
  `Track` is `Video` or `Audio(index)`. `disposable` marks a frame no
  other frame references; nothing sets it yet.
- `TransportCaps { video, audio, max_audio_tracks }` with `check(layout)`.
- **Failure reasons come only from fixed enums.** `StreamFailure` is
  `Copy` with a fixed `Display` text per value (NotConfigured,
  UnsupportedProtocol, UnsupportedCodec, InvalidServerUrl, HostNotFound,
  ConnectionRefused, TimedOut, ConnectionLost, Stalled, Certificate, Tls,
  Handshake, Rejected, Protocol, Internal). `PublishError` pairs it with
  `Retry::{Allowed, Never}`. No error ever carries text from a socket, a
  TLS library or a server, so it cannot carry a key, a URL path or a
  localised OS message.
- `AbortSignal`: a clonable cancellation token plus one registered
  `Interrupt`. Registering after the abort interrupts at once.
- `LinkStatus` (Idle, Connecting, Live { bitrate, dropped frames,
  congested }, Reconnecting { attempt, next delay, reason }, Stopping,
  Stopped, Failed { reason }), `OutputCounters` and `DestinationStatus`.

**Framing contract for encoders** (notably the GPU track's NVENC
backend): video packets are Annex B or length-prefixed as declared in
`VideoTrackInfo::nal_framing`, and `decoder_config` is avcC, hvcC or
av1C, as `VideoEncoder::codec_config` already documents. The adapter
converts Annex B to 4-byte length prefixes and rewrites the
`lengthSizeMinusOne` of the configuration record to match.

### Threading and I/O: std sockets, one thread per destination

No tokio: the application allow-list excludes it, the pipeline is
already std threads plus crossbeam (ADR-0006, ADR-0007), RTMP is one
TCP stream per destination at about 100 messages per second, and rustls
works with blocking and non-blocking std sockets. Bridging crossbeam
queues into an async runtime would add complexity without benefit.

**Deviation from the first design, with evidence.** The design used
blocking writes with `SO_SNDTIMEO` = stall timeout, and stopped a
blocked write by shutting down a `try_clone`d `TcpStream` from the
stopping thread. A probe on the development machine (Windows 11,
loopback, a server that accepts and never reads, `SO_SNDTIMEO` 10 s)
showed that `shutdown(Both)` does **not** wake a blocked `send` on
Windows: the write failed only at the timeout ("write error after
9.9998006s ... kind TimedOut"), 7 s after the shutdown ("write returned
6.9996018s after shutdown"). The OS error text was localised (French on
that machine), which also confirms that socket error texts must never be
forwarded. Microsoft documents that after an `SO_RCVTIMEO` or
`SO_SNDTIMEO` timeout the connection is in an indeterminate state and
should be closed.

So the socket is **non-blocking for its whole life**, behind a paced
wrapper (`crates/streaming/src/link.rs`):

- A write that would block sleeps 1 ms, doubling to 8 ms, and checks the
  abort signal and a limit on every attempt. While live, a write that
  makes no progress for `stall_timeout` (10 s) fails with `Stalled`;
  during setup, every read and write fails with `TimedOut` at the setup
  deadline.
- Reads never wait inside the socket. `poll_read` returns what is
  available; the connection handles server messages before each `send`
  and on every `service()` call.
- The abort still registers an interrupt that shuts the socket down, so
  the server sees the end at once. The same probe with paced writes
  returned a blocked write 6.25 ms and a blocked read 7.27 ms after the
  abort; the integration test measures 5 to 6 ms for a blocked `send`
  (see Verification).
- This also removes the first design's switch between blocking and
  non-blocking modes on every poll.

Setup limits: `connect_timeout` (5 s) per resolved address, and
`setup_timeout` (15 s) from the start of the attempt to
`NetStream.Publish.Start`. Name resolution has no timeout in std; the
abort signal is checked before and after it (a stated risk).

### RTMP wire format (`crates/streaming/src`)

- **Handshake** (RTMP 1.0 section 5.2, simple handshake): C0 = 3; C1 =
  time, four zero bytes, 1528 non-cryptographic random bytes; read S0 and
  S1, send C2 echoing S1's time and random bytes with time2 = when S1 was
  read; read S2. A wrong S0 version fails with `Handshake`.
- **Chunking** (section 5.3): every message starts with a type 0 header,
  continuations use type 3. No delta compression: a few bytes per
  message, much simpler and safer. Basic headers for chunk stream ids
  2-63, 64-319 and 320-65599; little-endian message stream id. Timestamps
  at or above 0xFFFFFF use the extended field, repeated in every type 3
  continuation (section 5.3.1.3; FFmpeg's `rtmppkt.c` does the same).
  Timestamps are milliseconds and wrap at 2^32.
- **Chunk size:** Set Chunk Size right after the handshake, 4096 by
  default (what OBS uses), configurable 128 to 65 536, bit 31 zero.
- **Chunk streams:** 2 control, 3 connection commands, 5 stream commands
  and data, 4 audio, 6 video.
- **Commands** (FFmpeg's client order): `connect` (transaction 1) with
  `app`, `type` "nonprivate", `flashVer` "FMLE/3.0 (compatible;
  OpenRecord/<version>)" and `tcUrl`, plus `fourCcList` and
  `videoFourCcInfoMap` {fourcc: CanEncode} for HEVC and AV1;
  `releaseStream` (2) and `FCPublish` (3), de facto commands outside the
  specification whose replies and `_error` are ignored; `createStream`
  (4), whose `_result` gives the stream id, never assumed to be 1;
  `publish(0, null, name, "live")` on that stream, then wait for
  `onStatus` `NetStream.Publish.Start`; then
  `@setDataFrame("onMetaData", ECMA array)` on data message type 18 with
  duration, width, height, videodatarate, framerate, videocodecid,
  audiodatarate, audiosamplerate, audiosamplesize, stereo, audiocodecid
  and encoder. `finish()` sends `FCUnpublish` (6) and `deleteStream` (7),
  then a TLS `close_notify` for RTMPS, a TCP half-close, and reads until
  the server closes or `close_timeout` (2 s) passes.
- **Inbound:** Set Chunk Size, Abort and Acknowledgement are applied;
  Window Acknowledgement Size makes the client send an Acknowledgement
  every window of received bytes; Set Peer Bandwidth is answered with
  Window Acknowledgement Size when the window changed; PingRequest gets a
  PingResponse with the same timestamp; StreamBegin is ignored. An
  `onStatus` at level error, a `close` command or EOF while live is
  `ConnectionLost`. Inbound messages are capped at 1 MiB and 64 chunk
  streams. Status codes are matched against a fixed allow-list (connect
  success, rejected and closed; publish start and bad name; unpublish
  success); descriptions are never read, because servers echo the stream
  name in them. Values a command carries after an AMF type the client
  does not decode are dropped instead of failing the connection.
- **Media** (layouts cross-checked against FFmpeg `flv.h` and
  `flvenc.c`): H.264 in legacy AVC tags (0x17/0x27, AVCPacketType, signed
  24-bit composition time, 4-byte length-prefixed NAL units, access unit
  delimiters dropped); AAC in 0xAF tags; HEVC and AV1 through Enhanced
  RTMP v2 (`0x80 | frame type | packet type`, FourCC `hvc1` or `av01`;
  HEVC uses CodedFramesX when pts equals dts; AV1 never carries a
  composition time, temporal delimiters are stripped, and an av1C without
  `configOBUs` gets the keyframe's sequence header appended). The
  `videocodecid` of an enhanced stream is the FourCC as a number. Only
  the first audio track is carried (`max_audio_tracks` = 1); VP8 and VP9
  are not offered over RTMP.
- **Start and timestamps:** nothing is sent before the first video
  keyframe; the sequence headers go out just before it. Each connection,
  reconnections included, rebases its timestamps on its own first
  keyframe so it starts at 0; earlier timestamps clamp to 0.

### URL and key composition

`scheme://host[:port]/path[?query]`, default port 1935 for `rtmp` and
443 for `rtmps`. With a key: app = the path and query without leading or
trailing `/`, stream name = the key verbatim (a suffix such as Twitch's
`?bandwidthtest=true` included). Without a key (custom server) the last
path segment is the stream name. `tcUrl` = `scheme://host[:port]/app`.
The Twitch form `rtmps://ingest.global-contribute.live-video.net/app/`
gives app `app` and no double slash. A URL without an app, with a `//`
inside the app, with userinfo, a fragment, whitespace or control
characters is `InvalidServerUrl` (fatal). The rules are unit-tested
against every fixed RTMP and RTMPS URL of the platform catalog.

The key lives only in a `Secret` inside `Endpoint`. It is exposed only
while AMF-encoding `releaseStream`, `FCPublish`, `publish` and
`FCUnpublish`; the `connect` body (app and `tcUrl`) is treated the same
way. Those scratch buffers are overwritten afterwards (best effort, with
the caveats of `Secret`). `Debug` and tracing show only
`scheme://host:port` (`Endpoint::origin`), for the reason given in
ADR-0014.

### TLS

- **rustls 0.23** without default features (`ring`, `std`, `tls12`),
  with the *ring* provider passed explicitly through
  `ClientConfig::builder_with_provider`, and **rustls-platform-verifier
  0.7** through `with_platform_verifier()`: Windows CryptoAPI, macOS
  Security.framework, the system bundle plus webpki on Linux.
- **Why ring, not aws-lc-rs:** ring builds with a C compiler alone on
  the three CI systems; aws-lc-sys needs NASM on Windows x86_64 (or the
  opt-in prebuilt objects), and Windows CI has no NASM step. The cost:
  rustls deprecated `crypto::ring::default_provider` in 0.23.48 ("no
  support for post-quantum algorithms"). It is used in exactly one
  function of the adapter (and one of the test server) under
  `#[allow(deprecated)]` with that justification: classical ECDHE is
  enough for ingest RTMPS. Switch to aws-lc-rs (prebuilt NASM objects or
  a NASM CI step) if rustls removes ring or post-quantum key exchange
  becomes a requirement.
- **Why the platform verifier, not webpki-roots:** it uses the OS trust
  store, including enterprise and proxy roots, with revocation checks on
  Windows and macOS; static roots go stale; and webpki-roots is
  CDLA-Permissive-2.0, which `deny.toml` does not allow.
- `TlsTrust::{Platform, Roots(Arc<RootCertStore>)}` only chooses the
  trust anchors. `Roots` exists for tests and private authorities and
  uses rustls' own WebPKI verifier. There is no variant, option or
  environment variable that disables verification.
- SNI and the name check use the URL host; IP addresses match IP SANs.
- A certificate failure is `Retry::Never`: never retried, never
  downgraded to plain RTMP. Incompatible peers and received alerts are
  fatal `Tls`; other TLS errors are retryable `Tls`.
- The configuration is built on the first RTMPS connection, so a host
  without a usable trust store fails that destination, not the startup.
- The client drives `ClientConnection` itself instead of rustls'
  `Stream`, which swallows I/O errors in some paths, so every failure is
  classified.

### Fan-out queue and congestion (fanout step)

- One `Mutex<VecDeque>` plus `Condvar` per destination, bounded by media
  duration and bytes, not by packet count. (A single bounded channel with
  `try_send` cannot keep audio while dropping video.)
- `push()` from any producer thread locks each destination briefly,
  applies the policy, enqueues and notifies. No I/O, no waiting on a
  worker: recording and the other destinations can never block on a slow
  one. Track indexes outside the layout and non-monotonic dts per track
  are rejected and counted.
- Policy, with OBS' thresholds (behaviour only, no code): when the dts
  span of queued video exceeds 700 ms, drop queued and incoming
  disposable video until the next keyframe; above 900 ms (at least 200 ms
  above the first threshold), remove every queued non-key video packet
  and skip inter frames until the next keyframe. Audio is never dropped
  selectively. If audio alone still exceeds `max_queue_bytes` (32 MiB) or
  the writer stalls, the queue is cleared and the destination reconnects
  or resumes at the next keyframe.
- While not live, pushed packets are discarded (counted); after each
  (re)connect the first accepted packet must be a video keyframe. A
  `wants_keyframe()` flag lets a future pipeline request one.
- `OutputCounters`: bytes_sent, video_frames_sent, audio_packets_sent,
  dropped_disposable, dropped_gop, discarded_offline, rejected,
  congestion_events, reconnects, queued_ms, queued_bytes.

### Reconnect, stop and status (fanout step)

- The worker drives the domain `DestinationState::apply` with
  `ReconnectPolicy` (1 s doubling to 30 s, 10 attempts) and a new
  `ReconnectPolicy::jittered_delay_before` (equal jitter: a delay in
  [base/2, base], never above the cap), with an injectable jitter source
  hashed with std `RandomState` (no rand crate).
- Retryable: refused, timeout, DNS failure, reset or EOF, stall,
  protocol error. Fatal: certificate errors, unsupported protocol or
  codec, invalid URL, not configured. A rejected connect or publish is
  fatal on the first connection (wrong key or app) and retried during a
  reconnect, because a stale session may still hold the stream name.
  The transport reports a rejection as fatal; the service applies this
  rule.
- `stop(self)` closes the queues, lets workers drain for up to 2 s, calls
  `finish()`, reports Stopping then Stopped, then aborts and joins what is
  left. `abort(self)` interrupts at once; `Drop` aborts and joins. No
  detached threads.
- `StatusHub`: a snapshot under a mutex plus subscribers on bounded(64)
  crossbeam channels fed with `try_send`. Live updates every second
  (bitrate from `bytes_sent()`, RTMP bytes without TLS overhead). The UI
  never waits on a worker.
- Destinations that fail to resolve start as Failed(NotConfigured); SRT
  and WHIP as Failed(UnsupportedProtocol); unsupported codecs as
  Failed(UnsupportedCodec), all without network I/O.

### SRT and WHIP

**SRT is not implemented in this track, and ADR-0024 is not created.**
srt-tokio 0.4.4 (Apache-2.0) was last released on 2024-05-31, its README
says it is not production ready with frequent breaking changes, and it
requires tokio; libsrt bindings need a C/C++ build with an SSL library.
An in-house SRT needs: an HSv5 caller with SYN cookie; StreamID
(`#!::r=...,m=publish`); ACK, ACKACK and NAK with retransmission, TSBPD
latency and LiveCC pacing; key material with PBKDF2, AES key wrap and
AES-CTR; an MPEG-TS muxer (PAT/PMT, PES, PCR) for H.264, HEVC and AAC;
the passphrase credential kind of TASK 9.3b, which does not exist yet;
and a loopback test with an SRT listener on CI. The reference is the
expired individual draft draft-sharabayko-srt-01.

**WHIP is out of scope.** WebRTC carries Opus, not AAC, and the audio
track does not deliver Opus yet. It needs an HTTPS offer/answer client
(RFC 9725), RTP packetization and bandwidth estimation tied to the
encoder. The clean candidate is str0m 0.26.0 (MIT OR Apache-2.0,
sans-IO); its default aws-lc-rs backend would need the same NASM
handling on Windows.

SRT and WHIP destinations fail per destination with
`UnsupportedProtocol`: `RtmpTransport::capabilities` returns `None` for
them and `connect` refuses them before any I/O.

### Composition root (fanout step)

`apps/desktop` constructs `Arc<StreamingService>` over
`Arc<RtmpTransport>` with the default `RtmpConfig` and keeps it alive.
No UI change in this track; the UI field for `StreamStatusPort` is a
follow-up for the UI track.

## Options considered

### Option A — tokio and an async RTMP stack

- Pros: one runtime for many sockets; timers and cancellation built in.
- Cons: tokio is not on the application allow-list; the pipeline is std
  threads plus crossbeam; bridging the queues adds complexity; a handful
  of destinations does not need it.

### Option B — blocking sockets with `SO_SNDTIMEO`, interrupt by shutdown (first design)

- Pros: simple blocking writes.
- Cons: on Windows a shutdown from another thread did not wake a blocked
  `send` (measured, see above), so stop latency would be the stall
  timeout; the connection is indeterminate after a timeout on Windows.

### Option C — non-blocking sockets with paced waits (chosen)

- Pros: abort latency of a few milliseconds on every platform; one
  socket mode for the whole connection; stall and setup limits enforced
  in one place.
- Cons: a blocked writer wakes up to 125 times a second (8 ms pauses)
  while blocked; negligible at RTMP rates.

### TLS provider: aws-lc-rs vs ring

- aws-lc-rs: rustls' default with post-quantum key exchange, but NASM on
  Windows CI. ring (chosen): C compiler only; deprecated in rustls
  0.23.48; one `#[allow(deprecated)]`.

### Trust anchors: webpki-roots vs rustls-platform-verifier

- webpki-roots: static, goes stale, CDLA-Permissive-2.0 (not allowed).
  Platform verifier (chosen): OS store, enterprise roots, revocation on
  Windows and macOS; MIT OR Apache-2.0.

## Consequences

- Positive: each destination is isolated by its own thread, queue and
  connection; a failure is a fixed, secret-free reason; RTMPS cannot be
  downgraded; HEVC and AV1 can be published through Enhanced RTMP.
- Real-server behaviour is inferred: no platform is contacted, so
  compatibility rests on RTMP 1.0, Enhanced RTMP v2, FFmpeg's client and
  server, and the fake server. `releaseStream`, `FCPublish` and
  `@setDataFrame` are conventions outside the specification.
- The ring provider is deprecated in rustls; a future rustls could drop
  it, forcing aws-lc-rs and a Windows CI change.
- Stop latency is bounded by `connect_timeout` while a SYN is in flight
  and by OS name resolution, which has no timeout in std.
- The per-connection timestamp rebase is common practice, but some
  ingests could behave differently.
- The disposable drop level does nothing until an encoder sets
  `StreamPacket::disposable`; until then congestion handling drops to the
  next keyframe.
- Retrying rejections during a reconnect wastes the attempt budget if a
  key was revoked mid-stream.
- RTMPS fails with Certificate or Tls, with no fallback, on a host
  without a CA bundle or behind a misconfigured proxy. The Windows
  verifier may fetch CRL or OCSP data for real servers.
- AV1 OBU parsing is duplicated from `crates/muxing`, because adapters
  cannot share code.
- One worker thread per destination; fine for about ten destinations.
- Follow-ups: the fanout step (service, status, composition root), the
  receiver end-to-end tests on CI, a `UiServices` field for the status
  port (UI track), SRT and WHIP as above.

## Verification

Run for the rtmp step on the development machine (Windows 11, rustc
1.100.1, cargo-deny 0.20.2; no ffmpeg):

- `cargo fmt --all -- --check`: no output, exit 0.
- `cargo clippy -p openrecord-application -p openrecord-streaming
  --all-targets -- -D warnings`: no warnings, exit 0.
- `cargo test -p openrecord-application -p openrecord-streaming`:
  application 67 passed (11 for the streaming port); streaming unit
  tests 74 passed (byte layouts of every message written, URL and key
  composition over the catalog, AMF0, chunking, handshake, FLV, NAL and
  AV1 conversion, TLS classification, paced socket behaviour);
  `rtmp_publish` 14 passed; `rtmps_publish` 3 passed; `secrets` 1
  passed.
- The integration tests run against an in-process fake server whose
  handshake, chunk parser and AMF0 code are written independently of the
  client. They cover the full command sequence and every message byte,
  the stream id from `createStream` (7), extended timestamps
  (0xFFFFFE, 0xFFFFFF, 0x01000005) with the field repeated in every
  continuation, the server's chunk size, Acknowledgements and the Set
  Peer Bandwidth reply, PingResponse, rejected connect and publish
  (fatal), an ignored `releaseStream` error, a server close
  (`ConnectionLost`) and a new connection starting at timestamp 0, a
  stalled server (`Stalled`), a silent server (`TimedOut`), a wrong
  handshake version, HEVC and AV1 over Enhanced RTMP (the av1C gains
  the keyframe's sequence header, temporal delimiters are stripped),
  RTMPS with a trusted test
  authority, and RTMPS rejections for another authority or another name
  with 0x16 as the first byte on the wire and no RTMP byte after it.
- The abort of a `send` blocked by a stalled server returned after
  5.17 ms, 5.60 ms and 6.07 ms in three runs
  (`cargo test -p openrecord-streaming --test rtmp_publish a_stalled --
  --nocapture`).
- `secrets`: a global TRACE subscriber captured every event of a plain
  RTMP session to a private path, an RTMPS session to `/app/`, a
  rejected publish, a refused connection and an invalid URL. The marker
  event "rtmp publishing" with the origin was present for both sessions,
  and neither the key nor the URL path appeared in the logs, in error
  `Display` or `Debug`, or in the `Debug` of the connection, endpoint or
  transport, although the fake server echoes the key in its status
  descriptions.
- The Linux-only `TlsTrust::Platform` test was compiled and passed
  clippy on Windows with its `cfg` removed temporarily; it was not run.
- Two mutations were checked to fail the tests: not repeating the
  extended timestamp in continuations failed
  `large_timestamps_use_and_repeat_the_extended_field`, and logging the
  stream name failed `nothing_shows_the_key_or_the_path`.
- `cargo run -p xtask -- check-architecture`: "architecture check
  passed: 20 workspace crates respect ADR-0002 and ADR-0004".
- `cargo deny check` after the Cargo.lock change: "advisories ok, bans
  ok, licenses ok, sources ok", with duplicate-version warnings only.
  `cargo tree` shows no aws-lc-rs, aws-lc-sys or webpki-roots;
  webpki-root-certs is only a wasm32 dependency of the platform verifier
  and is not built for the shipped targets.

## Not verified

- Publishing to any real platform (forbidden by the track rules).
- RTMPS through the Windows or macOS OS verifier against a real,
  CA-signed server. The Linux-only test that `TlsTrust::Platform` rejects
  a private authority runs on Linux CI only.
- Linux and macOS builds and tests of the adapter (CI only).
- HEVC and AV1 against a real receiver; the receiver end-to-end tests
  with ffmpeg and ffprobe belong to a later step and run on Linux CI.
- Sessions longer than 4.66 hours beyond the extended-timestamp unit and
  loopback tests; real-network congestion and loss.

## Compliance and license notes

New normal dependencies of `openrecord-streaming`: rustls 0.23 (Apache-2.0
OR ISC OR MIT) and rustls-platform-verifier 0.7 (MIT OR Apache-2.0), with
ring 0.17 (Apache-2.0 AND ISC), rustls-webpki (ISC), rustls-pki-types
(MIT OR Apache-2.0), untrusted (ISC) and per-target crates (windows-sys,
rustls-native-certs and openssl-probe on Linux, security-framework on
macOS). Dev-only: rcgen 0.14 (MIT OR Apache-2.0), tracing-subscriber,
socket2 0.6. All pass `deny.toml`. OBS' `rtmp-stream.c` (GPL) was read
for behaviour only; no code was copied. `crates/streaming` keeps
`#![forbid(unsafe_code)]`; all FFI stays inside ring and the platform
verifier.

## References

- Adobe RTMP 1.0 specification (December 2012):
  <https://veovera.org/docs/legacy/rtmp-v1-0-spec.pdf>
- Enhanced RTMP v2: <https://veovera.org/docs/enhanced/enhanced-rtmp-v2>;
  index of the specifications: <https://github.com/veovera/enhanced-rtmp>,
  <https://veovera.org/docs/legacy/>
- FFmpeg:
  <https://raw.githubusercontent.com/FFmpeg/FFmpeg/master/libavformat/rtmpproto.c>,
  <https://raw.githubusercontent.com/FFmpeg/FFmpeg/master/libavformat/rtmppkt.c>,
  <https://raw.githubusercontent.com/FFmpeg/FFmpeg/master/libavformat/flv.h>,
  <https://raw.githubusercontent.com/FFmpeg/FFmpeg/master/libavformat/flvenc.c>,
  <https://raw.githubusercontent.com/FFmpeg/FFmpeg/master/Changelog>,
  <https://ffmpeg.org/ffmpeg-protocols.html>
- Twitch ingest endpoints: <https://ingest.twitch.tv/ingests>
- OBS (behaviour only, no code copied):
  <https://raw.githubusercontent.com/obsproject/obs-studio/master/plugins/obs-outputs/rtmp-stream.c>
- rustls-platform-verifier README:
  <https://github.com/rustls/rustls-platform-verifier>
- crates.io metadata: <https://crates.io/api/v1/crates/rustls>,
  <https://crates.io/api/v1/crates/rustls-platform-verifier>,
  <https://crates.io/api/v1/crates/rcgen>,
  <https://crates.io/api/v1/crates/srt-tokio>,
  <https://crates.io/api/v1/crates/str0m>
- aws-lc-rs Windows requirements:
  <https://aws.github.io/aws-lc-rs/requirements/windows.html>
- Winsock `SOL_SOCKET` options:
  <https://learn.microsoft.com/en-us/windows/win32/winsock/sol-socket-socket-options>
- Timeouts, retries and backoff with jitter:
  <https://builder.aws.com/content/3EumjoZascWd1oZiEgL8ORlv3qE/timeouts-retries-and-backoff-with-jitter>
- srt-rs README: <https://github.com/russelltg/srt-rs>; SRT draft:
  <https://datatracker.ietf.org/doc/draft-sharabayko-srt/>
- The FLV 10.1 and AMF0 PDFs were fetched for the design but are
  encrypted and were not read; FFmpeg's `flv.h`, `flvenc.c` and
  `rtmppkt.c` were used instead.
