//! Image sequences for stinger transitions (TASK.md 5.7b, ADR-0141).
//!
//! A stinger is a folder of numbered images with alpha. Every image file
//! of the folder (by extension: PNG, JPEG, BMP, GIF or WebP) is one
//! frame, in the natural order of the file names, so `frame_2.png` comes
//! before `frame_10.png`; other files are ignored. Each frame is decoded
//! by [`ImageFileLoader`], with its limits, into a straight-alpha RGBA8
//! frame.
//!
//! The frames are decoded once, when the stinger is chosen, so nothing
//! reads the disk while a transition is on air, and every frame stays in
//! memory: the number of frames and their decoded size are bounded, and
//! a folder that would exceed them is refused before its frames are
//! decoded. Errors never repeat a path or a file name: they are the
//! user's content.

use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};

use openrecord_application::ports::program::StillImageLoader;
use openrecord_media_core::VideoFrame;

use crate::ImageFileLoader;

/// Most frames in one stinger: 20 seconds at 60 frames per second.
pub const MAX_SEQUENCE_FRAMES: usize = 1_200;
/// Most bytes of decoded frames in one stinger: 1 GiB, about 128 frames
/// of 1920 x 1080.
pub const MAX_SEQUENCE_BYTES: u64 = 1 << 30;

/// The extensions read as frames, lower case.
const EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "bmp", "gif", "webp"];

/// Decodes the image files of a folder into the frames of a stinger.
#[derive(Debug, Clone, Copy)]
pub struct ImageSequenceLoader {
    images: ImageFileLoader,
    most_frames: usize,
    most_bytes: u64,
}

impl Default for ImageSequenceLoader {
    fn default() -> Self {
        Self {
            images: ImageFileLoader::new(),
            most_frames: MAX_SEQUENCE_FRAMES,
            most_bytes: MAX_SEQUENCE_BYTES,
        }
    }
}

impl ImageSequenceLoader {
    /// A loader with the default limits.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A loader with other limits, for tests.
    #[cfg(test)]
    fn with_limits(most_frames: usize, most_bytes: u64) -> Self {
        Self {
            images: ImageFileLoader::new(),
            most_frames,
            most_bytes,
        }
    }

    /// The frames of the stinger in `folder`, in play order: RGBA8 CPU
    /// frames of one size, with straight alpha.
    ///
    /// # Errors
    ///
    /// A sentence for the user, naming no file: the folder is missing or
    /// cannot be read, is a file, holds no image, holds too many, or
    /// frames too large in all; a frame cannot be decoded; frames differ
    /// in size.
    pub fn load(&self, folder: &Path) -> Result<Vec<VideoFrame>, String> {
        let metadata = fs::metadata(folder)
            .map_err(|_| "The stinger folder could not be opened.".to_owned())?;
        if !metadata.is_dir() {
            return Err("Choose the folder of the stinger's frames, not a file.".into());
        }
        let files = self.frame_files(folder)?;
        let total = files.len();
        let mut frames: Vec<VideoFrame> = Vec::with_capacity(total);
        for (index, file) in files.iter().enumerate() {
            let number = index + 1;
            let frame = self
                .images
                .load(file)
                .map_err(|error| format!("Stinger frame {number} of {total}: {error}"))?;
            match frames.first() {
                None => self.check_bytes(frame.size(), total)?,
                Some(first) if first.size() != frame.size() => {
                    let ((width, height), (first_width, first_height)) =
                        (frame.size(), first.size());
                    return Err(format!(
                        "Stinger frame {number} is {width} x {height} pixels and the first \
                         one {first_width} x {first_height}: every frame must have the same size."
                    ));
                }
                Some(_) => {}
            }
            frames.push(frame);
        }
        Ok(frames)
    }

