//! Strongly-typed identifiers.
//!
//! Open Record uses newtype wrappers around [`u64`] (or UUIDs once the uuid
//! crate is adopted) so that identifiers from different domains cannot be
//! mixed up at compile time. Each identifier is opaque to code outside the
//! domain.

use std::fmt;

macro_rules! define_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(u64);

        impl $name {
            /// Construct an identifier from a raw numeric value.
            #[must_use]
            pub const fn from_raw(value: u64) -> Self { Self(value) }

            /// Return the raw numeric value.
            #[must_use]
            pub const fn get(self) -> u64 { self.0 }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!(stringify!($name), "({})"), self.0)
            }
        }
    };
}

define_id!(
    /// Opaque scene identifier.
    SceneId
);
define_id!(
    /// Opaque source identifier.
    SourceId
);
define_id!(
    /// Opaque identifier of one item placed in a scene: a source, a nested
    /// scene or a group.
    SceneItemId
);
define_id!(
    /// Opaque canvas identifier.
    CanvasId
);
define_id!(
    /// Opaque audio-track identifier.
    AudioTrackId
);
define_id!(
    /// Opaque destination (streaming) identifier.
    DestinationId
);
define_id!(
    /// Opaque recording-session identifier.
    RecordingSessionId
);
define_id!(
    /// Opaque identifier of an automation rule (ADR-0466).
    RuleId
);
