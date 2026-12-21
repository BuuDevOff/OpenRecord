//! Screenshot files (`TASK.md` 8.7): [`FsScreenshotWriter`] saves a frame
//! as a PNG ([`crate::png`]) in a folder.
//!
//! The file is created with `create_new`, so an existing file is never
//! opened or replaced: `<stem>.png`, then `<stem>-2.png` up to
//! `<stem>-99.png`. It is written whole, synced, and removed again when
//! any step fails, so a failed screenshot leaves nothing behind.
//!
//! Logs carry the kind of error only, never the folder or a file name.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use openrecord_application::ports::screenshot::{BgraImage, ImageWriteError, ScreenshotWriter};
use tracing::warn;

use crate::png::{encode_bgra, max_png_len};
use crate::volume_space::root_exists;

/// Names tried per screenshot: `<stem>`, then `<stem>-2` up to this.
const MAX_NAMES: u32 = 99;

/// Writes screenshots as PNG files.
#[derive(Debug, Default, Clone, Copy)]
pub struct FsScreenshotWriter;

impl ScreenshotWriter for FsScreenshotWriter {
    fn extension(&self) -> &'static str {
        "png"
    }

    fn max_len(&self, width: u32, height: u32) -> u64 {
        max_png_len(width, height)
    }

    fn write(
        &self,
        folder: &Path,
        stem: &str,
        image: BgraImage<'_>,
    ) -> Result<(PathBuf, u64), ImageWriteError> {
        if !image.is_valid() || stem.is_empty() || stem.contains(['/', '\\']) {
            return Err(ImageWriteError::InvalidImage);
        }
        let png = encode_bgra(image.width, image.height, image.bgra)
            .map_err(|_| ImageWriteError::InvalidImage)?;
        let (path, file) = create(folder, stem)?;
        if let Err(error) = fill(file, &png) {
            warn!(kind = ?error.kind(), "screenshot file not written; removing it");
            if let Err(removal) = fs::remove_file(&path) {
                warn!(kind = ?removal.kind(), "unfinished screenshot file not removed");
            }
            return Err(problem(folder, &error));
        }
        Ok((path, png.len() as u64))
    }
}

/// A new file for the screenshot: the first free name.
fn create(folder: &Path, stem: &str) -> Result<(PathBuf, File), ImageWriteError> {
    for index in 1..=MAX_NAMES {
        let name = if index == 1 {
            format!("{stem}.png")
        } else {
            format!("{stem}-{index}.png")
        };
        let path = folder.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => {
                warn!(kind = ?error.kind(), "screenshot file not created");
                return Err(problem(folder, &error));
            }
        }
    }
    Err(ImageWriteError::NamesTaken)
}

fn fill(mut file: File, png: &[u8]) -> io::Result<()> {
    file.write_all(png)?;
    file.sync_all()
}

