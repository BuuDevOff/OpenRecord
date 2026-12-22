//! Size caps on chat content.
//!
//! Providers document much smaller limits (a few hundred characters per
//! message), so the caps never cut an honest message; they only bound
//! what a misbehaving or hostile source can make the history hold.

/// Most characters of content in one message: text segments and emote
/// codes counted together. Content past it is cut off and the message is
/// marked truncated.
pub const MAX_MESSAGE_CHARS: usize = 2000;

/// Most segments in one message. Segments past it are dropped and the
/// message is marked truncated.
pub const MAX_SEGMENTS: usize = 500;

/// Most characters of an author's display name; longer names are cut.
pub const MAX_AUTHOR_CHARS: usize = 100;

/// Most badges kept for one author; the rest are dropped.
pub const MAX_BADGES: usize = 8;

/// Most bytes of an image reference (an avatar or an emote picture). A
/// longer reference is dropped, not cut: half a reference is useless.
pub const MAX_IMAGE_REF_BYTES: usize = 2048;

/// Most bytes of a provider's message or user identifier. A longer one
/// is dropped, not cut: half an identifier would match nothing.
pub const MAX_PROVIDER_ID_BYTES: usize = 128;

/// Most characters of an outgoing message.
pub const MAX_OUTGOING_CHARS: usize = 500;

/// Most messages a history may be configured to hold.
pub const MAX_HISTORY_CAPACITY: usize = 100_000;
