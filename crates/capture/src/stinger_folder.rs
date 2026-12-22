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
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use image::{Rgba, RgbaImage};
    use openrecord_application::ports::program::ProgramPreview;
    use openrecord_application::services::program_preview::{
        PreviewConfig, PreviewPorts, ProgramPreviewService,
    };
    use openrecord_application::services::scene::SceneService;
    use openrecord_application::services::studio::stingers::{StingerLoader, StudioStingers};
    use openrecord_application::services::studio::StudioService;
    use openrecord_compositor::{CpuPreviewRenderer, FolderStingerLoader};
    use openrecord_domain::canvas::Size;
    use openrecord_domain::ids::SceneId;
    use openrecord_domain::source::SourceKind;
    use openrecord_domain::studio::{CanvasTarget, StingerSettings, StudioCanvas};
    use openrecord_media_core::{FrameRate, MediaClock, Timestamp};

    use crate::ImageFileLoader;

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

    /// Media time set by the test.
    #[derive(Debug, Default)]
    struct Clock(Mutex<i64>);

    impl Clock {
        fn set_ms(&self, ms: i64) {
            *self.0.lock().unwrap() = ms * 1_000_000;
        }
    }

    impl MediaClock for Clock {
        fn now(&self) -> Timestamp {
            Timestamp::from_nanos(*self.0.lock().unwrap())
        }
    }

    /// The middle pixel of the Program preview's newest frame, as R, G, B.
    fn middle(preview: &ProgramPreviewService) -> Option<[u8; 3]> {
        let frame = preview.latest()?;
        let at = ((frame.height / 2 * frame.width + frame.width / 2) * 4) as usize;
        let bgra = &frame.bgra[at..at + 4];
        Some([bgra[2], bgra[1], bgra[0]])
    }

    /// Wait up to two seconds for the Program to show `rgb`, give or
    /// take 2 per channel.
    fn wait_for(preview: &ProgramPreviewService, what: &str, rgb: [u8; 3]) {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let shown = middle(preview);
            let near = shown.is_some_and(|shown| {
                shown
                    .iter()
                    .zip(rgb)
                    .all(|(shown, wanted)| shown.abs_diff(wanted) <= 2)
            });
            if near {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {what}: {shown:?}"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// A scene of one colour `0xRRGGBBAA` over the whole canvas.
    fn colour_scene(scenes: &SceneService, name: &str, rgba: u32) -> SceneId {
        let scene = scenes.add_scene(Some(name)).unwrap();
        let canvas = PreviewConfig::DEFAULT.canvas;
        scenes
            .add_source(
                scene,
                SourceKind::Color {
                    rgba,
                    size: Size::new(canvas.width, canvas.height),
                },
                None,
            )
            .unwrap();
        scene
    }

    #[test]
    fn a_stinger_chosen_from_its_folder_plays_in_the_program_view() {
        // Three opaque frames: red, yellow, magenta, at 10 per second,
        // cutting at 150 ms.
        let scratch = Scratch::new("program");
        for (name, rgb) in [
            ("s_1.png", [255, 0, 0]),
            ("s_2.png", [255, 255, 0]),
            ("s_3.png", [255, 0, 255]),
        ] {
            RgbaImage::from_pixel(4, 2, Rgba([rgb[0], rgb[1], rgb[2], 255]))
                .save(scratch.0.join(name))
                .unwrap();
        }
        let scenes = Arc::new(SceneService::in_memory());
        let live = colour_scene(&scenes, "Live", 0x0000_FFFF);
        let next = colour_scene(&scenes, "Next", 0x00FF_00FF);
        scenes.set_active(live).unwrap();
        let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
        studio.enter();
        studio.set_preview(CanvasTarget::Both, next).unwrap();
        let clock = Arc::new(Clock::default());
        clock.set_ms(1_000);

        // The composition root's wiring: the Program preview over the
        // shared studio, and the stingers handed to it.
        let program = Arc::new(
            ProgramPreviewService::new(
                Arc::clone(&scenes),
                PreviewPorts {
                    capture: None,
                    capture_unavailable: String::new(),
                    images: Arc::new(ImageFileLoader::new()),
                    renderer: Arc::new(CpuPreviewRenderer::new()),
                },
                PreviewConfig {
                    frame_rate: FrameRate { num: 200, den: 1 },
                    ..PreviewConfig::DEFAULT
                },
            )
            .with_program(
                Arc::clone(&studio),
                StudioCanvas::Pc,
                Arc::clone(&clock) as Arc<dyn MediaClock>,
            ),
        );
        let stingers = StudioStingers::new(
            Arc::clone(&studio),
            Arc::new(FolderStingerLoader::new(Arc::new(
                ImageSequenceLoader::new(),
            ))),
        );
        let shown = Arc::downgrade(&program);
        stingers.connect(Arc::new(move |canvas, stinger| {
            if canvas == StudioCanvas::Pc {
                if let Some(program) = shown.upgrade() {
                    program.set_stinger(stinger);
                }
            }
        }));
        let settings =
            StingerSettings::new(&scratch.0, FrameRate { num: 10, den: 1 }, 150).unwrap();
        stingers.set(CanvasTarget::Both, &settings).unwrap();

        program.start(32, 18);
        wait_for(&program, "the Program", [0, 0, 255]);
        studio.transition(CanvasTarget::Both).unwrap();
        wait_for(&program, "the first stinger frame", [255, 0, 0]);
        clock.set_ms(1_120);
        wait_for(&program, "the second stinger frame", [255, 255, 0]);
        clock.set_ms(1_250);
        wait_for(&program, "the third stinger frame", [255, 0, 255]);
        clock.set_ms(1_350);
        wait_for(&program, "the new Program", [0, 255, 0]);
        program.stop();
    }
}
