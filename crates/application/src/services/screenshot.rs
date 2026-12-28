//! The Screenshot use case (`TASK.md` 8.7): the latest program frame,
//! saved as an image in the recordings folder.
//!
//! [`ScreenshotService::take`], in order:
//!
//! 1. has the program preview draw a frame at the size of the canvas,
//!    whatever the size it is shown at; nothing is saved when there is
//!    none, or when its bytes do not match its size;
//! 2. asks the recordings folder where files go (it is made when
//!    missing, as for a recording);
//! 3. reads the free space on that volume and refuses when the image, at
//!    its largest, would leave less than the headroom: by default the
//!    critical level of ADR-0063, so a screenshot never brings a running
//!    recording to its low-space stop;
//! 4. has the writer save it as `Screenshot <date> <time>`, never
//!    replacing a file.
//!
//! Blocking: call it from a background executor. Logs carry what
//! happened, never the folder or the file name.

use std::path::PathBuf;
use std::sync::Arc;

use thiserror::Error;
use tracing::{info, warn};

use crate::ports::program::ProgramPreview;
use crate::ports::recorder::{LocalTime, RecordingFolder};
use crate::ports::screenshot::{BgraImage, ImageWriteError, ScreenshotWriter};
use crate::ports::volume_space::{SpaceThresholds, VolumeSpaceError, VolumeSpaceProbe};

/// A saved screenshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screenshot {
    /// The file. For the user's screen, never for the logs.
    pub path: PathBuf,
    /// Width of the image in pixels.
    pub width: u32,
    /// Height of the image in pixels.
    pub height: u32,
    /// Length of the file in bytes.
    pub bytes: u64,
    /// The preview frame it was taken from.
    pub sequence: u64,
}

/// Why no screenshot was saved. Each sentence is for the user's screen
/// and holds no path.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ScreenshotError {
    /// The program preview has drawn nothing yet, or is stopped.
    #[error(
        "There is no program picture to save yet: it is taken from the preview of the PC \
         canvas, so turn that on and keep it in view."
    )]
    NoFrame,
    /// The frame's size and bytes do not agree.
    #[error("The program picture cannot be saved.")]
    InvalidFrame,
    /// The recordings folder cannot take files; the reason is the
    /// folder's own sentence.
    #[error("{0}")]
    Folder(String),
    /// Free space could not be read.
    #[error("{0}")]
    Space(VolumeSpaceError),
    /// Too little space: the image would leave less than the headroom.
    #[error("There is not enough free disk space for the screenshot.")]
    NotEnoughSpace {
        /// Bytes free on the volume.
        available: u64,
        /// Bytes the image and the headroom need together.
        needed: u64,
    },
    /// The writer failed.
    #[error("{0}")]
    Write(ImageWriteError),
}

/// Saves the latest program frame as an image.
pub struct ScreenshotService {
    preview: Arc<dyn ProgramPreview>,
    folder: Arc<dyn RecordingFolder>,
    space: Arc<dyn VolumeSpaceProbe>,
    writer: Arc<dyn ScreenshotWriter>,
    headroom: u64,
}

impl std::fmt::Debug for ScreenshotService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScreenshotService")
            .field("headroom", &self.headroom)
            .finish_non_exhaustive()
    }
}

impl ScreenshotService {
    /// Screenshots of `preview`'s frames go to `folder`'s directory,
    /// written by `writer` once `space` says they fit with the default
    /// headroom ([`SpaceThresholds::DEFAULT`]'s critical floor).
    #[must_use]
    pub fn new(
        preview: Arc<dyn ProgramPreview>,
        folder: Arc<dyn RecordingFolder>,
        space: Arc<dyn VolumeSpaceProbe>,
        writer: Arc<dyn ScreenshotWriter>,
    ) -> Self {
        Self {
            preview,
            folder,
            space,
            writer,
            headroom: SpaceThresholds::DEFAULT.critical_floor,
        }
    }

    /// Keep at least `bytes` free after a screenshot, rather than the
    /// default. The critical floor of the thresholds in use is the right
    /// value while a recording may run on the same volume.
    #[must_use]
    pub fn with_headroom(mut self, bytes: u64) -> Self {
        self.headroom = bytes;
        self
    }

