//! Where the displays sit and what they show, for a display source's
//! picker (ADR-0196).
//!
//! The picker draws the displays in their arrangement on the desktop, so
//! the user picks one by where it is rather than by its name, and shows a
//! still picture of the chosen display to draw the region to keep on.
//! [`DisplayPictures`] answers both. A picture is taken once, when the
//! picker asks for it: it is never refreshed, recorded or kept.

use std::fmt;

use openrecord_domain::canvas::Size;
use openrecord_domain::source::CaptureTarget;

use super::DesktopRect;
use crate::ports::program::PreviewFrame;

/// One display and where it sits on the virtual desktop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedDisplay {
    /// What a display source points at to capture this display: the same
    /// key as [`CaptureTargets::displays`](crate::ports::program::CaptureTargets::displays)
    /// gives.
    pub target: CaptureTarget,
    /// The display's rectangle on the virtual desktop.
    pub bounds: DesktopRect,
    /// The display's size in physical pixels: the size of its captured
    /// frames, against which a region is checked.
    pub pixel_size: Size,
    /// Whether this is the primary display.
    pub primary: bool,
}

/// The displays' arrangement and a still picture of each.
pub trait DisplayPictures: Send + Sync {
    /// Every connected display with its place on the desktop, in the
    /// capture adapter's order. May block briefly: call it from a
    /// background executor.
    ///
    /// # Errors
    ///
    /// Why the displays could not be placed, in one sentence for the
    /// user.
    fn arrangement(&self) -> Result<Vec<PlacedDisplay>, String>;

    /// One still picture of the display `key` points at, scaled so that
    /// its longer side is at most `longest_edge` pixels, with the
    /// display's aspect ratio. Blocks until a frame arrives: call it from
    /// a background executor.
    ///
    /// # Errors
    ///
    /// Why no picture could be taken, in one sentence for the user that
    /// does not name the display.
    fn still(&self, key: &str, longest_edge: u32) -> Result<PreviewFrame, String>;
}

/// [`DisplayPictures`] for a build that cannot place or picture the
/// displays: both calls give the same reason.
#[derive(Clone)]
pub struct NoDisplayPictures {
    reason: String,
}

impl NoDisplayPictures {
    /// Pictures that are never available, for `reason`.
    #[must_use]
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

impl fmt::Debug for NoDisplayPictures {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NoDisplayPictures").finish_non_exhaustive()
    }
}

impl DisplayPictures for NoDisplayPictures {
    fn arrangement(&self) -> Result<Vec<PlacedDisplay>, String> {
        Err(self.reason.clone())
    }

    fn still(&self, _: &str, _: u32) -> Result<PreviewFrame, String> {
        Err(self.reason.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_pictures_give_their_reason_for_both_calls() {
        let pictures = NoDisplayPictures::new("Not in this build.");
        assert_eq!(pictures.arrangement(), Err("Not in this build.".to_owned()));
        assert_eq!(
            pictures.still("display:1", 320),
            Err("Not in this build.".to_owned())
        );
        assert_eq!(format!("{pictures:?}"), "NoDisplayPictures { .. }");
    }
}
