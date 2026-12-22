//! A stinger loader that reads no disk, for the tests of the views and of
//! the composition root.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use openrecord_media_core::{FrameRate, Timestamp};

use super::{LoadedStinger, StingerLoader};
use crate::ports::compositor::{CompositorError, StingerMoment, StingerOverlay};

/// Finds ten frames, which draw nothing, in any folder but one named
/// [`EMPTY`](Self::EMPTY), and keeps what it was asked.
#[derive(Debug, Default)]
pub struct InMemoryStingerLoader {
    asked: Mutex<Vec<(PathBuf, FrameRate)>>,
}

impl InMemoryStingerLoader {
    /// The name of the folder that holds no frame.
    pub const EMPTY: &'static str = "empty";
    /// How many frames any other folder holds.
    pub const FRAMES: usize = 10;

    /// The folders read and the rates they were read at, oldest first.
    #[must_use]
    pub fn asked(&self) -> Vec<(PathBuf, FrameRate)> {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl StingerLoader for InMemoryStingerLoader {
    fn load(
        &self,
        folder: &Path,
        frame_rate: FrameRate,
        cut_point: Duration,
    ) -> Result<LoadedStinger, String> {
        self.load_cutting(folder, frame_rate, &|_| cut_point)
    }

    fn load_cutting(
        &self,
        folder: &Path,
        frame_rate: FrameRate,
        _: &dyn Fn(usize) -> Duration,
    ) -> Result<LoadedStinger, String> {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((folder.to_owned(), frame_rate));
        if folder.ends_with(Self::EMPTY) {
            return Err("The stinger folder holds no image.".to_owned());
        }
        Ok(LoadedStinger {
            overlay: Arc::new(Nothing),
            frames: Self::FRAMES,
        })
    }
}

/// A stinger whose frames draw nothing over the incoming scene.
struct Nothing;

impl StingerOverlay for Nothing {
    fn moment(&self, _start: Timestamp, _now: Timestamp) -> Result<StingerMoment, CompositorError> {
        Ok(StingerMoment {
            overlay: None,
            incoming: true,
        })
    }
}
