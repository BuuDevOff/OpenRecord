# ADR-0005: Encoder abstraction

- **Status:** accepted
- **Date:** 2026-12-12
- **Authors:** BuuDevOff
- **Related:** `TASK.md` sections 2, 7, 8, 9. Depends on
  [ADR-0002](0002-hexagonal-architecture.md) and
  [ADR-0003](0003-cargo-workspace-layout.md).
- **Supersedes / superseded by:** none

## Context

Open Record must encode continuous video and audio streams for both
recording and streaming, across:

- **Codecs** — H.264, HEVC, AV1, VP8, VP9 for video; AAC, Opus, FLAC,
  PCM for audio.
- **Backends** — software (`x264`, `libaom-av1`, `rav1e`, `FDK-AAC`,
  `libopus`) and hardware (NVENC, AMF, Intel Quick Sync / oneVPL,
  VA-API, VideoToolbox) depending on the host.
- **Destinations** — a single frame may be sent to the recorder, one or
  more streaming destinations and the replay buffer simultaneously; each
  of those can pick a different encoder profile (TASK.md §9).

The encoder subsystem has three hard constraints:

1. The hot path runs on dedicated encoder threads. It must not block on
   async I/O, lock across multiple frames, or allocate per-frame in the
   steady state.
2. Device loss, format rejection and encoder busy states must surface as
   first-class errors, never as panics.
3. Hardware backends have fundamentally different capability matrices.
   A caller must be able to negotiate (codec, pixel format, rate
   control, preset) before opening a session and receive a precise
   rejection, not a cryptic HRESULT.

Without a well-defined abstraction, adapter work for NVENC, AMF,
VideoToolbox and the software backends drags in incompatible config
types and leaks platform concerns upward.

## Decision

Introduce an encoder port in `openrecord-application::ports::encoding`
with two sync traits for the hot path and one async factory trait for
lifecycle. The application layer owns the contract; `openrecord-encoding`
holds the shared types and shipped backend registry, platform-feature-gated
and empty for now.

### Shape

The trait boundary has three layers:

- **Factory (`EncodingPort`, async).** Enumerate available backends,
  advertise capability matrices, open a video or audio encoder session.
  Runs off the real-time path; `async-trait` is acceptable here.
- **Encoder session (`VideoEncoder`, `AudioEncoder`, sync).** Called on
  the encoder thread. Methods take `&mut self`, never block on async,
  never return futures. Caller passes a mutable `Vec<EncodedPacket>`
  into `drain` / `flush` so no allocation happens inside the trait call
  in the steady state.
- **Values crossing the boundary.** Pure data (`VideoEncoderConfig`,
  `AudioEncoderConfig`, `EncodedPacket`, `BackendDescriptor`,
  `EncoderError`), all `Debug + Clone` where possible, all defined in
  the port module.

### Rate control and quality model

`RateControlMode` is a discriminated union, not a flag set, because
backends differ sharply on which combinations are valid:

- `ConstantBitrate` — target bitrate and VBV buffer size. Used for
  streaming where the network pipe is the bottleneck.
- `VariableBitrate` — average and maximum bitrate. Used for recording
  with a bandwidth ceiling.
- `ConstantQuality` — perceptual quality target (CRF for x264/x265,
  ICQ / global quality for hardware). Used for recording when storage
  is the constraint, not bandwidth.
- `ConstantQuantization` — explicit QP for diagnostic captures.

Backends advertise which modes they support through
`BackendDescriptor::rate_control_modes`. The factory rejects
unsupported combinations at `open_video_encoder` time with
`EncoderError::UnsupportedConfig(reason)`.

### GOP, keyframes and latency

`GopConfig` carries keyframe interval, max B-frames and scene-cut
detection. `LatencyMode` is separate from `QualityPreset` because
latency is primarily about the encoder's lookahead window: streaming
needs `ZeroLatency` or `LowLatency`, recording-only can afford
`HighQuality`. The factory will refuse `ZeroLatency` with B-frames > 0.

### Capability negotiation

`EncodingPort::describe_backends` returns one `BackendDescriptor` per
runtime backend (never per codec):

```rust
struct BackendDescriptor {
    id: BackendId,                  // opaque, stable, e.g. "software.x264"
    display_name: String,
    kind: BackendKind,              // Software | Hardware(vendor)
    supported_codecs: Vec<VideoCodec>,
    supported_audio_codecs: Vec<AudioCodec>,
    supported_pixel_formats: Vec<PixelFormat>,
    rate_control_modes: Vec<RateControlModeKind>,
    max_width: u32,
    max_height: u32,
    max_fps_num: u32,
    max_fps_den: u32,
    supports_b_frames: bool,
    supports_hdr: bool,
}
```

The application picks a backend, builds a `VideoEncoderConfig` and
calls `open_video_encoder`. The backend validates the full config
against its own capabilities (something a static matrix cannot express
— e.g. NVENC AV1 requires Ada or newer); rejections carry a plain-text
reason suitable for display and for log redaction.

### Hot path: feed / drain / flush

```rust
pub trait VideoEncoder: Send {
    fn feed(&mut self, frame: &VideoFrame) -> Result<(), EncoderError>;
    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError>;
    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError>;
    fn request_keyframe(&mut self);
    fn config(&self) -> &VideoEncoderConfig;
}
```

- `feed` is cheap: it hands a frame to the backend without waiting.
- `drain` collects every packet the backend has produced since the last
  call and appends them to the caller's buffer.
