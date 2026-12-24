//! The still pictures of the library (ADR-0354): a screenshot, and the
//! first picture of a video, made to fit the room they are shown in. For
//! the photo viewer and the thumbnails. Logs nothing; the refusals never
//! repeat a path.

use std::path::Path;
use std::sync::Arc;

use crate::ports::program::{StillImageLoader, VideoFileReader};
use crate::services::picture_fit::{fitted, Fitted};

const NO_PICTURE: &str = "This video has no picture.";
const UNREADABLE: &str = "This picture could not be read.";
const NO_VIDEOS: &str = "Open Record cannot play videos on this system yet.";

/// Reads the pictures of files.
pub struct LibraryPictures {
    images: Arc<dyn StillImageLoader>,
    videos: Option<Arc<dyn VideoFileReader>>,
}

impl std::fmt::Debug for LibraryPictures {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LibraryPictures")
            .field("videos", &self.videos.is_some())
            .finish_non_exhaustive()
    }
}

impl LibraryPictures {
    /// Reads images with `images` and videos with `videos`, when this
    /// system has a reader.
    #[must_use]
    pub fn new(
        images: Arc<dyn StillImageLoader>,
        videos: Option<Arc<dyn VideoFileReader>>,
    ) -> Self {
        Self { images, videos }
    }

    /// The image at `path`, made to fit `room`, in pixels. Blocks: call it
    /// from a background thread. The file is closed when it returns.
    ///
    /// # Errors
    ///
    /// Why it cannot be shown, in one sentence for the user.
    pub fn photo(&self, path: &Path, room: (u32, u32)) -> Result<Fitted, String> {
        fitted(&self.images.load(path)?, room).ok_or_else(|| UNREADABLE.to_owned())
    }

    /// The first picture of the video at `path`, made to fit `room`, in
    /// pixels. Blocks: call it from a background thread. The file is
    /// closed when it returns.
    ///
    /// # Errors
    ///
    /// Why it cannot be shown, in one sentence for the user.
    pub fn first_picture(&self, path: &Path, room: (u32, u32)) -> Result<Fitted, String> {
        let videos = self.videos.as_ref().ok_or_else(|| NO_VIDEOS.to_owned())?;
        let mut stream = videos.open(path)?;
        let picture = stream
            .next_picture()?
            .ok_or_else(|| NO_PICTURE.to_owned())?;
        fitted(&picture.frame, room).ok_or_else(|| UNREADABLE.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

    use super::*;
    use crate::ports::program::{VideoFileInfo, VideoFilePicture, VideoFileStream};

    fn frame(value: u8) -> VideoFrame {
        VideoFrame::Cpu {
            format: PixelFormat::Rgba8,
            width: 40,
            height: 20,
            stride: 160,
            data: Arc::from(vec![value; 160 * 20]),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(0),
        }
    }

    struct Images;

    impl StillImageLoader for Images {
        fn load(&self, path: &Path) -> Result<VideoFrame, String> {
            if path == Path::new("gone.png") {
                return Err("The file is missing.".to_owned());
            }
            Ok(frame(9))
        }
    }

    struct Videos {
        pictures: usize,
    }

    impl VideoFileReader for Videos {
        fn open(&self, _: &Path) -> Result<Box<dyn VideoFileStream>, String> {
            Ok(Box::new(Stream(self.pictures)))
        }
    }

    struct Stream(usize);

    impl VideoFileStream for Stream {
        fn info(&self) -> VideoFileInfo {
            VideoFileInfo {
                width: 40,
                height: 20,
                duration_ns: None,
                has_audio: false,
            }
        }

        fn next_picture(&mut self) -> Result<Option<VideoFilePicture>, String> {
            let Some(left) = self.0.checked_sub(1) else {
                return Ok(None);
            };
            self.0 = left;
            Ok(Some(VideoFilePicture {
                at_ns: 0,
                duration_ns: None,
                frame: frame(7),
            }))
        }

        fn seek(&mut self, _: u64) -> Result<(), String> {
            Ok(())
        }

        fn skip_to(&mut self, _: u64) {}
    }

    #[test]
    fn a_photo_and_the_first_picture_of_a_video_fit_their_room() {
        let pictures =
            LibraryPictures::new(Arc::new(Images), Some(Arc::new(Videos { pictures: 3 })));
        let photo = pictures.photo(Path::new("a.png"), (20, 20)).unwrap();
        assert_eq!((photo.width, photo.height, photo.bgra[0]), (20, 10, 9));
        let first = pictures
            .first_picture(Path::new("a.mp4"), (10, 10))
            .unwrap();
        assert_eq!((first.width, first.height, first.bgra[0]), (10, 5, 7));
    }

    #[test]
    fn what_cannot_be_shown_says_why() {
        let pictures = LibraryPictures::new(Arc::new(Images), None);
        assert_eq!(
            pictures.photo(Path::new("gone.png"), (9, 9)),
            Err("The file is missing.".to_owned())
        );
        assert_eq!(
            pictures.first_picture(Path::new("a.mp4"), (9, 9)),
            Err(NO_VIDEOS.to_owned())
        );
        let empty = LibraryPictures::new(Arc::new(Images), Some(Arc::new(Videos { pictures: 0 })));
        assert_eq!(
            empty.first_picture(Path::new("a.mp4"), (9, 9)),
            Err(NO_PICTURE.to_owned())
        );
    }
}
