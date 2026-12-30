# ADR-0023: Stream output transports, fan-out and failure isolation

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-12
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 9, by bullet position (9.2 RTMP/RTMPS
  and reconnect, 9.4 start/stop and connection status, 9.6 local direct
  fan-out, 9.7 isolation and congestion, 9.9 local receivers) and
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
(the application service: queues, congestion, reconnect, status) and
**receiver-e2e** (an end-to-end test against ffmpeg as a real receiver,
run on Linux CI, and the SRT and WHIP evaluation). The fan-out,
reconnect and status sections below were decided in the rtmp step and
are implemented, with the refinements they state, in the fanout step.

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
  specification whose replies and `_error` are ignored, matched by
  transaction id whenever they arrive, live included; `createStream`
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

- One lane per destination (`services/streaming/lane.rs`): a
  `Mutex<PacketQueue>` plus a `Condvar`, bounded by media duration and
  bytes, not by packet count. (A single bounded channel with `try_send`
  cannot keep audio while dropping video.) Every decision is made in
  `PacketQueue` (`services/streaming/queue.rs`), a pure structure tested
  on its own.
- `StreamSession::push()` (or a cloned `StreamSink`) from any producer
  thread locks each lane's queue briefly, applies the policy, enqueues
  and notifies. No I/O, no status broadcast and no waiting on a worker:
  recording and the other destinations can never block on a slow one.
  The worker holds the queue lock only to pop or to wait, never while
  sending. A lane's queue lock, its link-info lock and the hub's locks
  are never nested.
- Validation comes first, also while offline: an audio track index
  outside the layout, a dts without a valid time base, or a dts going
  backwards on its track is rejected and counted (`rejected`). Audio
  tracks beyond what the transport carries (RTMP: one) are ignored
  without a count.
- Policy, with OBS' thresholds (behaviour only, no code): before a video
  packet joins the queue, the dts span of the queued video is measured.
  Above 700 ms, queued and incoming disposable video is dropped until the
  next keyframe; above 900 ms (`CongestionPolicy::normalized` keeps it at
  least 200 ms above the first threshold), every queued non-key video
  packet is removed and inter frames are skipped until the next keyframe.
  A keyframe ends the drop level. Entering a drop level from none counts
  one `congestion_events`. Audio is never dropped selectively.
- When the queued bytes still exceed `max_queue_bytes` (32 MiB), the
  queue is cleared (video counted in `dropped_gop`, audio in the new
  `dropped_audio`), the lane waits for the next keyframe and drops what
  comes before it, and the session raises `wants_keyframe()`. A writer
  that stalls is handled by the transport instead: `Stalled` ends the
  connection and the destination reconnects.
- While not live, pushed packets are discarded and counted
  (`discarded_offline`), and so are the packets still queued when a
  connection ends. After each (re)connect the first accepted packet must
  be a video keyframe; going live also raises `wants_keyframe()`, which a
  future pipeline reads (and clears) to force one.
- `OutputCounters`: bytes_sent, video_frames_sent, audio_packets_sent,
  dropped_disposable, dropped_gop, dropped_audio, discarded_offline,
  rejected, congestion_events, reconnects, queued_ms, queued_bytes.
  `dropped_audio` is a compatible addition to the port of the rtmp step.

### Reconnect, stop and status (fanout step)

- `StreamingService::new(transport, StreamingConfig)` and
  `start(resolved, layout) -> StreamSession`. One session at a time per
  service (`AlreadyStreaming`); an invalid layout or a destination listed
  twice is refused before anything starts. Each destination that can
  connect gets a worker thread named `openrecord-stream-{id}`.
- The worker (`services/streaming/worker.rs`) drives the domain
  `DestinationState::apply` with `ReconnectPolicy` (1 s doubling to 30 s,
  10 attempts) and `ReconnectPolicy::jittered_delay_before` (equal
  jitter: a delay in [base/2, base], never above the cap). The jitter
  source is injectable (`JitterSource`): `RandomJitter` hashes the
  destination, the attempt and the time with std `RandomState` (no rand
  crate); `FixedJitter` makes tests exact. The backoff waits on the
  lane's condition variable, never in `thread::sleep`, so a stop ends it
  at once.