    /// Save the latest program frame. See the module documentation for
    /// the order of the checks.
    ///
    /// # Errors
    ///
    /// Why nothing was saved; nothing is left on disk then.
    pub fn take(&self) -> Result<Screenshot, ScreenshotError> {
        let frame = self.preview.picture().ok_or(ScreenshotError::NoFrame)?;
        let image = BgraImage {
            width: frame.width,
            height: frame.height,
            bgra: &frame.bgra,
        };
        if !image.is_valid() {
            warn!("screenshot refused: the frame's bytes do not match its size");
            return Err(ScreenshotError::InvalidFrame);
        }
        let directory = self.folder.directory().map_err(ScreenshotError::Folder)?;
        let available = self
            .space
            .space(&directory)
            .map_err(ScreenshotError::Space)?
            .available;
        let needed = self
            .writer
            .max_len(image.width, image.height)
            .saturating_add(self.headroom);
        if available < needed {
            warn!(
                available,
                needed, "screenshot refused: not enough free space"
            );
            return Err(ScreenshotError::NotEnoughSpace { available, needed });
        }
        let stem = screenshot_stem(self.folder.local_time());
        let (path, bytes) = self
            .writer
            .write(&directory, &stem, image)
            .map_err(|error| {
                warn!(%error, "screenshot not written");
                ScreenshotError::Write(error)
            })?;
        info!(
            width = image.width,
            height = image.height,
            bytes,
            "screenshot saved"
        );
        Ok(Screenshot {
            path,
            width: image.width,
            height: image.height,
            bytes,
            sequence: frame.sequence,
        })
    }
}

