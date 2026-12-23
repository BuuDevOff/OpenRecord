//! Stinger settings per canvas (TASK.md 5.7b, ADR-0141).
//!
//! A stinger is a sequence of frames with alpha, read from a folder of
//! images, played over a Program change at its own frame rate; the new
//! Program replaces the old one at the cut point. The frames are the
//! user's content: this module keeps where they are and how they play,
//! and never reads them. Each canvas has its own stinger, so a 16:9
//! stinger is not stretched over the 9:16 canvas.
//!
//! The length of a stinger is only known once its frames are read, so
//! the [`Transition`] that plays it comes from
//! [`StingerSettings::transition`] with the frame count the loader found.

use std::path::{Path, PathBuf};

use openrecord_media_core::FrameRate;

use super::{canvas_index, CanvasTarget, StudioCanvas, StudioError, Transition};

/// Where a stinger's frames are and how they play.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct StingerSettings {
    folder: PathBuf,
    frame_rate: FrameRate,
    cut_ms: u32,
}

impl StingerSettings {
    /// The slowest stinger, in frames per second.
    pub const MIN_FPS: u32 = 1;
    /// The fastest stinger, in frames per second.
    pub const MAX_FPS: u32 = 240;

    /// A stinger whose frames are the images of `folder`, played at
    /// `frame_rate`, cutting to the new Program `cut_ms` after its start.
    /// Refused: an empty folder name, and a frame rate outside
    /// [`MIN_FPS`](Self::MIN_FPS)..=[`MAX_FPS`](Self::MAX_FPS). The cut
    /// point is checked against the length in
    /// [`transition`](Self::transition), once the frames are counted.
    pub fn new(
        folder: impl Into<PathBuf>,
        frame_rate: FrameRate,
        cut_ms: u32,
    ) -> Result<Self, StudioError> {
        let folder = folder.into();
        if folder.as_os_str().is_empty() {
            return Err(StudioError::StingerFolder);
        }
        let in_range = frame_rate.is_valid()
            && !FrameRate {
                num: Self::MIN_FPS,
                den: 1,
            }
            .exceeds(frame_rate)
            && !frame_rate.exceeds(FrameRate {
                num: Self::MAX_FPS,
                den: 1,
            });
        if !in_range {
            return Err(StudioError::StingerFrameRate);
        }
        Ok(Self {
            folder,
            frame_rate,
            cut_ms,
        })
    }

    /// The folder of the frames.
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The rate the frames play at.
    #[must_use]
    pub const fn frame_rate(&self) -> FrameRate {
        self.frame_rate
    }

    /// The cut point, in milliseconds from the stinger's start.
    #[must_use]
    pub const fn cut_ms(&self) -> u32 {
        self.cut_ms
    }

    /// The length of `frame_count` frames in whole milliseconds, rounded
    /// up so the last frame is shown for its whole time; `None` when it
    /// does not fit a `u32`.
    #[must_use]
    pub fn duration_ms(&self, frame_count: usize) -> Option<u32> {
        let frames = u128::try_from(frame_count).ok()?;
        let numerator = frames * 1_000 * u128::from(self.frame_rate.den);
        let denominator = u128::from(self.frame_rate.num);
        u32::try_from(numerator.div_ceil(denominator)).ok()
    }

    /// The latest cut point of this stinger, in whole milliseconds, when
    /// `duration_ms` is its length as [`duration_ms`](Self::duration_ms)
    /// says it: that one is rounded up, so it can be past the last frame.
    #[must_use]
    pub fn last_cut_ms(&self, duration_ms: u32) -> u32 {
        let (num, den) = (
            u128::from(self.frame_rate.num),
            u128::from(self.frame_rate.den) * 1_000,
        );
        let frames = u128::from(duration_ms) * num / den;
        u32::try_from(frames * den / num).unwrap_or(u32::MAX)
    }

    /// The same stinger played at `frame_rate`, the cut point on the same
    /// frame: a stinger half as fast cuts twice as late. Refused as
    /// [`new`](Self::new) refuses a frame rate.
    pub fn at_rate(&self, frame_rate: FrameRate) -> Result<Self, StudioError> {
        let same = Self::new(self.folder.clone(), frame_rate, 0)?;
        // cut · (num / den) frames, played at the new rate, rounded down so
        // that a cut point within the length stays within it.
        let numerator =
            u128::from(self.cut_ms) * u128::from(self.frame_rate.num) * u128::from(frame_rate.den);
        let denominator = u128::from(self.frame_rate.den) * u128::from(frame_rate.num);
        Ok(Self {
            cut_ms: u32::try_from(numerator / denominator).unwrap_or(u32::MAX),
            ..same
        })
    }

