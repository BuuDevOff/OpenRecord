//! The frames of a stinger's folder for the studio's stingers (TASK.md
//! 5.7a, ADR-0194): [`ImageSequenceLoader`] as the application's
//! [`StingerFrames`], which the compositor's `FolderStingerLoader` plays.

use std::path::Path;

use openrecord_application::services::studio::stingers::StingerFrames;
use openrecord_media_core::VideoFrame;

use crate::ImageSequenceLoader;

impl StingerFrames for ImageSequenceLoader {
    fn read(&self, folder: &Path) -> Result<Vec<VideoFrame>, String> {
        self.load(folder)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::Duration;

    use image::{Rgba, RgbaImage};
    use openrecord_application::services::studio::stingers::StingerLoader;
    use openrecord_compositor::FolderStingerLoader;
    use openrecord_media_core::{FrameRate, Timestamp};

    use super::*;

    /// A folder of the temporary directory, removed when dropped.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(test: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "openrecord-stinger-folder-{}-{test}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        /// A 4 x 2 PNG whose every pixel has red `red`, half transparent.
        fn png(&self, name: &str, red: u8) {
            RgbaImage::from_pixel(4, 2, Rgba([red, 0, 0, 128]))
                .save(self.0.join(name))
                .unwrap();
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn loader() -> FolderStingerLoader {
        FolderStingerLoader::new(Arc::new(ImageSequenceLoader::new()))
    }

    fn red(frame: Option<&VideoFrame>) -> Option<u8> {
        match frame? {
            VideoFrame::Cpu { data, .. } => Some(data[0]),
            VideoFrame::Gpu { .. } => None,
        }
    }

    fn at_ms(ms: i64) -> Timestamp {
        Timestamp::from_nanos(ms * 1_000_000)
    }

    #[test]
    fn a_folder_of_pngs_plays_in_natural_order_and_cuts_at_its_cut_point() {
        let scratch = Scratch::new("plays");
        for (name, value) in [("s_10.png", 30), ("s_2.png", 20), ("s_1.png", 10)] {
            scratch.png(name, value);
        }
        let loaded = loader()
            .load(
                &scratch.0,
                FrameRate { num: 10, den: 1 },
                Duration::from_millis(150),
            )
            .unwrap();
        assert_eq!(loaded.frames, 3);
        let start = at_ms(1_000);
        let seen: Vec<_> = [0, 100, 150, 250, 300]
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
                (Some(20), true),
                (Some(30), true),
                (None, true),
            ]
        );
    }

    #[test]
    fn errors_name_no_file() {
        let scratch = Scratch::new("errors");
        let loader = loader();
        let empty = loader
            .load(&scratch.0, FrameRate::FPS_30, Duration::ZERO)
            .unwrap_err();
        assert_eq!(
            empty,
            "The stinger folder holds no PNG, JPEG, BMP, GIF or WebP frame."
        );
        scratch.png("only.png", 1);
        // One frame at 10 per second ends at 100 ms.
        let late = loader
            .load(
                &scratch.0,
                FrameRate { num: 10, den: 1 },
                Duration::from_millis(200),
            )
            .unwrap_err();
        let folder = scratch.0.to_string_lossy().into_owned();
        for error in [empty, late] {
            assert!(
                !error.contains(&folder) && !error.contains("only.png"),
                "{error}"
            );
        }
    }
}