- Retry rule (`is_retryable`): never retried, whatever the transport
  says: not configured, unsupported protocol or codec, invalid URL,
  certificate errors, internal errors. A rejected connect or publish is
  retried only once the destination has been live in this session,
  because a stale session on the server may still hold the stream name;
  before that it means a wrong key or app and fails at once, including a
  rejection after earlier refused attempts. (This refines "retried during
  a reconnect" of the rtmp step.) Everything else follows the
  transport's hint: refused, timeout, DNS failure, reset or EOF, stall
  and protocol errors are retryable. The stop flags are checked before a
  failure is classified, because an abort surfaces as a failed `send`.
- `stop(self)` closes every lane. Destinations that are not live
  (connecting or waiting to reconnect) are aborted at once; live ones
  send what is queued and call `finish()` within one shared
  `stop_drain` deadline (2 s), reporting Stopping then Stopped. What is
  left is then aborted, and every thread is joined. An interrupted
  connection is dropped without `finish()`. `abort(self)` interrupts at
  once; `Drop` aborts and joins. No detached threads. A worker that
  panicked is reported as Failed(Internal).
- `StatusHub`: the session's lanes under a mutex plus subscribers on
  bounded(64) crossbeam channels fed with `try_send`; disconnected
  subscribers are pruned. The snapshot reads each lane's queue counters
  at the time of the call, so a destination whose worker is blocked in
  `send` still shows its drops and `congested`. Live updates every
  `status_interval` (1 s; bitrate from `bytes_sent()`, RTMP bytes without
  TLS overhead). The UI never waits on a worker. The last session's
  statuses stay readable until the next start.
- Destinations that fail to resolve start as Failed(NotConfigured), or as
  Failed(InvalidServerUrl) when their server URL is refused; SRT
  and WHIP as Failed(UnsupportedProtocol); unsupported codecs as
  Failed(UnsupportedCodec), all without network I/O.
- Logs carry the destination id and fixed enums only: Reconnecting and
  Failed at warn, other transitions at info, Live updates at debug.

### SRT and WHIP (evaluated in the receiver-e2e step)

**SRT is not implemented in this track, and ADR-0024 is not created.**
The reasons, re-checked on 2026-12-12:

- **No usable crate.** srt-tokio is still at 0.4.4 (Apache-2.0),
  released on 2024-05-31 (crates.io API, read on 2026-12-12). Its README
  says it is not production ready and has frequent breaking changes. It
  requires tokio, which the pipeline does not use (see "Threading and
  I/O").
- **libsrt bindings** need a C/C++ build with an SSL library on the
  three CI systems, and FFI outside the adapters' current scope.
- **The specification** is the expired individual Informational draft
  draft-sharabayko-srt-01, not an RFC.
- **The size of an in-house build.** It is larger than the whole RTMP
  client of this track, and none of it can be checked against a real
  receiver here.

Requirements for the track that takes SRT on (each one a separate
piece of work):

1. An HSv5 caller handshake with the SYN cookie exchange and the
   StreamID extension (`#!::r=<resource>,m=publish`), which ingests use
   to carry the stream key.
2. Live-mode transmission: ACK, ACKACK and NAK with retransmission,
   TSBPD latency and LiveCC pacing, on a UDP socket with the same
   paced, abortable I/O as `link.rs`.
3. Encryption: key material from the passphrase with PBKDF2, AES key
   wrap, and AES-CTR for payloads (RustCrypto crates, to be checked
   against `deny.toml`).
4. An MPEG-TS muxer (PAT, PMT, PES, PCR, continuity counters) for
   H.264, HEVC and AAC, because SRT carries a TS, not FLV tags.
5. The SRT passphrase credential kind of TASK 9.3b in the destinations
   store (ADR-0014), which does not exist yet; the passphrase gets the
   same redaction rules as a stream key.
6. A loopback test against an SRT listener, for example
   `ffmpeg -i "srt://127.0.0.1:<port>?mode=listener"` on Linux CI.
   Whether CI's ffmpeg is built with libsrt was **not checked** in this
   track.
7. Its own ADR (ADR-0024 or later) with the choice between an in-house
   stack and bindings.

**WHIP is out of scope.** WebRTC carries Opus, not AAC, and the audio
track does not deliver Opus yet. It needs an HTTPS offer/answer client
(RFC 9725), ICE, DTLS-SRTP, RTP packetization, and bandwidth estimation
tied to the encoder. The clean candidate is str0m 0.26.0 (MIT OR
Apache-2.0, sans-IO); its default aws-lc-rs backend would need the same
NASM handling on Windows as rustls' default.

SRT and WHIP destinations fail per destination with
`UnsupportedProtocol`: `RtmpTransport::capabilities` returns `None` for
them and `connect` refuses them before any I/O.

### Receiver end-to-end test (receiver-e2e step)

`crates/streaming/tests/receiver_e2e.rs` publishes through the whole
stack (`StreamingService`, the worker, `RtmpTransport`) to
`ffmpeg -listen 1 -timeout 30 -i rtmp://127.0.0.1:<port>/live/<key>
-c copy out.mkv`, then decodes the file with
`ffprobe -count_frames`.

- **Streams.** H.264 Constrained Baseline generated in test code
  (`tests/support/h264.rs`): 64x64, 30 fps, IDR pictures of 16 I_PCM
  macroblocks every 30 frames, P pictures that skip all 16 macroblocks,
  Annex B with access unit delimiters, SPS and PPS before each IDR. With
  it, silent AAC-LC at 48 kHz mono (`tests/support/aac.rs`: the
  AudioSpecificConfig `11 88` and the 4-byte frame `01 40 20 07`, one
  single channel element with `max_sfb` = 0). This is the legacy AVC and
  AAC path real ingests use, bit-exact and without a codec library. The
  second stream is 30 frames of AV1 from rav1e (`openrecord-encoding`
  as a dev-dependency) over Enhanced RTMP, the only check of the
  enhanced tags against a real demuxer.
- **Hand-derived vectors.** The generator's bytes are checked against
  vectors derived by hand from the H.264 syntax tables (SPS
  `67 42 C0 1E DA 10 99`, PPS `68 CE 3C 80`, P slice
  `41 9A 22 82 30` at frame_num 1, the IDR slice header and its exact
  length), and a bit reader parses every NAL unit back, in the order
  FFmpeg's `cbs_h264_syntax_template.c` reads it, to its stop bit.
- **Gate.** `OPENRECORD_REQUIRE_FFMPEG=1` (set on the Linux CI job,
  which installs ffmpeg) makes a missing `ffmpeg` or `ffprobe` a test
  failure. `0` (set on the Windows and macOS CI jobs) skips the two
  ffmpeg tests without looking for the tools, so they run on Linux CI
  only even if a runner image ships ffmpeg. Unset (a developer machine),
  they run when both tools are installed. A skipped test prints a
  SKIPPED line and passes. The variable is separate from
  `OPENRECORD_REQUIRE_FFPROBE` because these tests need the ffmpeg
  binary as a receiver.
- **Assertions.** ffmpeg's stderr must not contain its listen-mode
  warnings for a wrong app, an unexpected stream name or a C2 that does
  not echo S1 (`rtmpproto.c`). ffprobe must print nothing at error level
  and report h264 64x64 yuv420p with exactly 60 frames, AAC at 48 kHz
  with one channel and at least one frame fewer than were sent, and
  about 2 s; for AV1, av1 160x90 with exactly 30 frames, video only.
  ffmpeg's exit status is printed, not asserted: its listen mode has no
  handler for `FCUnpublish` or `deleteStream` and ends on the closed
  socket, which `fftools/ffmpeg_demux.c` treats as the end of the input
  unless `-xerror` is set.
- **Start-up race.** The session starts with a 50 ms to 500 ms
  reconnection policy (50 attempts) and waits up to 20 s for Live before
  pushing; a refused attempt never reaches ffmpeg, so it does not use
  its single accept. Packets are pushed at their real-time instants.
- **The same streams to the fake server.** Two more tests publish the
  same packets to the in-process fake server on every platform and
  check every tag body (access unit delimiters dropped, 4-byte lengths,
  sequence headers first, AV1 sequence header appended, temporal
  delimiters stripped) and every timestamp. A CI failure can then be
  attributed to the sender or the receiver.
- **Why ffmpeg's native RTMP.** FFmpeg's own RTMP protocol has the
  listen mode; librtmp does not. Debian's ffmpeg package does not enable
  librtmp because the "built-in RTMP support is better, and has listen
  mode" (Debian's README.Debian for ffmpeg). Ubuntu's package derives
  from Debian's; that CI's ffmpeg accepts `-listen` is verified only
  when CI runs.

### Composition root (fanout step)

`apps/desktop` constructs `Arc<StreamingService>` over
`Arc<RtmpTransport>` with the default `RtmpConfig` and
`StreamingConfig::default()`, and keeps it alive across
`openrecord_ui::run`. Construction does no I/O and starts no thread;
nothing starts a stream yet. No UI change in this track; the UI field
for `StreamStatusPort` is a follow-up for the UI track.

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
- Retrying rejections after the destination was live wastes the attempt
  budget if a key was revoked mid-stream.
- Encoded packets are cloned once per destination but the last; the
  payload is a reference-counted `Bytes`, so a clone copies no media.
- RTMPS fails with Certificate or Tls, with no fallback, on a host
  without a CA bundle or behind a misconfigured proxy. The Windows
  verifier may fetch CRL or OCSP data for real servers.
- AV1 OBU parsing is duplicated from `crates/muxing`, because adapters
  cannot share code.
- One worker thread per destination; fine for about ten destinations.
- The receiver end-to-end tests run only where ffmpeg is installed
  (Linux CI). A mistake in the generated H.264 or AAC, or a receiver
  behaviour the fake server does not model, shows up only there.
- Follow-ups: the first CI run of the receiver end-to-end tests, a
  `UiServices` field for the status port and the stream controls (UI
  track), a pipeline that feeds `StreamSession::push` and honours
  `wants_keyframe()`, SRT and WHIP as above.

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

Run for the fanout step on the same machine:

- `cargo fmt --all -- --check`: no output, exit 0.
- `cargo clippy -p openrecord-domain -p openrecord-application
  -p openrecord-streaming --all-targets -- -D warnings`: no warnings,
  exit 0.
- `cargo test -p openrecord-domain -p openrecord-application
  -p openrecord-streaming`: domain 25 passed (3 for the jittered delay,
  with values computed by hand); application 102 passed (35 new: 12 for
  `PacketQueue`, 5 for the lane and hub, 2 for the jitter sources, 2 for
  the worker, 14 for the service over a scripted transport); streaming
  unit tests 74, `fanout` 2, `rtmp_publish` 14, `rtmps_publish` 3,
  `secrets` 1, all passed.
- Service tests (scripted transport, millisecond backoff, fixed
  jitter): refused attempts report Reconnecting with the exact delays
  (5, 10, 20 ms at jitter 0; 10, 20, 40 ms at the top) and then
  Failed(ConnectionRefused) after 4 attempts; a first rejection, and a
  rejection after refused attempts, fail at once, while a rejection
  after the destination was live is retried and goes live again;
  certificate failures are never retried, even when called retryable;
  unresolved, SRT, WHIP and unsupported-codec destinations fail without
  `connect`; a lost connection resumes on a new connection at a
  keyframe, with bytes summed over connections; a graceful stop sends
  all 40 queued packets, then `finish()`; abort ends a blocked `send`
  and a hanging `connect` in under 2 s; a stop during a connection
  attempt or a one-hour backoff returns in under 2 s with no further
  attempt; dropping a session joins its workers; statuses, Live bitrate,
  subscriptions and invalid packets are covered.
- Isolation: with one destination blocked in `send` until aborted, the
  two others received all 200 frames and 200 audio packets while the
  blocked one dropped whole groups of pictures and showed `congested`.
  The slowest `push()` measured 133.1 µs, then 59.4, 50.9, 49.0, 68.1
  and 51.9 µs in five more runs, and 121.3 and 50.7 µs in the two runs
  with every test binary (assertion: under 100 ms). Mutation
  check: holding the queue lock across `send` made the slowest push
  995.9 ms and failed the test; the change was reverted.
- `fanout` (in-process fake servers, `RtmpTransport`, 30 fps with 64 KiB
  keyframes every 15 frames, 8 KiB inter frames and one AAC frame per
  frame, pushed in real time): the stalling destination (8 KiB receive
  buffer, 2 s stall timeout) dropped groups of pictures, showed
  `congested` in the snapshot, reported Reconnecting(1, 50 ms, Stalled)
  and went live again; the refused one reported Reconnecting(1, 50 ms)
  and (2, 100 ms) then Failed(ConnectionRefused); the one closed after
  40 media messages reported Reconnecting(1, 50 ms, ConnectionLost) and
  went live again; both second connections restarted with the full
  command sequence, both sequence headers and a keyframe at timestamp 0.
  The healthy destination received every video frame and audio packet
  (185 or 186 frames in about 6.2 s), with no drop, no congestion event
  and no reconnect, and unpublished with FCUnpublish and deleteStream. A
  rejected publish failed with Rejected and no second connection. The
  slowest `push()` across the four destinations was 3.61 ms, 8.87 ms,
  339 µs, 34 µs, 843 µs and 51.7 µs in six runs before the fix below,
  and 535 µs, 1.13 ms, 453 µs and 74.1 µs in four runs after it
  (assertion: under 100 ms).
- A first version of `fanout` failed once when run with the other test
  binaries: the "refused" port had been released before the fake
  servers started, and Windows gave it to one of them. The port is now
  kept bound without listening for the whole test; the test then passed
  in three separate runs and in the combined run. The rtmp step's
  `a_closed_port_is_refused` (`link.rs`) and `secrets` released their
  port first too; the review step below gave them the same bound,
  non-listening port.
- `cargo check -p openrecord-desktop` and `cargo clippy
  -p openrecord-desktop -- -D warnings`: exit 0, no warnings.
- `cargo run -p xtask -- check-architecture`: "architecture check
  passed: 20 workspace crates respect ADR-0002 and ADR-0004".
- Cargo.lock, Cargo.toml and deny.toml are unchanged in this step, so
  `cargo deny check` was not rerun.

Run for the receiver-e2e step on the same machine (no ffmpeg or ffprobe
on PATH):

- `cargo test -p openrecord-streaming --test receiver_e2e -- --nocapture`:
  18 passed. 14 are unit tests of the generators and the ffmpeg helper
  (8 for H.264, 3 for AAC, 3 for the gate and the ffprobe report). Two
  publish the H.264 and AAC stream (60 pictures, 94 audio frames) and
  the rav1e AV1 stream (30 pictures) to the fake server, and check every
  body and timestamp. The two ffmpeg tests printed
  "SKIPPED ...: ffmpeg could not run (program not found); set
  OPENRECORD_REQUIRE_FFMPEG=1 to require it" and passed.
- `OPENRECORD_REQUIRE_FFMPEG=1 cargo test -p openrecord-streaming
  --test receiver_e2e`: exit 101, 16 passed and the two ffmpeg tests
  failed with "ffmpeg is required (OPENRECORD_REQUIRE_FFMPEG=1) but
  ffmpeg could not run (program not found)". The gate cannot skip
  silently on CI.
- Mutation check: keeping access unit delimiters in `nal.rs` made the
  fake-server H.264 test fail at "picture 0"; the change was reverted.
- `cargo test -p openrecord-streaming -- --nocapture`: unit tests 74,
  `fanout` 2 (slowest `push()` 934.9 µs), `receiver_e2e` 18,
  `rtmp_publish` 14, `rtmps_publish` 3, `secrets` 1, all passed.
- `cargo fmt --all -- --check` and `cargo clippy -p openrecord-streaming
  --all-targets -- -D warnings`: no output, exit 0.
- `cargo deny check` after the Cargo.lock change (two dev-dependencies
  of the streaming crate, no new package): "advisories ok, bans ok,
  licenses ok, sources ok", with duplicate-version warnings only.
- `cargo run -p xtask -- check-architecture`: "architecture check
  passed: 20 workspace crates respect ADR-0002 and ADR-0004" (the
  dev-dependency on `openrecord-encoding` is exempt from the layer
  rules).
- `.github/workflows/ci.yml` gains `OPENRECORD_REQUIRE_FFMPEG` in the
  `cargo test` step, `1` on Linux and `0` elsewhere. The branch is not
  pushed in this track, so the receiver tests have **not run anywhere**
  yet.

Run for the review step on the same machine (track diff `1753dc3..HEAD`;
the baseline `cargo test --workspace` before the fixes: 577 passed, 0
failed, 7 ignored):

- Late `_error` replies: a fake server answering `FCPublish` with
  `_error` (level "error") after the `createStream` result made
  `connect` fail with `Rejected`, fatal and never retried; the same
  reply once live ended the connection with `ConnectionLost`. Errors to
  transactions 2 and 3 are now ignored whenever they arrive.
  `late_fc_publish_errors_are_ignored` failed before the fix with
  "PublishError { failure: Rejected, retry: Never }" and passes after
  it; removing only the live-phase filter made it fail with
  `ConnectionLost`, and the filter was restored.
- Gate: `OPENRECORD_REQUIRE_FFMPEG=0` now skips without looking for the
  tools. On this machine, unset: the two ffmpeg tests printed
  "SKIPPED ...: ffmpeg could not run (program not found)"; `0`: printed
  "SKIPPED ...: OPENRECORD_REQUIRE_FFMPEG=0"; `1`: exit 101, both failed
  with "ffmpeg is required". 18 passed in the first two runs.
- `a_closed_port_is_refused` and `secrets` keep their refused port
  bound without listening, through the helper now shared with `fanout`;
  `secrets` also asserts `ConnectionRefused`.
- Deadlines from `RtmpConfig` timeouts (setup, stall, close) saturate,
  and the lane's idle wait accepts any duration. With the old
  arithmetic, `unbounded_timeouts_do_not_overflow` and the lane test
  waiting with `Duration::MAX` panicked with "overflow when adding
  duration to instant"; with the fix both pass.
- Checked without change: no non-loopback address in code or tests;
  no `dangerous` TLS configuration and no way to disable verification;
  the AMF0 decoder limits nesting to 16 levels and never reserves more
  than the remaining bytes; the chunk reader caps inbound messages at
  1 MiB and chunk streams at 64; the stream key appears in no log
  field, error or `Debug` output.
- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets
  -- -D warnings`, `cargo run -p xtask -- check-architecture`
  ("architecture check passed: 20 workspace crates respect ADR-0002 and
  ADR-0004"), `cargo deny check` ("advisories ok, bans ok, licenses ok,
  sources ok", 38 duplicate-version warnings only) and `cargo test
  --workspace` (581 passed, 0 failed, 7 ignored; streaming unit tests
  76, `rtmp_publish` 16, `fanout` 2, `receiver_e2e` 18, `rtmps_publish`
  3, `secrets` 1; application 102; domain 25): all exit 0.

## Not verified

- Publishing to any real platform (forbidden by the track rules).
- RTMPS through the Windows or macOS OS verifier against a real,
  CA-signed server. The Linux-only test that `TlsTrust::Platform` rejects
  a private authority runs on Linux CI only.
- Linux and macOS builds and tests of the adapter and of the fan-out
  service and its `fanout` test (CI only); the stall timing depends on
  socket buffer sizes, which differ per platform.
- The desktop application was built and linted but not run; the
  service is idle there until a UI control starts a stream.
- Push latency under a loaded machine or with a real encoder feeding the
  session; the measurements above come from tests on an idle machine.
- The receiver end-to-end tests with ffmpeg and ffprobe: written, gated
  and shown to fail without ffmpeg when required, but never run against
  ffmpeg (it is not installed on the development machine). They run on
  Linux CI only, and stay unverified until the merged branch runs there.
  So the generated H.264 and AAC have never been decoded, and AV1 over
  Enhanced RTMP has never been read by a real demuxer.
- HEVC against a real receiver (no HEVC encoder before the GPU track).
- Sessions longer than 4.66 hours beyond the extended-timestamp unit and
  loopback tests; real-network congestion and loss.

## Amendment 2026-12-14: going live from the app

Proposed with the rest of this ADR. It changes the reconnect budget and
the abort order above, and says what the app may show; ADR-0072 is not
needed, because the service and the status model are decided above.

- **One way to go live.** A stream starts with
  `StreamingService::start(DestinationService::resolve_enabled(), layout)`,
  through the one shared `DestinationService`
  (`UiServices::destination_service`), which reads each enabled
  destination's URL and key under its lock. "Per destination" means one
  worker, one queue and one status per enabled destination, and one
  failing destination never stops the others. The set is fixed when the
  stream starts: nothing adds or removes a destination in a running
  session. Production's channel switch changes `enabled` for the next
  stream only.
- **The attempt count no longer restarts after every Live.** A new
  `StreamingConfig::stable_after` (60 s by default) is how long a
  connection must stay live before its loss starts the count again at 1.
  A connection lost sooner goes through the domain command
  `ConnectionLostEarly { after_attempt }`: the count goes on from the
  attempt that made the connection, and the destination fails once
  `ReconnectPolicy::max_attempts` (10) runs out. Before this, a server
  that accepted the publish and then dropped it was retried forever.
  What remains: a server that drops each connection just after 60 s is
  still retried with no end, at most once per about 61 s. Zero restores
  the old behaviour.
- **Abort order.** `StreamSession::abort` raises every abort signal
  before it closes the lanes. A worker idle on its queue could otherwise
  see its lane closed first, take it for a graceful stop and send
  `FCUnpublish` before the abort cut the connection; the in-process test
  below caught that once.
- **What the app may show.** For each destination: the channel name and
  platform from the destination list; the `LinkStatus` (Connecting;
  Live with bitrate, dropped frames and the congestion flag;
  Reconnecting with the attempt, the delay and the reason; Stopping;
  Stopped; Failed with the reason); the `OutputCounters`; and the
  attempt budget from `StreamingService::config()`. A reason is shown
  only as the fixed `StreamFailure` text. The app never shows, logs or
  copies the server URL, its path or the key, and has no error text
  from a socket, a TLS library or a server to show. It reads
  `statuses()` when it draws and drains `subscribe()` without waiting,
  and it never waits on a session from the UI thread: `stop` can take
  the 2 s drain, so it runs off the UI thread.
- **Not decided here:** the UI binding (TASK.md 9.4a and 9.5a), canvas
  assignment and per-destination encoder profiles.

Verification of the amendment (Windows 11, loopback only):

- `cargo test -p openrecord-domain --lib stream`: 10 passed, one new
  (`early_drops_keep_counting_until_the_budget_runs_out`).
- `cargo test -p openrecord-application --lib services::streaming`: 37
  passed, two new: a scripted server that accepts and drops reports
  Connecting, Live, Reconnecting 1, 2 and 3, each followed by Live, then
  Failed(ConnectionLost) after 4 connections; a connection live for
  longer than `stable_after` (20 ms there) starts the count again at 1.
  With the early-drop rule disabled on purpose, the first test failed
  (the destination was still live after 10 s).
- `cargo test -p openrecord-streaming --test going_live`, three times,
  3 passed each run, against the in-process RTMP server: a refusing and
  a live destination report exactly Connecting, Reconnecting 1 and 2,
  Failed(ConnectionRefused), and Connecting, Live, Stopping, Stopped; the
  stop delivered all 40 frames and 40 audio packets, then `FCUnpublish`
  and `deleteStream`, in 1.8 to 2.0 ms; an abort while one send was
  blocked returned in 3.2 to 8.4 ms with no unpublish; a server that
  closes every connection after 10 media messages accepted exactly 3
  connections, and the destination failed with ConnectionLost.

## Compliance and license notes

New normal dependencies of `openrecord-streaming`: rustls 0.23 (Apache-2.0
OR ISC OR MIT) and rustls-platform-verifier 0.7 (MIT OR Apache-2.0), with
ring 0.17 (Apache-2.0 AND ISC), rustls-webpki (ISC), rustls-pki-types
(MIT OR Apache-2.0), untrusted (ISC) and per-target crates (windows-sys,
rustls-native-certs and openssl-probe on Linux, security-framework on
macOS). Dev-only: rcgen 0.14 (MIT OR Apache-2.0), tracing-subscriber,
socket2 0.6, serde_json (workspace) and `openrecord-encoding` (rav1e,
BSD-2-Clause, already in the workspace). All pass `deny.toml`. ffmpeg
is not a dependency: CI runs the distribution's binary as an external
receiver, and nothing of FFmpeg is linked or copied. OBS' `rtmp-stream.c` (GPL) was read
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
  <https://ffmpeg.org/ffmpeg-protocols.html>,
  <https://raw.githubusercontent.com/FFmpeg/FFmpeg/master/fftools/ffmpeg_demux.c>
  (a demuxing error ends the input unless `-xerror`),
  <https://raw.githubusercontent.com/FFmpeg/FFmpeg/master/libavcodec/cbs_h264_syntax_template.c>
  (the order FFmpeg reads SPS, PPS and slice headers)
- Debian's ffmpeg README (why librtmp is not enabled):
  <https://metadata-backend.ftp-master.debian.org/changelogs/main/f/ffmpeg/stable_README.Debian>
- ITU-T H.264 (syntax tables of sections 7.3 and 9.1) and ISO/IEC
  14496-3 (AudioSpecificConfig, `raw_data_block`): the generators follow
  them; the vectors were derived by hand and cross-checked against
  FFmpeg's parse order above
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
