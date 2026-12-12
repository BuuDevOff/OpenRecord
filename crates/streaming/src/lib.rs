//! Open Record — streaming adapters.
//!
//! Planned transports: RTMP, RTMPS, SRT, WHIP. Providers: Twitch, YouTube,
//! TikTok, Instagram, Kick and custom endpoints. OAuth/PKCE for providers
//! where supported; manual stream keys where not. Secure credential
//! storage is delegated to the storage adapter.
//!
//! See `TASK.md` section 9. No adapter is implemented yet.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Placeholder for the streaming facade.
#[derive(Debug, Default)]
pub struct Streaming;