    /// The image files of `folder`, in natural order, checked against
    /// the frame limit.
    fn frame_files(&self, folder: &Path) -> Result<Vec<PathBuf>, String> {
        let unreadable = || "The stinger folder could not be read.".to_owned();
        let mut files = Vec::new();
        for entry in fs::read_dir(folder).map_err(|_| unreadable())? {
            let entry = entry.map_err(|_| unreadable())?;
            let path = entry.path();
            if is_image_file(&path) && entry.file_type().is_ok_and(|kind| !kind.is_dir()) {
                files.push(path);
            }
        }
        if files.is_empty() {
            return Err(
                "The stinger folder holds no PNG, JPEG, BMP, GIF or WebP frame.".to_owned(),
            );
        }
        if files.len() > self.most_frames {
            return Err(format!(
                "The stinger has {} frames; at most {} are played.",
                files.len(),
                self.most_frames
            ));
        }
        files.sort_by(|a, b| natural_order(&file_name(a), &file_name(b)));
        Ok(files)
    }

    /// Refuse `count` frames of `size` whose decoded bytes exceed the
    /// limit, before decoding the others.
    fn check_bytes(&self, (width, height): (u32, u32), count: usize) -> Result<(), String> {
        let frame = u64::from(width) * u64::from(height) * 4;
        let all = frame.saturating_mul(u64::try_from(count).unwrap_or(u64::MAX));
        if all > self.most_bytes {
            return Err(format!(
                "The stinger's {count} frames of {width} x {height} pixels would take {} MiB \
                 of memory; at most {} MiB.",
                all.div_ceil(1 << 20),
                self.most_bytes >> 20
            ));
        }
        Ok(())
    }
}

/// Whether `path` names an image file by its extension.
pub(crate) fn is_image_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            EXTENSIONS
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

/// The file name of `path`, lossily, for sorting only.
fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

/// Natural order: runs of digits compare as numbers (`2` before `10`,
/// leading zeros ignored), other characters case-insensitively; ties
/// fall back to the plain names, so the order is total.
pub(crate) fn natural_order(a: &str, b: &str) -> Ordering {
    let (mut left, mut right) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (left.peek().copied(), right.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let first = digits(&mut left);
                let second = digits(&mut right);
                let order = first
                    .len()
                    .cmp(&second.len())
                    .then_with(|| first.cmp(&second));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                let order = x.to_lowercase().cmp(y.to_lowercase());
                if order != Ordering::Equal {
                    return order;
                }
                left.next();
                right.next();
            }
        }
    }
}

/// The run of digits at the front of `chars`, without leading zeros.
fn digits(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut run = String::new();
    while let Some(digit) = chars.next_if(char::is_ascii_digit) {
        if !(run.is_empty() && digit == '0') {
            run.push(digit);
        }
    }
    run
}

#[cfg(test)]
mod tests {
    use image::{Rgba, RgbaImage};
    use openrecord_media_core::PixelFormat;

    use super::*;

    /// A fresh folder in the system's temporary directory, removed with
    /// the guard.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(test: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "openrecord-image-sequence-{}-{test}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn path(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }

