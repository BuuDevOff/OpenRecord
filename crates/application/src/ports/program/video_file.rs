//! Video files decoded for video file sources (ADR-0193).
//!
//! The scene inputs open a file through
//! [`VideoFileReader::open_for_scene`] on a helper thread of their own and read it there, picture after picture,
//! as far ahead as their bounded queue lets them. The stream never leaves
//! that thread, so an adapter may keep thread-bound objects in it (Media
//! Foundation's source reader, a COM apartment).

use std::fmt;
use std::path::Path;

use openrecord_media_core::VideoFrame;

/// What a video file holds, as its reader found it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoFileInfo {
    /// Width of the pictures, in pixels.
    pub width: u32,
    /// Height of the pictures, in pixels.
    pub height: u32,
    /// Length of the file in nanoseconds, when the container gives it.
    pub duration_ns: Option<u64>,
    /// Whether the file holds an audio track.
    pub has_audio: bool,
}

/// One decoded picture.
#[derive(Clone)]
pub struct VideoFilePicture {
    /// When the picture shows, in nanoseconds from the start of the
    /// file.
    pub at_ns: u64,
    /// How long it shows, in nanoseconds, when the file says.
    pub duration_ns: Option<u64>,
    /// The picture: a CPU frame in BGRA8 or RGBA8 of the size in
    /// [`VideoFileInfo`].
    pub frame: VideoFrame,
}

impl fmt::Debug for VideoFilePicture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VideoFilePicture")
            .field("at_ns", &self.at_ns)
            .field("duration_ns", &self.duration_ns)
            .field("size", &self.frame.size())
            .finish_non_exhaustive()
    }
}

/// Opens video files.
pub trait VideoFileReader: Send + Sync {
    /// Open the video at `path` for reading from its start. Called on the
    /// thread that reads the returned stream.
    ///
    /// # Errors
    ///
    /// Why the video cannot be played, in one sentence for the user that
    /// does not repeat the path: the file is missing or cannot be read,
    /// holds no video, or this system has no decoder for its format.
    fn open(&self, path: &Path) -> Result<Box<dyn VideoFileStream>, String>;

    /// Open the video at `path` to be shown in `room`, in pixels: its
    /// pictures may come already made to fit it, never enlarged, when that
    /// costs less than whole ones. [`VideoFileStream::info`] still gives
    /// the size of the video. The default gives whole pictures.
    ///
    /// # Errors
    ///
    /// As [`open`](Self::open).
    fn open_for(&self, path: &Path, room: (u32, u32)) -> Result<Box<dyn VideoFileStream>, String> {
        let _ = room;
        self.open(path)
    }

    /// Open the video at `path` for a scene: whole pictures, the same as
    /// those of [`open`](Self::open), decoded by the graphics card where it
    /// gives them (ADR-0432). The default is `open`.
    ///
    /// # Errors
    ///
    /// As [`open`](Self::open).
    fn open_for_scene(&self, path: &Path) -> Result<Box<dyn VideoFileStream>, String> {
        self.open(path)
    }
}

/// An open video file, read on the thread that opened it.
pub trait VideoFileStream {
    /// What the file holds.
    fn info(&self) -> VideoFileInfo;

    /// The next picture in presentation order, or `None` after the last
    /// one.
    ///
    /// # Errors
    ///
    /// Why decoding stopped, in one sentence for the user that does not
    /// repeat the path.
    fn next_picture(&mut self) -> Result<Option<VideoFilePicture>, String>;

    /// Go to `at_ns` nanoseconds from the start of the file: the next
    /// picture is the one showing at that time (the first one when `at_ns`
    /// is before it, the last one when `at_ns` is past the end), and the
    /// pictures before it are skipped.
    ///
    /// # Errors
    ///
    /// Why the file cannot be read from there, in one sentence for the
    /// user that does not repeat the path.
    fn seek(&mut self, at_ns: u64) -> Result<(), String>;

    /// The pictures before the one showing at `at_ns` are no longer wanted:
    /// the reader fell behind the clock. The next picture may be that one
    /// (the last one when `at_ns` is past the end) instead of the next in
    /// order, without what an unwanted picture costs beyond decoding it.
    /// Never goes back. A stream that gains nothing by it does nothing,
    /// which is the default.
    fn skip_to(&mut self, at_ns: u64) {
        let _ = at_ns;
    }

    /// The room of [`VideoFileReader::open_for`] changed: the pictures read
    /// from now on may fit the new one. The default does nothing.
    fn set_room(&mut self, room: (u32, u32)) {
        let _ = room;
    }
}
