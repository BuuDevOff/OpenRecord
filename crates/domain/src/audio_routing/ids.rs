//! Identifiers of the routing model.
//!
//! Every identifier of a [`RoutingDocument`](super::RoutingDocument) —
//! inputs, buses, processors, connections, groups and the
//! document's tracks, which reuse the global
//! [`AudioTrackId`](crate::ids::AudioTrackId) — comes from one
//! monotonic counter in the document, so an identifier is never reused,
//! even after the thing it named was deleted. The engine, the editor and
//! the undo history can therefore keep an identifier without it ever
//! naming something else. Presets and effect presets live next to the
//! document, not in it: each list numbers its own, one past its highest.

use std::fmt;

macro_rules! routing_id {
    ($(#[$meta:meta])* $name:ident, $label:literal) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(u64);

        impl $name {
            /// Construct an identifier from a raw numeric value.
            #[must_use]
            pub const fn from_raw(value: u64) -> Self {
                Self(value)
            }

            /// Return the raw numeric value.
            #[must_use]
            pub const fn get(self) -> u64 {
                self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!($label, " {}"), self.0)
            }
        }
    };
}

routing_id!(
    /// An input: desktop audio, a device, later an application or a media
    /// file.
    InputId,
    "input"
);
routing_id!(
    /// A bus: master, submix, group, auxiliary or monitoring.
    BusId,
    "bus"
);
routing_id!(
    /// A processing node: gain, balance, channel map.
    ProcessorId,
    "processor"
);
routing_id!(
    /// A connection between two nodes.
    ConnectionId,
    "connection"
);
routing_id!(
    /// A group of nodes in the editor.
    GroupId,
    "group"
);
routing_id!(
    /// A routing preset.
    PresetId,
    "preset"
);
routing_id!(
    /// An effect preset: a named effect chain (ADR-0071).
    EffectPresetId,
    "effect preset"
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_round_trip_and_print_their_kind() {
        assert_eq!(InputId::from_raw(7).get(), 7);
        assert_eq!(BusId::from_raw(3).to_string(), "bus 3");
        assert_eq!(ConnectionId::from_raw(12).to_string(), "connection 12");
        assert!(ProcessorId::from_raw(1) < ProcessorId::from_raw(2));
        assert_eq!(EffectPresetId::from_raw(4).to_string(), "effect preset 4");
    }
}