/// `Screenshot 2026-12-22 14-03-05`: sorts by time, and holds no
/// character a file system refuses.
#[must_use]
pub fn screenshot_stem(time: LocalTime) -> String {
    format!(
        "Screenshot {:04}-{:02}-{:02} {:02}-{:02}-{:02}",
        time.year, time.month, time.day, time.hour, time.minute, time.second
    )
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Mutex;

    use super::*;
    use crate::ports::program::{PreviewFrame, PreviewStatus};
    use crate::ports::volume_space::VolumeSpace;
    use crate::stand_ins::InMemoryVolumeSpace;

    const TIME: LocalTime = LocalTime {
        year: 2026,
        month: 12,
        day: 2,
        hour: 9,
        minute: 5,
        second: 7,
    };

    struct Preview(Option<Arc<PreviewFrame>>);

    impl ProgramPreview for Preview {
        fn status(&self) -> PreviewStatus {
            PreviewStatus::Stopped
        }
        fn start(&self, _: u32, _: u32) {}
        fn stop(&self) {}
        fn latest(&self) -> Option<Arc<PreviewFrame>> {
            self.0.clone()
        }
    }

    struct Folder(Result<PathBuf, String>);

    impl RecordingFolder for Folder {
        fn directory(&self) -> Result<PathBuf, String> {
            self.0.clone()
        }
        fn local_time(&self) -> LocalTime {
            TIME
        }
    }

    /// Folder, stem, width, height and pixels of a write.
    type Written = (PathBuf, String, u32, u32, Vec<u8>);

    /// Records what it was asked to write.
    #[derive(Default)]
    struct Writer {
        written: Mutex<Vec<Written>>,
        fail: Option<ImageWriteError>,
    }

    impl ScreenshotWriter for Writer {
        fn extension(&self) -> &'static str {
            "png"
        }
        fn max_len(&self, width: u32, height: u32) -> u64 {
            u64::from(width) * u64::from(height) * 4 + 100
        }
        fn write(
            &self,
            folder: &Path,
            stem: &str,
            image: BgraImage<'_>,
        ) -> Result<(PathBuf, u64), ImageWriteError> {
            if let Some(error) = self.fail {
                return Err(error);
            }
            self.written.lock().unwrap().push((
                folder.to_path_buf(),
                stem.to_owned(),
                image.width,
                image.height,
                image.bgra.to_vec(),
            ));
            Ok((folder.join(format!("{stem}.png")), 42))
        }
    }

    fn frame(width: u32, height: u32, len: usize) -> Arc<PreviewFrame> {
        Arc::new(PreviewFrame {
            width,
            height,
            bgra: (0..len)
                .map(|i| u8::try_from(i % 251).unwrap())
                .collect::<Vec<_>>()
                .into(),
            sequence: 9,
        })
    }

    fn space(available: u64) -> Arc<InMemoryVolumeSpace> {
        Arc::new(InMemoryVolumeSpace::new(Ok(VolumeSpace {
            available,
            total: u64::MAX,
        })))
    }

    fn rig(
        frame: Option<Arc<PreviewFrame>>,
        available: u64,
        writer: Arc<Writer>,
    ) -> (Arc<InMemoryVolumeSpace>, ScreenshotService) {
        let probe = space(available);
        let service = ScreenshotService::new(
            Arc::new(Preview(frame)),
            Arc::new(Folder(Ok(PathBuf::from("shots")))),
            probe.clone(),
            writer,
        )
        .with_headroom(1_000);
        (probe, service)
    }

    #[test]
    fn the_latest_frame_is_written_under_a_time_name_in_the_recordings_folder() {
        let writer = Arc::new(Writer::default());
        let (probe, service) = rig(Some(frame(4, 3, 48)), 10_000, writer.clone());
        let shot = service.take().unwrap();
        assert_eq!(
            shot,
            Screenshot {
                path: PathBuf::from("shots").join("Screenshot 2026-12-02 09-05-07.png"),
                width: 4,
                height: 3,
                bytes: 42,
                sequence: 9,
            }
        );
        let written = writer.written.lock().unwrap();
        assert_eq!(written.len(), 1);
        let (folder, stem, width, height, bytes) = &written[0];
        assert_eq!(folder, &PathBuf::from("shots"));
        assert_eq!(stem, "Screenshot 2026-12-02 09-05-07");
        assert_eq!((*width, *height), (4, 3));
        assert_eq!(bytes, &frame(4, 3, 48).bgra.to_vec());
        assert_eq!(probe.asked(), vec![PathBuf::from("shots")]);
    }

    #[test]
    fn nothing_is_written_without_a_frame_or_with_a_bad_one() {
        let writer = Arc::new(Writer::default());
        let (probe, service) = rig(None, u64::MAX, writer.clone());
        assert_eq!(service.take(), Err(ScreenshotError::NoFrame));
        assert_eq!(probe.asked(), Vec::<PathBuf>::new());

        let (_, service) = rig(Some(frame(4, 3, 47)), u64::MAX, writer.clone());
        assert_eq!(service.take(), Err(ScreenshotError::InvalidFrame));
        assert_eq!(writer.written.lock().unwrap().len(), 0);
    }

    #[test]
    fn the_image_and_the_headroom_must_both_fit() {
        // 4 x 3 at most 148 bytes, plus 1,000 of headroom.
        let writer = Arc::new(Writer::default());
        let (probe, service) = rig(Some(frame(4, 3, 48)), 1_147, writer.clone());
        assert_eq!(
            service.take(),
            Err(ScreenshotError::NotEnoughSpace {
                available: 1_147,
                needed: 1_148
            })
        );
        assert_eq!(writer.written.lock().unwrap().len(), 0);
        probe.set(Ok(VolumeSpace {
            available: 1_148,
            total: u64::MAX,
        }));
        assert!(service.take().is_ok());
    }

    #[test]
    fn the_default_headroom_is_the_critical_floor() {
        let writer = Arc::new(Writer::default());
        let floor = SpaceThresholds::DEFAULT.critical_floor;
        let service = ScreenshotService::new(
            Arc::new(Preview(Some(frame(1, 1, 4)))),
            Arc::new(Folder(Ok(PathBuf::from("shots")))),
            space(floor + 103),
            writer.clone(),
        );
        assert!(matches!(
            service.take(),
            Err(ScreenshotError::NotEnoughSpace { .. })
        ));
        let service = ScreenshotService::new(
            Arc::new(Preview(Some(frame(1, 1, 4)))),
            Arc::new(Folder(Ok(PathBuf::from("shots")))),
            space(floor + 104),
            writer,
        );
        assert!(service.take().is_ok());
    }

    #[test]
    fn folder_space_and_writer_failures_are_reported() {
        let writer = Arc::new(Writer::default());
        let service = ScreenshotService::new(
            Arc::new(Preview(Some(frame(1, 1, 4)))),
            Arc::new(Folder(Err("The folder is not available.".into()))),
            space(u64::MAX),
            writer.clone(),
        );
        assert_eq!(
            service.take().unwrap_err().to_string(),
            "The folder is not available."
        );

        let (probe, service) = rig(Some(frame(1, 1, 4)), 0, writer.clone());
        probe.set(Err(VolumeSpaceError::Unreadable));
        assert_eq!(
            service.take(),
            Err(ScreenshotError::Space(VolumeSpaceError::Unreadable))
        );

        let failing = Arc::new(Writer {
            fail: Some(ImageWriteError::Full),
            ..Writer::default()
        });
        let (_, service) = rig(Some(frame(1, 1, 4)), u64::MAX, failing);
        assert_eq!(
            service.take(),
            Err(ScreenshotError::Write(ImageWriteError::Full))
        );
        assert_eq!(writer.written.lock().unwrap().len(), 0);
    }

    #[test]
    fn the_stem_pads_every_field() {
        assert_eq!(screenshot_stem(TIME), "Screenshot 2026-12-02 09-05-07");
    }
}