        /// A `width` x `height` PNG whose every pixel is `pixel`.
        fn png(&self, name: &str, (width, height): (u32, u32), pixel: [u8; 4]) {
            RgbaImage::from_pixel(width, height, Rgba(pixel))
                .save(self.path(name))
                .unwrap();
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// The first pixel of a CPU frame.
    fn first_pixel(frame: &VideoFrame) -> [u8; 4] {
        let VideoFrame::Cpu { data, format, .. } = frame else {
            panic!("a CPU frame");
        };
        assert_eq!(*format, PixelFormat::Rgba8);
        [data[0], data[1], data[2], data[3]]
    }

    #[test]
    fn frames_play_in_the_natural_order_of_their_names_with_their_alpha() {
        let scratch = Scratch::new("order");
        for (name, value) in [
            ("frame_10.png", 10),
            ("frame_2.png", 2),
            ("frame_1.png", 1),
            ("Frame_003.PNG", 3),
        ] {
            scratch.png(name, (4, 2), [value, 0, 0, 40 + value]);
        }
        fs::write(scratch.path("notes.txt"), b"not a frame").unwrap();
        fs::write(scratch.path("Thumbs.db"), b"not a frame").unwrap();
        fs::create_dir(scratch.path("more.png")).unwrap();
        let frames = ImageSequenceLoader::new().load(&scratch.0).unwrap();
        let firsts: Vec<_> = frames.iter().map(first_pixel).collect();
        assert_eq!(
            firsts,
            [[1, 0, 0, 41], [2, 0, 0, 42], [3, 0, 0, 43], [10, 0, 0, 50]]
        );
        assert!(frames.iter().all(|frame| frame.size() == (4, 2)));
    }

    #[test]
    fn natural_order_compares_numbers_as_numbers() {
        let mut names = vec!["b1", "a10", "a2", "a02", "A3", "a", "10", "9"];
        names.sort_by(|a, b| natural_order(a, b));
        assert_eq!(names, ["9", "10", "a", "a02", "a2", "A3", "a10", "b1"]);
    }

    #[test]
    fn a_missing_folder_a_file_or_a_folder_without_frames_is_refused() {
        let scratch = Scratch::new("refused");
        let loader = ImageSequenceLoader::new();
        assert_eq!(
            loader.load(&scratch.path("missing")).unwrap_err(),
            "The stinger folder could not be opened."
        );
        scratch.png("single.png", (2, 2), [1, 2, 3, 4]);
        assert_eq!(
            loader.load(&scratch.path("single.png")).unwrap_err(),
            "Choose the folder of the stinger's frames, not a file."
        );
        let empty = scratch.path("empty");
        fs::create_dir(&empty).unwrap();
        fs::write(empty.join("readme.txt"), b"no frames here").unwrap();
        assert_eq!(
            loader.load(&empty).unwrap_err(),
            "The stinger folder holds no PNG, JPEG, BMP, GIF or WebP frame."
        );
    }

    #[test]
    fn an_unreadable_frame_is_refused_by_its_number_without_its_name() {
        let scratch = Scratch::new("damaged");
        scratch.png("secret_1.png", (2, 2), [1, 2, 3, 4]);
        fs::write(scratch.path("secret_2.png"), b"this is not a PNG at all").unwrap();
        scratch.png("secret_3.png", (2, 2), [1, 2, 3, 4]);
        let error = ImageSequenceLoader::new().load(&scratch.0).unwrap_err();
        assert!(error.starts_with("Stinger frame 2 of 3: "), "{error}");
        assert!(error.ends_with('.'), "{error}");
        assert!(!error.contains("secret"), "{error}");
    }

    #[test]
    fn frames_of_different_sizes_are_refused() {
        let scratch = Scratch::new("sizes");
        scratch.png("1.png", (4, 2), [0; 4]);
        scratch.png("2.png", (4, 2), [0; 4]);
        scratch.png("3.png", (2, 4), [0; 4]);
        assert_eq!(
            ImageSequenceLoader::new().load(&scratch.0).unwrap_err(),
            "Stinger frame 3 is 2 x 4 pixels and the first one 4 x 2: every frame \
             must have the same size."
        );
    }

    #[test]
    fn too_many_frames_or_bytes_are_refused_before_decoding_them_all() {
        let scratch = Scratch::new("limits");
        for index in 1..=3 {
            scratch.png(&format!("{index}.png"), (64, 64), [0; 4]);
        }
        // A damaged last frame shows the limits are checked first.
        fs::write(scratch.path("4.png"), b"damaged").unwrap();
        assert_eq!(
            ImageSequenceLoader::with_limits(3, MAX_SEQUENCE_BYTES)
                .load(&scratch.0)
                .unwrap_err(),
            "The stinger has 4 frames; at most 3 are played."
        );
        // Four frames of 64 x 64 are 64 KiB; allow 48 KiB.
        let error = ImageSequenceLoader::with_limits(10, 48 * 1024)
            .load(&scratch.0)
            .unwrap_err();
        assert!(
            error.starts_with("The stinger's 4 frames of 64 x 64 pixels would take 1 MiB"),
            "{error}"
        );
    }
}
