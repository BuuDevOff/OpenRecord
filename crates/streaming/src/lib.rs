//! Open Record — streaming adapters.
//!
//! The driven [`PublishTransport`] port of `openrecord-application`, over
//! RTMP and RTMPS ([`RtmpTransport`], ADR-0023), SRT ([`SrtTransport`])
//! and WHIP ([`WhipTransport`], ADR-0312), and over whichever of them a
//! destination uses ([`StreamTransports`]). A connection runs on the
//! caller's thread with standard sockets and no async runtime; queues,
//! reconnects and status belong to the application's streaming service.
//!
//! - **Wire format.** The simple RTMP 1.0 handshake, chunking with full
//!   headers, the publishing command sequence of FFmpeg's client, FLV tags
//!   for H.264 and AAC, and Enhanced RTMP v2 tags for HEVC and AV1. A
//!   platform whose catalog entry takes more than one audio track gets
//!   the later ones as Enhanced RTMP multitrack audio (ADR-0181).
//! - **RTMPS.** rustls with the operating system's verifier; validation
//!   cannot be turned off ([`TlsTrust`]).
//! - **SRT.** An MPEG transport stream of H.264 or HEVC and AAC, in
//!   caller mode, with a stream ID and a passphrase.
//! - **WHIP.** H.264 and Opus over WebRTC, with a bearer token.
//! - **Secrets.** The stream key, the passphrase, the token and the
//!   server URL path never reach a log, an error or `Debug` output; only
//!   `scheme://host:port` does.
//!
//! The [`chat`] module reads platforms' chats: Twitch anonymously over
//! IRC with TLS (ADR-0214).
//!
//! The [`provider_metadata`] module builds the requests that set a
//! stream's title and category through a platform's API (ADR-0190); it
//! sends nothing by itself.
//!
//! [`PublishTransport`]: openrecord_application::ports::streaming::PublishTransport

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod amf0;
mod annex_b;
mod av1;
pub mod chat;
mod chunk;
mod connection;
mod endpoint;
mod flv;
mod handshake;
mod link;
mod message;
mod mpegts;
mod nal;
pub mod provider_metadata;
mod srt;
mod tls;
mod transport;
mod transports;
mod whip;

pub use connection::RtmpConnection;
pub use endpoint::{Endpoint, Origin, RTMPS_DEFAULT_PORT, RTMP_DEFAULT_PORT};
pub use srt::{SrtConfig, SrtConnection, SrtTransport};
pub use tls::TlsTrust;
pub use transport::{RtmpConfig, RtmpTransport, MAX_CHUNK_SIZE, MIN_CHUNK_SIZE};
pub use transports::StreamTransports;
pub use whip::{WhipConfig, WhipConnection, WhipTransport};