    /// The same stinger cutting `cut_ms` after its start.
    #[must_use]
    pub fn cutting_at(&self, cut_ms: u32) -> Self {
        Self {
            cut_ms,
            ..self.clone()
        }
    }

    /// The transition that plays `frame_count` frames of this stinger.
    /// Refused: a length outside the duration range of a fade (no frame
    /// at all included), and a cut point after the last frame ends,
    /// compared exactly.
    pub fn transition(&self, frame_count: usize) -> Result<Transition, StudioError> {
        let duration_ms = self
            .duration_ms(frame_count)
            .filter(|_| frame_count > 0)
            .ok_or(StudioError::TransitionDuration(
                super::TransitionKind::Stinger,
            ))?;
        // cut_ms / 1000 <= frame_count · den / num, in integers.
        let frames = u128::try_from(frame_count).unwrap_or(u128::MAX);
        let cut = u128::from(self.cut_ms) * u128::from(self.frame_rate.num);
        let length = frames.saturating_mul(1_000 * u128::from(self.frame_rate.den));
        let transition = Transition::stinger(duration_ms, self.cut_ms)?;
        if cut > length {
            return Err(StudioError::StingerCutPoint);
        }
        Ok(transition)
    }
}

/// The stinger of each canvas, if any.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct CanvasStingers {
    stingers: [Option<StingerSettings>; 2],
}

impl CanvasStingers {
    /// The stinger of `canvas`.
    #[must_use]
    pub fn get(&self, canvas: StudioCanvas) -> Option<&StingerSettings> {
        self.stingers[canvas_index(canvas)].as_ref()
    }

