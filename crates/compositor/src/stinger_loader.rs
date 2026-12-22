//! Stingers read from their folder (TASK.md 5.7a, 5.7b; ADR-0141,
//! ADR-0194): the frames a [`StingerFrames`] decodes, the image sequence
//! loader of the capture crate in the app, played by a [`Stinger`].
//!
//! Errors are sentences for the user that name no file: the folder and
//! its files are the user's content. Why the stinger refused decoded
//! frames is logged, without a path.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::services::studio::stingers::{
    LoadedStinger, StingerFrames, StingerLoader,
};
use openrecord_media_core::FrameRate;
use tracing::warn;

use crate::Stinger;

/// Makes a [`Stinger`] of the frames of a folder.
pub struct FolderStingerLoader {
    frames: Arc<dyn StingerFrames>,
}

impl std::fmt::Debug for FolderStingerLoader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FolderStingerLoader")
            .finish_non_exhaustive()
    }
}

impl FolderStingerLoader {
    /// A loader of the frames `frames` decodes.
    #[must_use]
    pub fn new(frames: Arc<dyn StingerFrames>) -> Self {
        Self { frames }
    }
}

impl StingerLoader for FolderStingerLoader {
    fn load(
        &self,
        folder: &Path,
        frame_rate: FrameRate,
        cut_point: Duration,
    ) -> Result<LoadedStinger, String> {
        self.load_cutting(folder, frame_rate, &|_| cut_point)
    }

    /// Decodes the folder once: the cut point follows the frames read.
    fn load_cutting(
        &self,
        folder: &Path,
        frame_rate: FrameRate,
        cut_point: &dyn Fn(usize) -> Duration,
    ) -> Result<LoadedStinger, String> {
        let frames = self.frames.read(folder)?;
        let count = frames.len();
        let stinger = Stinger::new(frames, frame_rate, cut_point(count)).map_err(|error| {
            warn!(%error, "the stinger's frames cannot be played");
            "The stinger's frames cannot be played with this frame rate and cut point.".to_owned()
        })?;
        Ok(LoadedStinger {
            overlay: Arc::new(stinger),
            frames: count,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Mutex;

    use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

    use super::*;

    /// Answers the frames it was given for any folder, and keeps the
    /// folders asked.
    struct Frames {
        frames: Result<Vec<VideoFrame>, String>,
        asked: Mutex<Vec<PathBuf>>,
    }

    impl StingerFrames for Frames {
        fn read(&self, folder: &Path) -> Result<Vec<VideoFrame>, String> {
            self.asked.lock().unwrap().push(folder.to_owned());
            self.frames.clone()
        }
    }

    /// A 2 x 2 RGBA8 frame whose every pixel has red `red`.
    fn frame(red: u8) -> VideoFrame {
        VideoFrame::Cpu {
            format: PixelFormat::Rgba8,
            width: 2,
            height: 2,
            stride: 8,
            data: Arc::from([red, 0, 0, 128].repeat(4).into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(0),
        }
    }

    fn red(frame: Option<&VideoFrame>) -> Option<u8> {
        match frame? {
            VideoFrame::Cpu { data, .. } => Some(data[0]),
            VideoFrame::Gpu { .. } => None,
        }
    }

    fn loader(frames: Result<Vec<VideoFrame>, String>) -> (Arc<Frames>, FolderStingerLoader) {
        let frames = Arc::new(Frames {
            frames,
            asked: Mutex::new(Vec::new()),
        });
        let loader = FolderStingerLoader::new(Arc::clone(&frames) as Arc<dyn StingerFrames>);
        (frames, loader)
    }

    fn at_ms(ms: i64) -> Timestamp {
        Timestamp::from_nanos(ms * 1_000_000)
    }

    #[test]
    fn the_frames_of_a_folder_play_in_order_and_cut_at_the_cut_point() {
        let (frames, stingers) = loader(Ok(vec![frame(10), frame(20), frame(30)]));
        let loaded = stingers
            .load(
                Path::new("stinger"),
                FrameRate { num: 10, den: 1 },
                Duration::from_millis(150),
            )
            .unwrap();
        assert_eq!(*frames.asked.lock().unwrap(), [PathBuf::from("stinger")]);
        assert_eq!(loaded.frames, 3);
        let start = at_ms(1_000);
        let seen: Vec<_> = [0, 100, 149, 150, 250, 300]
            .into_iter()
            .map(|ms| {
                let moment = loaded.overlay.moment(start, at_ms(1_000 + ms)).unwrap();
                (red(moment.overlay.as_ref()), moment.incoming)
            })
            .collect();
        assert_eq!(
            seen,
            [
                (Some(10), false),
                (Some(20), false),
                (Some(20), false),
                (Some(20), true),
                (Some(30), true),
                (None, true),
            ]
        );
    }

    #[test]
    fn unreadable_frames_and_a_late_cut_point_are_refused_in_a_sentence() {
        let (_, unreadable) = loader(Err("The stinger folder could not be read.".into()));
        assert_eq!(
            unreadable
                .load(Path::new("stinger"), FrameRate::FPS_30, Duration::ZERO)
                .unwrap_err(),
            "The stinger folder could not be read."
        );
        // One frame at 10 per second ends at 100 ms.
        let (_, late) = loader(Ok(vec![frame(1)]));
        assert_eq!(
            late.load(
                Path::new("stinger"),
                FrameRate { num: 10, den: 1 },
                Duration::from_millis(200),
            )
            .unwrap_err(),
            "The stinger's frames cannot be played with this frame rate and cut point."
        );
    }
}
