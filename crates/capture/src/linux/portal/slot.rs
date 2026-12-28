//! The sources of the portal, as places for what the user chooses.
//!
//! A Wayland desktop does not tell a program its monitors and windows: its
//! portal asks the user, and gives what was chosen. A scene must still
//! name its sources before, and find them again later. So the port has
//! numbered places, `linux.portal.display:1`, `linux.portal.window:2`: a
//! place is given a monitor or a window the first time it is opened, and
//! keeps it. There is always one more, not chosen yet.

use std::collections::BTreeSet;
use std::str::FromStr;

use openrecord_application::ports::capture::{
    CaptureSourceId, VideoCaptureSourceDescriptor, VideoSourceKind,
};

const PREFIX: &str = "linux.portal.";

/// What a place is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) enum Kind {
    Display,
    Window,
}

/// A place for a choice of the user's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct Slot {
    pub kind: Kind,
    /// From 1.
    pub number: u32,
}

impl Slot {
    /// The name its token is kept under, `display:1`.
    pub(super) fn name(self) -> String {
        let kind = match self.kind {
            Kind::Display => "display",
            Kind::Window => "window",
        };
        format!("{kind}:{}", self.number)
    }

    pub(super) fn of(source: &CaptureSourceId) -> Option<Self> {
        source.as_str().strip_prefix(PREFIX)?.parse().ok()
    }

    pub(super) fn id(self) -> CaptureSourceId {
        CaptureSourceId(format!("{PREFIX}{}", self.name()))
    }

    /// How the source is listed: `chosen` or still to choose, and its size
    /// when it is known.
    pub(super) fn descriptor(
        self,
        chosen: bool,
        size: Option<(u32, u32)>,
    ) -> VideoCaptureSourceDescriptor {
        let (kind, display_name) = match (self.kind, chosen) {
            (Kind::Display, true) => (
                VideoSourceKind::Display,
                format!("Chosen screen {}", self.number),
            ),
            (Kind::Display, false) => (VideoSourceKind::Display, "Choose a screen\u{2026}".into()),
            (Kind::Window, true) => (
                VideoSourceKind::Window,
                format!("Chosen window {}", self.number),
            ),
            (Kind::Window, false) => (VideoSourceKind::Window, "Choose a window\u{2026}".into()),
        };
        VideoCaptureSourceDescriptor {
            id: self.id(),
            kind,
            display_name,
            native_resolution: size,
            max_frame_rate: None,
            supports_hdr: false,
            has_audio: false,
        }
    }
}

impl FromStr for Slot {
    type Err = ();

    fn from_str(name: &str) -> Result<Self, ()> {
        let (kind, number) = name.split_once(':').ok_or(())?;
        let kind = match kind {
            "display" => Kind::Display,
            "window" => Kind::Window,
            _ => return Err(()),
        };
        let number = number.parse().map_err(|_| ())?;
        if number == 0 {
            return Err(());
        }
        Ok(Self { kind, number })
    }
}

/// The first place of `kind` that is not among the `chosen` ones.
pub(super) fn free(kind: Kind, chosen: &BTreeSet<Slot>) -> Slot {
    let mut slot = Slot { kind, number: 1 };
    while chosen.contains(&slot) {
        slot.number += 1;
    }
    slot
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_found_by_its_identifier() {
        let slot = Slot {
            kind: Kind::Window,
            number: 12,
        };
        assert_eq!(slot.id().as_str(), "linux.portal.window:12");
        assert_eq!(Slot::of(&slot.id()), Some(slot));
        for id in [
            "linux.x11.display:1",
            "linux.portal.display",
            "linux.portal.display:0",
            "linux.portal.display:x",
            "linux.portal.camera:1",
        ] {
            assert_eq!(Slot::of(&CaptureSourceId::new(id)), None, "{id}");
        }
    }

    #[test]
    fn there_is_always_one_more_place() {
        let slot = |kind, number| Slot { kind, number };
        let mut chosen = BTreeSet::new();
        assert_eq!(free(Kind::Display, &chosen), slot(Kind::Display, 1));
        chosen.extend([
            slot(Kind::Display, 1),
            slot(Kind::Display, 3),
            slot(Kind::Window, 2),
        ]);
        assert_eq!(free(Kind::Display, &chosen), slot(Kind::Display, 2));
        assert_eq!(free(Kind::Window, &chosen), slot(Kind::Window, 1));
    }
}