    /// Give the `target` canvases `stinger`, or none. Returns whether any
    /// of them changed.
    pub fn set(&mut self, target: CanvasTarget, stinger: Option<&StingerSettings>) -> bool {
        let mut changed = false;
        for canvas in target.canvases() {
            let slot = &mut self.stingers[canvas_index(canvas)];
            if slot.as_ref() != stinger {
                *slot = stinger.cloned();
                changed = true;
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::super::TransitionKind;
    use super::*;

    fn settings(rate: FrameRate, cut_ms: u32) -> StingerSettings {
        StingerSettings::new("stingers/swoosh", rate, cut_ms).unwrap()
    }

    #[test]
    fn a_stinger_needs_a_folder_and_a_frame_rate_in_range() {
        assert_eq!(
            StingerSettings::new("", FrameRate::FPS_60, 0),
            Err(StudioError::StingerFolder)
        );
        for rate in [
            FrameRate { num: 0, den: 1 },
            FrameRate { num: 60, den: 0 },
            FrameRate { num: 1, den: 2 },
            FrameRate { num: 241, den: 1 },
        ] {
            assert_eq!(
                StingerSettings::new("frames", rate, 0),
                Err(StudioError::StingerFrameRate),
                "{rate:?}"
            );
        }
        for rate in [
            FrameRate { num: 1, den: 1 },
            FrameRate::FILM,
            FrameRate::FPS_30,
            FrameRate { num: 240, den: 1 },
        ] {
            assert!(StingerSettings::new("frames", rate, 0).is_ok(), "{rate:?}");
        }
        let stinger = settings(FrameRate::FPS_30, 250);
        assert_eq!(stinger.folder(), Path::new("stingers/swoosh"));
        assert_eq!(stinger.frame_rate(), FrameRate::FPS_30);
        assert_eq!(stinger.cut_ms(), 250);
    }

    #[test]
    fn the_length_is_rounded_up_to_the_millisecond() {
        // 30 frames at 30 fps: one second exactly.
        assert_eq!(settings(FrameRate::FPS_30, 0).duration_ms(30), Some(1_000));
        // 10 frames at 60 fps: 166.67 ms, so 167.
        assert_eq!(settings(FrameRate::FPS_60, 0).duration_ms(10), Some(167));
        // 24 frames at 24000/1001: 1001 ms.
        assert_eq!(settings(FrameRate::FILM, 0).duration_ms(24), Some(1_001));
    }

    #[test]
    fn the_transition_carries_the_length_and_the_cut_point() {
        let transition = settings(FrameRate::FPS_60, 500).transition(60).unwrap();
        assert_eq!(transition.kind(), TransitionKind::Stinger);
        assert_eq!(transition.duration_ms(), 1_000);
        assert_eq!(transition.cut_point_ms(), Some(500));
        // The cut point may be the very end.
        assert!(settings(FrameRate::FPS_60, 1_000).transition(60).is_ok());
    }

    #[test]
    fn a_cut_point_past_the_last_frame_or_a_bad_length_is_refused() {
        // 10 frames at 60 fps end at 166.67 ms: 167 ms is past them, even
        // though the length in whole milliseconds is 167.
        let stinger = settings(FrameRate::FPS_60, 167);
        assert_eq!(stinger.transition(10), Err(StudioError::StingerCutPoint));
        assert!(settings(FrameRate::FPS_60, 166).transition(10).is_ok());
        let none = Err(StudioError::TransitionDuration(TransitionKind::Stinger));
        assert_eq!(settings(FrameRate::FPS_60, 0).transition(0), none);
        // Two frames at 60 fps are 34 ms, under the shortest transition.
        assert_eq!(settings(FrameRate::FPS_60, 0).transition(2), none);
        // 21 seconds at 1 fps is over the longest.
        let slow = settings(FrameRate { num: 1, den: 1 }, 0);
        assert_eq!(slow.transition(21), none);
        assert!(slow.transition(20).is_ok());
    }

    #[test]
    fn the_last_cut_point_offered_is_the_last_one_taken() {
        for rate in [
            FrameRate::FILM,
            FrameRate { num: 24, den: 1 },
            FrameRate::FPS_30,
            FrameRate::FPS_60,
            FrameRate { num: 240, den: 1 },
        ] {
            for frames in 12..120 {
                let stinger = settings(rate, 0);
                let length = stinger.duration_ms(frames).unwrap();
                let last = stinger.last_cut_ms(length);
                let cutting = |ms| stinger.cutting_at(ms).transition(frames);
                assert!(cutting(last).is_ok(), "{frames} at {rate:?}");
                assert!(cutting(last + 1).is_err(), "{frames} at {rate:?}");
            }
        }
    }

    #[test]
    fn another_frame_rate_keeps_the_cut_point_on_its_frame() {
        // Frame 12 of 24: half a second at 24 fps, 200 ms at 60.
        let film = settings(FrameRate { num: 24, den: 1 }, 500);
        let fast = film.at_rate(FrameRate::FPS_60).unwrap();
        assert_eq!((fast.cut_ms(), fast.frame_rate()), (200, FrameRate::FPS_60));
        assert_eq!(fast.folder(), film.folder());
        // A cut on the very end stays within the shorter length.
        let end = settings(FrameRate::FPS_30, 700).at_rate(FrameRate::FPS_60);
        assert!(end.unwrap().transition(21).is_ok());
        assert_eq!(
            film.at_rate(FrameRate { num: 0, den: 1 }),
            Err(StudioError::StingerFrameRate)
        );
        assert_eq!(film.cutting_at(40).cut_ms(), 40);
    }

    #[test]
    fn each_canvas_keeps_its_own_stinger() {
        let wide = settings(FrameRate::FPS_60, 400);
        let tall = StingerSettings::new("stingers/tall", FrameRate::FPS_30, 300).unwrap();
        let mut stingers = CanvasStingers::default();
        assert_eq!(stingers.get(StudioCanvas::Pc), None);
        assert!(stingers.set(CanvasTarget::Both, Some(&wide)));
        assert!(!stingers.set(CanvasTarget::Both, Some(&wide)));
        assert!(stingers.set(StudioCanvas::Mobile.into(), Some(&tall)));
        assert_eq!(stingers.get(StudioCanvas::Pc), Some(&wide));
        assert_eq!(stingers.get(StudioCanvas::Mobile), Some(&tall));
        assert!(stingers.set(StudioCanvas::Pc.into(), None));
        assert_eq!(stingers.get(StudioCanvas::Pc), None);
        assert_eq!(stingers.get(StudioCanvas::Mobile), Some(&tall));
    }
}