- `flush` is called at stop. It drains the backend's internal queue and
  marks the stream end so the muxer can finalize the file.
- `request_keyframe` schedules the next IDR. Used on destination
  reconnect and on recording segment boundaries.

The buffer-reuse pattern (`out: &mut Vec<EncodedPacket>`) is the single
most important ergonomic choice here: it lets the encoder thread own a
reusable scratch vector and avoids per-frame heap churn in the steady
state.

### Packet payload

`EncodedPacket::data: Bytes` (from the `bytes` crate). `Bytes` is
reference-counted and allows zero-copy fan-out to multiple consumers
(recorder + N streams) without duplicating the payload. `bytes` is
MIT-licensed and already permitted by `deny.toml`.

### Error model

```rust
pub enum EncoderError {
    UnsupportedConfig(String),
    InitializationFailed(String),
    DeviceLost,
    InvalidFrame(String),
    EncoderBusy,
    BackendError { backend: BackendId, message: String },
}
```

`DeviceLost` is distinguished so the orchestration layer can attempt a
single transparent reopen before surfacing a user-visible error.
`EncoderBusy` lets the hot-path caller back off without treating a
transient as fatal.

### Audio

`AudioEncoder` mirrors `VideoEncoder` with an `AudioFrame` input and a
simpler config (`AudioEncoderConfig { codec, sample_rate, channels,
bitrate_kbps }`). The two traits share `EncodedPacket` and
`EncoderError`.

### Where things live

- `openrecord-media-core` — `VideoFrame`, `AudioFrame`, `PixelFormat`,
  `SampleFormat`, `ColorPrimaries`, `TransferFunction`, `MatrixCoeffs`,
  `ColorRange`, `ColorSpace`, `Timestamp`, `FrameRate`. Shared by every
  adapter crate, no runtime cost.
- `openrecord-application::ports::encoding` — the two sync encoder
  traits, the async factory port, all config and error types.
- `openrecord-encoding` — the shipped backend registry, platform
  stubs for NVENC/AMF/QSV/VideoToolbox/VA-API, a software backend
  trait (left empty until ADR-0007), and a `NullEncoder` fixture used
  by integration tests and by the composition root when running
  without a real backend.

### Threading

- `VideoEncoder: Send`, **not** `Sync`. Sessions are owned by one
  thread at a time.
- `EncodingPort: Send + Sync`. The factory is a cheap registry.
- The composition root dedicates one OS thread per `VideoEncoder` and
  per `AudioEncoder`. The thread reads frames from a bounded SPMC
  channel and writes `Bytes` packets to a bounded MPSC channel per
  destination. Channel sizing lands in ADR-0008 (recovery and
  back-pressure).

## Options considered

### Option A — Single async trait with per-frame `async fn feed`

- Pros: uniform API across inbound and outbound ports.
- Cons: forces every backend to run inside an async runtime. NVENC and
  VideoToolbox are strongly synchronous; wrapping them in async adds
  an extra `block_in_place` / channel hop per frame for no benefit.
  Rejected.

### Option B — One trait per codec (`H264Encoder`, `Av1Encoder`, …)

- Pros: strongest typing at the call site.
- Cons: the application layer needs a dynamic dispatch anyway (the
  user picks codec at runtime). Multiplies trait surface by five
  without reducing error-handling complexity. Rejected.

### Option C — Return packets from `feed` directly

- Pros: shorter ergonomics in the simplest case.
- Cons: real backends emit 0 or N packets per input frame. Returning
  an iterator requires either collecting into a Vec per call (heap
  churn) or exposing a backend-specific type (leaks concerns).
  Rejected in favour of the buffer-reuse `drain` pattern.

### Option D — Hide backends behind a vendor-agnostic opaque handle

- Pros: tempting for "swap any encoder".
- Cons: the application has to make informed choices (hardware vs
  software, HDR vs SDR, latency vs quality). Opaque handles would hide
  exactly the information the rate controller and the destination
  dispatcher need. Rejected: `BackendDescriptor` stays explicit.

## Consequences

- `openrecord-application` and `openrecord-media-core` grow with the
  shared types. The size increase is bounded (structs and enums, no
  dependencies).
- `openrecord-encoding` imports `openrecord-application`,
  `openrecord-media-core` and `bytes`. No platform crates yet.
- `bytes = "1"` returns to `workspace.dependencies` because we use it
  on the trait boundary.
- The composition root (`apps/desktop`) does not wire a live encoder
  yet. A follow-up ADR (ADR-0007) will add the first software backend
  and the first hardware backend behind feature flags.
- The empty port stub originally added in commit `a835c26` is replaced
  by the full port. No source references it yet, so no migration is
  required.

## Verification

Acceptance criteria for this ADR:

1. The new types compile in `cargo check --workspace`.
2. `cargo clippy --workspace --all-targets -- -D warnings` stays clean.
3. `cargo test --workspace` grows by at least two new tests exercising
   capability negotiation and rate-control validation.
4. No adapter crate imports another adapter crate; the composition root
   remains the only place that would wire a real encoder.

## References

- NVIDIA Video Codec SDK Programming Guide (NVENC rate-control modes).
- Intel oneVPL Programming Guide.
- AMD AMF SDK Encoder documentation.
- Apple VideoToolbox session properties documentation.
- FFmpeg `libavcodec` AVCodecContext documentation (as a cross-check
  for parameter nomenclature).
