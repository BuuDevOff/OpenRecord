//! Streaming-destination domain types.

use crate::ids::DestinationId;

/// Supported streaming providers. "Custom" allows user-defined endpoints.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Provider {
    /// Twitch.tv.
    Twitch,
    /// YouTube Live.
    YouTube,
    /// TikTok Live (where API access is authorized).
    TikTok,
    /// Instagram Live (where API access is authorized).
    Instagram,
    /// Kick.com.
    Kick,
    /// A user-defined endpoint.
    Custom,
}

/// Supported transport protocols.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Protocol {
    /// RTMP.
    Rtmp,
    /// RTMPS (RTMP over TLS).
    Rtmps,
    /// SRT (Secure Reliable Transport).
    Srt,
    /// WHIP (WebRTC-HTTP Ingestion Protocol).
    Whip,
}

/// A domain-level streaming destination descriptor. Credentials and endpoint
/// URLs are held by the storage adapter and are **not** part of the domain
/// representation.
#[derive(Debug, Clone)]
pub struct Destination {
    /// Identifier.
    pub id: DestinationId,
    /// User-visible name.
    pub name: String,
    /// Provider.
    pub provider: Provider,
    /// Transport protocol.
    pub protocol: Protocol,
    /// Whether the destination is activated for the current session.
    pub enabled: bool,
}
