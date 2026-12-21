//! Screenshots of the program (`TASK.md` 8.7).
//!
//! [`ScreenshotWriter`] saves one program frame as an image file in a
//! folder, never replacing a file that is there. The use case,
//! [`ScreenshotService`](crate::services::screenshot::ScreenshotService),
//! takes the latest frame the program preview drew, names the file after
//! the local time and checks free space before it asks the writer.
//!
//! Paths reach the UI, which shows them on the user's own screen, but
//! never the logs: a folder holds the account name.

use std::path::{Path, PathBuf};

use thiserror::Error;

/// One frame to save: rows of 8-bit blue, green, red and alpha, top row
/// first, `width * 4` bytes per row with no padding.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct BgraImage<'a> {
    /// Width in pixels, at least 1.
    pub width: u32,
    /// Height in pixels, at least 1.
    pub height: u32,
    /// `width * height * 4` bytes.
    pub bgra: &'a [u8],
}

impl BgraImage<'_> {
    /// Whether the size is at least one pixel and the bytes are exactly
    /// `width * height * 4`.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let expected = u128::from(self.width) * u128::from(self.height) * 4;
        self.width > 0 && self.height > 0 && expected == self.bgra.len() as u128
    }
}

impl std::fmt::Debug for BgraImage<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BgraImage")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("bytes", &self.bgra.len())
            .finish()
    }
}

/// Why an image file could not be written. Each sentence is for the
/// user's screen and holds no path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum ImageWriteError {
    /// The frame's size and bytes do not agree, or it is too large for
    /// the image format.
    #[error("The frame cannot be saved as an image.")]
    InvalidImage,
    /// The folder or its drive cannot be reached.
    #[error("The folder is not available.")]
    Unavailable,
    /// The system refused to write in the folder.
    #[error("No permission for the folder.")]
    Denied,
    /// The volume is full.
    #[error("The disk is full.")]
    Full,
    /// Every name the writer tries is taken.
    #[error("Too many screenshots have the same name.")]
    NamesTaken,
    /// The file could not be written, for another reason.
    #[error("The image could not be written.")]
    Failed,
}

/// Writes images to files.
///
/// Blocking: call it from a background executor.
pub trait ScreenshotWriter: Send + Sync {
    /// The extension of the files it writes, without the dot (`png`).
    fn extension(&self) -> &'static str;

    /// At most how many bytes the file of a `width` by `height` image
    /// takes, for the free-space check made before [`Self::write`].
    fn max_len(&self, width: u32, height: u32) -> u64;

    /// Write `image` to a new file in `folder` named `<stem>.<extension>`,
    /// or `<stem>-2.<extension>` and up when that name is taken; an
    /// existing file is never replaced. The file is complete and synced
    /// when this returns; on an error, nothing is left behind. Returns
    /// the file's path and length.
    ///
    /// # Errors
    ///
    /// Why the file could not be written.
    fn write(
        &self,
        folder: &Path,
        stem: &str,
        image: BgraImage<'_>,
    ) -> Result<(PathBuf, u64), ImageWriteError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_is_valid_only_when_its_bytes_match_its_size() {
        let bytes = [0_u8; 24];
        let image = |width, height, len| BgraImage {
            width,
            height,
            bgra: &bytes[..len],
        };
        assert!(image(3, 2, 24).is_valid());
        assert!(!image(3, 2, 23).is_valid());
        assert!(!image(0, 2, 0).is_valid());
        assert!(!image(3, 0, 0).is_valid());
        assert!(!image(u32::MAX, u32::MAX, 24).is_valid());
    }

    #[test]
    fn every_write_error_is_one_sentence_without_a_path() {
        for error in [
            ImageWriteError::InvalidImage,
            ImageWriteError::Unavailable,
            ImageWriteError::Denied,
            ImageWriteError::Full,
            ImageWriteError::NamesTaken,
            ImageWriteError::Failed,
        ] {
            let sentence = error.to_string();
            assert!(sentence.ends_with('.'), "{sentence}");
            assert!(!sentence.contains('/') && !sentence.contains('\\'));
        }
    }

    #[test]
    fn a_debug_print_never_carries_the_pixels() {
        let bytes = [7_u8; 4];
        let printed = format!(
            "{:?}",
            BgraImage {
                width: 1,
                height: 1,
                bgra: &bytes
            }
        );
        assert_eq!(printed, "BgraImage { width: 1, height: 1, bytes: 4 }");
    }
}
