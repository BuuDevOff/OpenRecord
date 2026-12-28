//! Edits of a finished file that encode some of its pictures again
//! (`TASK.md` 18.4b, 18.4c; ADR-0405, ADR-0406).
//!
//! A [`VideoEditor`] plans which pictures an edit encodes and copies all
//! the rest: [`Edit::Exact`] encodes only those that no keyframe of the
//! file starts, [`Edit::Whole`] every picture of the part, into a video of
//! another shape. The use case
//! ([`RemuxService`](crate::services::remux::RemuxService)) decodes and
//! encodes them and gives the packets to the [`EditWriter`], which joins
//! them with the samples of the file. The file itself is only read.

use std::path::{Path, PathBuf};
use std::time::Duration;

use openrecord_media_core::{ColorSpace, FrameRate};

use super::{RemuxError, Remuxed};
use crate::cancellation::CancellationToken;
use crate::ports::encoding::{EncodedPacket, VideoCodec};
use crate::ports::muxing::VideoTrackConfig;

/// Which pictures an edit encodes again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Edit {
    /// Only those the exact frames asked for need: before the first
    /// keyframe kept, and at the end when pictures are decoded early.
    Exact,
    /// All of them: the new file has a video of its own.
    Whole,
}

/// The video of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditedVideo {
    /// Its codec; `None` for one Open Record does not encode.
    pub codec: Option<VideoCodec>,
    /// Width of its pictures, in pixels.
    pub width: u32,
    /// Height of its pictures, in pixels.
    pub height: u32,
    /// The rate most of its pictures follow.
    pub frame_rate: FrameRate,
    /// Its colours, as the file describes them.
    pub color_space: ColorSpace,
}

/// What an edit does, read from the file before anything is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditPlan {
    /// The file.
    pub source: PathBuf,
    /// The start and the end asked for.
    pub asked: (Duration, Duration),
    /// Which pictures it encodes.
    pub edit: Edit,
    /// When the first picture kept is shown.
    pub start: Duration,
    /// When the last one ends.
    pub end: Duration,
    /// The video of the file.
    pub video: EditedVideo,
    /// The pictures to encode: runs of them, in the order they are
    /// written, each given by when its pictures are shown in the file.
    /// Every run starts with a keyframe.
    pub stretches: Vec<Vec<Duration>>,
    /// Bytes of the samples copied.
    pub copied_len: u64,
    /// Length of the file when it was planned, in bytes.
    pub source_len: u64,
}

impl EditPlan {
    /// How many pictures are encoded.
    #[must_use]
    pub fn pictures(&self) -> usize {
        self.stretches.iter().map(Vec::len).sum()
    }
}

/// Where the 9:16 frame of a tall version lies on a wider picture: as high
/// as it, from its left edge (0) to its right one ([`Self::MOST`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TallFrame(u16);

impl TallFrame {
    /// The frame at the right edge.
    pub const MOST: u16 = 1_000;
    /// The frame in the middle.
    pub const MIDDLE: Self = Self(Self::MOST / 2);

    /// The frame `across` thousandths of its way.
    #[must_use]
    pub const fn new(across: u16) -> Self {
        Self(if across > Self::MOST {
            Self::MOST
        } else {
            across
        })
    }

    /// How far across it is, in thousandths.
    #[must_use]
    pub const fn across(self) -> u16 {
        self.0
    }

    /// The width of the frame on a picture `height` high, even.
    #[must_use]
    pub const fn width_on(height: u32) -> u32 {
        (height / 2 * 9 / 8) / 2 * 2
    }

    /// The left edge and the size of the frame on a picture of `width` by
    /// `height`, its sides even; `None` when the picture is not wider than
    /// it, or too small.
    #[must_use]
    pub fn on(self, (width, height): (u32, u32)) -> Option<(u32, (u32, u32))> {
        let height = height / 2 * 2;
        let wide = Self::width_on(height);
        let room = width.checked_sub(wide).filter(|room| *room > 1)?;
        let left = u64::from(room) * u64::from(self.0) / u64::from(Self::MOST);
        (wide >= 2).then(|| (u32::try_from(left).unwrap_or(0), (wide, height)))
    }
}

/// Plans edits and writes them beside their file.
///
/// Blocking: call it from a background thread.
pub trait VideoEditor: Send + Sync {
    /// Read `source` and say what `edit` of its part from `start` to `end`
    /// encodes and copies. Reads only.
    ///
    /// # Errors
    ///
    /// Why it cannot be edited there.
    fn plan_edit(
        &self,
        source: &Path,
        part: (Duration, Duration),
        edit: Edit,
    ) -> Result<EditPlan, RemuxError>;

    /// Start the new file of `plan`, never replacing one.
    ///
    /// # Errors
    ///
    /// The folder or the file refuses.
    fn begin(&self, plan: &EditPlan) -> Result<Box<dyn EditWriter>, RemuxError>;
}

/// A new file being made. Dropped before [`finish`](Self::finish) returned
/// it, it leaves nothing behind.
pub trait EditWriter: Send {
    /// Start the next run of [`EditPlan::stretches`], encoded as `track`
    /// says; `first` is its first packet, which is not written yet.
    ///
    /// # Errors
    ///
    /// [`RemuxError::Differs`] when its codec configuration is not the one
    /// of the pictures copied, or of the runs before: nothing was written,
    /// and the run can be started again with another encoder.
    fn stretch(
        &mut self,
        track: &VideoTrackConfig,
        first: &EncodedPacket,
    ) -> Result<(), RemuxError>;

    /// Write the next packet of the run, in decoding order. Its picture is
    /// the one its presentation time counts at the frame rate of `track`,
    /// from 0.
    ///
    /// # Errors
    ///
    /// It cannot be written.
    fn push(&mut self, packet: &EncodedPacket) -> Result<(), RemuxError>;

    /// Join the packets with the samples copied, and return the new file.
    ///
    /// # Errors
    ///
    /// Why there is none; [`RemuxError::Failed`] when a picture is missing.
    fn finish(self: Box<Self>, cancel: &CancellationToken) -> Result<Remuxed, RemuxError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tall_frame_stays_on_the_picture_with_even_sides() {
        let on = |across, size| TallFrame::new(across).on(size);
        assert_eq!(on(0, (1920, 1080)), Some((0, (606, 1080))));
        assert_eq!(on(500, (1920, 1080)), Some((657, (606, 1080))));
        assert_eq!(on(9_999, (1920, 1080)), Some((1_314, (606, 1080))));
        assert_eq!(on(1_000, (2560, 1440)), Some((1_750, (810, 1440))));
        assert_eq!(on(500, (1080, 1920)), None, "already tall");
        assert_eq!(
            on(500, (608, 1080)).map(|(_, size)| size),
            Some((606, 1080))
        );
        assert_eq!(on(500, (606, 1080)), None);
        assert_eq!(on(500, (2, 1)), None);
    }
}