fn problem(folder: &Path, error: &io::Error) -> ImageWriteError {
    if !root_exists(folder) {
        return ImageWriteError::Unavailable;
    }
    match error.kind() {
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
            ImageWriteError::Denied
        }
        io::ErrorKind::StorageFull => ImageWriteError::Full,
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => ImageWriteError::Unavailable,
        _ => ImageWriteError::Failed,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::ffi::OsString;
    use std::process::Command;

    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "openrecord-screenshot-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn names(dir: &Path) -> BTreeSet<OsString> {
        fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect()
    }

    fn frame(width: u32, height: u32, opaque: bool) -> Vec<u8> {
        (0..width * height)
            .flat_map(|i| {
                let byte = |k: u32| (i * k).to_le_bytes()[0];
                [
                    byte(3),
                    byte(5),
                    byte(11),
                    if opaque { 0xFF } else { byte(37) },
                ]
            })
            .collect()
    }

    fn image(width: u32, height: u32, bgra: &[u8]) -> BgraImage<'_> {
        BgraImage {
            width,
            height,
            bgra,
        }
    }

    #[test]
    fn a_screenshot_is_written_and_decodes_to_the_same_pixels() {
        let dir = temp_dir("decode");
        for opaque in [true, false] {
            let (width, height) = (37, 21);
            let bgra = frame(width, height, opaque);
            let stem = if opaque { "opaque" } else { "translucent" };
            let (path, len) = FsScreenshotWriter
                .write(&dir, stem, image(width, height, &bgra))
                .unwrap();
            assert_eq!(path, dir.join(format!("{stem}.png")));
            assert_eq!(fs::metadata(&path).unwrap().len(), len);
            assert!(len <= FsScreenshotWriter.max_len(width, height));

            // An independent decoder: the `image` crate's PNG reader.
            let decoded = image::load_from_memory_with_format(
                &fs::read(&path).unwrap(),
                image::ImageFormat::Png,
            )
            .unwrap()
            .to_rgba8();
            assert_eq!(decoded.dimensions(), (width, height));
            let expected: Vec<u8> = bgra
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[2], p[1], p[0], p[3]])
                .collect();
            assert_eq!(decoded.into_raw(), expected);
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_taken_name_is_never_replaced() {
        let dir = temp_dir("names");
        fs::write(dir.join("shot.png"), b"keep").unwrap();
        let bgra = frame(2, 2, true);
        let (second, _) = FsScreenshotWriter
            .write(&dir, "shot", image(2, 2, &bgra))
            .unwrap();
        let (third, _) = FsScreenshotWriter
            .write(&dir, "shot", image(2, 2, &bgra))
            .unwrap();
        assert_eq!(second, dir.join("shot-2.png"));
        assert_eq!(third, dir.join("shot-3.png"));
        assert_eq!(fs::read(dir.join("shot.png")).unwrap(), b"keep");

        for index in 4..=MAX_NAMES {
            fs::write(dir.join(format!("shot-{index}.png")), b"").unwrap();
        }
        let before = names(&dir);
        assert_eq!(
            FsScreenshotWriter.write(&dir, "shot", image(2, 2, &bgra)),
            Err(ImageWriteError::NamesTaken)
        );
        assert_eq!(names(&dir), before);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_bad_frame_or_stem_writes_nothing() {
        let dir = temp_dir("invalid");
        let bgra = frame(2, 2, true);
        for (stem, width) in [("ok", 3), ("", 2), ("a/b", 2), ("a\\b", 2)] {
            assert_eq!(
                FsScreenshotWriter.write(&dir, stem, image(width, 2, &bgra)),
                Err(ImageWriteError::InvalidImage)
            );
        }
        assert_eq!(names(&dir).len(), 0);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_missing_folder_is_unavailable() {
        let dir = temp_dir("missing");
        let gone = dir.join("not-here");
        let bgra = frame(1, 1, true);
        assert_eq!(
            FsScreenshotWriter.write(&gone, "shot", image(1, 1, &bgra)),
            Err(ImageWriteError::Unavailable)
        );
        assert_eq!(names(&dir).len(), 0);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// ffprobe reads the file as one PNG frame of the right size, when it
    /// is on the PATH.
    #[test]
    fn ffprobe_reads_the_screenshot() {
        let Ok(output) = Command::new("ffprobe").arg("-version").output() else {
            println!("SKIPPED: ffprobe is not on the PATH");
            return;
        };
        if !output.status.success() {
            println!("SKIPPED: ffprobe did not run");
            return;
        }
        let dir = temp_dir("ffprobe");
        let bgra = frame(64, 48, true);
        let (path, _) = FsScreenshotWriter
            .write(&dir, "probe", image(64, 48, &bgra))
            .unwrap();
        let output = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=codec_name,width,height,pix_fmt",
                "-of",
                "csv=p=0",
            ])
            .arg(&path)
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            "png,64,48,rgb24"
        );
        fs::remove_dir_all(&dir).unwrap();
    }
}
