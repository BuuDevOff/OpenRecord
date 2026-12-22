//! Slideshow folders (ADR-0165): the image files of a folder, in the
//! natural order of their names, for the scene inputs to decode one at a
//! time with [`ImageFileLoader`](crate::ImageFileLoader).
//!
//! Only the folder itself is read, never a subfolder; a file counts as an
//! image by its extension (PNG, JPEG, BMP, GIF or WebP), as for stingers.
//! Errors never repeat the path or a file name: they are the user's
//! content.

use std::fs;
use std::path::{Path, PathBuf};

use openrecord_application::ports::program::ImageFolderReader;

use crate::image_sequence::{is_image_file, natural_order};

/// Lists the image files of a slideshow folder.
#[derive(Debug, Clone, Copy, Default)]
pub struct ImageFolderLister;

impl ImageFolderLister {
    /// A lister.
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl ImageFolderReader for ImageFolderLister {
    fn list(&self, folder: &Path, most: usize) -> Result<Vec<PathBuf>, String> {
        let metadata = fs::metadata(folder)
            .map_err(|_| "The slideshow folder could not be opened.".to_owned())?;
        if !metadata.is_dir() {
            return Err("Choose the slideshow's folder, not a file.".into());
        }
        let unreadable = || "The slideshow folder could not be read.".to_owned();
        let mut files = Vec::new();
        for entry in fs::read_dir(folder).map_err(|_| unreadable())? {
            let entry = entry.map_err(|_| unreadable())?;
            let path = entry.path();
            if is_image_file(&path) && entry.file_type().is_ok_and(|kind| !kind.is_dir()) {
                files.push(path);
            }
        }
        if files.is_empty() {
            return Err("The slideshow folder holds no PNG, JPEG, BMP, GIF or WebP image.".into());
        }
        if files.len() > most {
            return Err(format!(
                "The slideshow folder holds {} images; at most {most} are shown.",
                files.len()
            ));
        }
        files.sort_by(|a, b| natural_order(&file_name(a), &file_name(b)));
        Ok(files)
    }
}

/// The file name of `path`, lossily, for sorting only.
fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use image::{Rgba, RgbaImage};
    use openrecord_application::ports::program::StillImageLoader;
    use openrecord_media_core::{PixelFormat, VideoFrame};

    use super::*;
    use crate::ImageFileLoader;

    /// A fresh folder in the system's temporary directory, removed with
    /// the guard.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(test: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "openrecord-image-folder-{}-{test}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn path(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }

        fn png(&self, name: &str, pixel: [u8; 4]) {
            RgbaImage::from_pixel(3, 2, Rgba(pixel))
                .save(self.path(name))
                .unwrap();
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn names(files: &[PathBuf]) -> Vec<String> {
        files.iter().map(|path| file_name(path)).collect()
    }

    #[test]
    fn images_are_listed_in_natural_order_and_decode() {
        let scratch = Scratch::new("order");
        scratch.png("slide 10.png", [10, 0, 0, 255]);
        scratch.png("slide 9.PNG", [9, 0, 0, 255]);
        scratch.png("Slide 1.png", [1, 0, 0, 255]);
        fs::write(scratch.path("notes.txt"), b"not an image").unwrap();
        fs::create_dir(scratch.path("more.png")).unwrap();
        fs::create_dir(scratch.path("nested")).unwrap();
        RgbaImage::from_pixel(1, 1, Rgba([0; 4]))
            .save(scratch.path("nested").join("hidden.png"))
            .unwrap();
        let files = ImageFolderLister::new().list(&scratch.0, 1000).unwrap();
        assert_eq!(
            names(&files),
            ["Slide 1.png", "slide 9.PNG", "slide 10.png"]
        );
        let reds: Vec<u8> = files
            .iter()
            .map(|file| {
                let frame = ImageFileLoader::new().load(file).unwrap();
                let VideoFrame::Cpu { format, data, .. } = frame else {
                    panic!("a CPU frame");
                };
                assert_eq!(format, PixelFormat::Rgba8);
                data[0]
            })
            .collect();
        assert_eq!(reds, [1, 9, 10]);
    }

    #[test]
    fn a_folder_that_cannot_be_shown_says_why_without_its_name() {
        let scratch = Scratch::new("refused");
        let lister = ImageFolderLister::new();
        let refusals = [
            (
                lister.list(&scratch.path("secret missing"), 1000),
                "The slideshow folder could not be opened.",
            ),
            (
                {
                    scratch.png("secret.png", [0; 4]);
                    lister.list(&scratch.path("secret.png"), 1000)
                },
                "Choose the slideshow's folder, not a file.",
            ),
            (
                {
                    let empty = scratch.path("secret empty");
                    fs::create_dir(&empty).unwrap();
                    fs::write(empty.join("secret.txt"), b"no image").unwrap();
                    lister.list(&empty, 1000)
                },
                "The slideshow folder holds no PNG, JPEG, BMP, GIF or WebP image.",
            ),
        ];
        for (result, reason) in refusals {
            assert_eq!(result.unwrap_err(), reason);
        }
        scratch.png("secret 2.png", [0; 4]);
        let error = lister.list(&scratch.0, 1).unwrap_err();
        assert_eq!(
            error,
            "The slideshow folder holds 2 images; at most 1 are shown."
        );
        assert!(!error.contains("secret"));
    }
}
