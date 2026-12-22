//! Malformed and randomized stinger folders (`docs/security/fuzzing.md`):
//! the image sequence loader (ADR-0141) decodes every image file of the
//! folder the user picks, and the compositor's folder loader turns the
//! frames into a stinger at a frame rate and cut point (ADR-0194).
//!
//! The seeds are small pictures in each format the loader reads. In each
//! case the folder holds a good first frame, the case's bytes as the
//! second frame (with the extension of the seed's format), and a good
//! tenth frame; the case's last bytes also choose the frame rate and the
//! cut point, among them zero and huge ones. Each folder must load or be
//! refused without a panic or a hang, and:
//!
//! - frames loaded are three, of one size;
//! - a refusal never names the folder or a file of it;
//! - a stinger made from them answers every moment asked, or refuses
//!   the time base, without a panic;
//! - the loader holds at most the image decoder's limit (4 bytes for each
//!   of 100 million pixels) and 1 MiB, plus 16 MiB for the frames of a
//!   small picture.
//!
//! A folder of more frames than a stinger plays is refused before any is
//! decoded.

#[path = "../../../tests/fuzz/alloc.rs"]
mod alloc;
#[path = "../../../tests/fuzz/harness.rs"]
mod harness;

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use openrecord_application::services::studio::stingers::StingerLoader;
use openrecord_capture::{ImageSequenceLoader, MAX_PIXELS, MAX_SEQUENCE_FRAMES};
use openrecord_compositor::FolderStingerLoader;
use openrecord_media_core::{FrameRate, Timestamp};

#[global_allocator]
static ALLOCATOR: alloc::Counting = alloc::Counting;

/// Random folders unless `OPENRECORD_FUZZ_ITERATIONS` says otherwise. A
/// mutated size can make a decoder fill a buffer of hundreds of MiB, so
/// the default run stays short.
const ITERATIONS: usize = 400;

/// See the module documentation.
#[allow(clippy::cast_possible_truncation)] // 100 million pixels fit
const CAP: usize = (MAX_PIXELS as usize) * 4 + (17 << 20);

/// The formats of the seeds, with the extension each frame file takes.
const FORMATS: [(ImageFormat, &str); 5] = [
    (ImageFormat::Png, "png"),
    (ImageFormat::Jpeg, "jpg"),
    (ImageFormat::Bmp, "bmp"),
    (ImageFormat::Gif, "gif"),
    (ImageFormat::WebP, "webp"),
];

/// Frame rates and cut points a case may ask, the odd ones included.
const RATES: [FrameRate; 5] = [
    FrameRate::FPS_30,
    FrameRate::FPS_60,
    FrameRate { num: 0, den: 1 },
    FrameRate { num: 1, den: 0 },
    FrameRate {
        num: u32::MAX,
        den: 1,
    },
];
const CUTS: [Duration; 4] = [
    Duration::ZERO,
    Duration::from_millis(500),
    Duration::from_secs(3600),
    Duration::MAX,
];

fn picture() -> RgbaImage {
    RgbaImage::from_fn(6, 4, |x, y| {
        Rgba([
            u8::try_from(x * 40).unwrap(),
            u8::try_from(y * 60).unwrap(),
            90,
            if x % 2 == 0 { 128 } else { 255 },
        ])
    })
}

fn encoded(format: ImageFormat) -> Vec<u8> {
    let image = match format {
        // JPEG has no alpha.
        ImageFormat::Jpeg => DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(picture()).to_rgb8()),
        _ => DynamicImage::ImageRgba8(picture()),
    };
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, format).unwrap();
    out.into_inner()
}

/// A seed: one format byte, then the picture in that format.
fn seeds() -> Vec<Vec<u8>> {
    FORMATS
        .iter()
        .enumerate()
        .map(|(index, (format, _))| {
            let mut seed = vec![u8::try_from(index).unwrap()];
            seed.extend(encoded(*format));
            seed
        })
        .collect()
}

/// An empty folder of its own under the test's temporary folder.
fn folder(name: &str) -> PathBuf {
    let dir =
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The folder of one case, filled: a good first and tenth frame around
/// the case's frame.
fn fill(dir: &Path, input: &[u8]) {
    for entry in std::fs::read_dir(dir).unwrap() {
        std::fs::remove_file(entry.unwrap().path()).unwrap();
    }
    let good = encoded(ImageFormat::Png);
    std::fs::write(dir.join("frame_1.png"), &good).unwrap();
    std::fs::write(dir.join("frame_10.png"), &good).unwrap();
    let (format, frame) = input
        .split_first()
        .map_or((0, input), |(f, rest)| (*f, rest));
    let extension = FORMATS[usize::from(format) % FORMATS.len()].1;
    std::fs::write(dir.join(format!("frame_2.{extension}")), frame).unwrap();
}

fn check_refusal(error: &str, dir: &Path) {
    let folder = dir.to_string_lossy();
    for part in [
        folder.as_ref(),
        "frame_",
        ".png",
        ".jpg",
        ".bmp",
        ".gif",
        ".webp",
    ] {
        assert!(
            !error.contains(part),
            "a refusal names the folder or a file"
        );
    }
}

#[test]
fn fuzz_stinger_folders() {
    let dir = folder("fuzz-stinger-frames");
    let sequence = ImageSequenceLoader::new();
    let stingers = FolderStingerLoader::new(Arc::new(ImageSequenceLoader::new()));
    for seed in seeds() {
        fill(&dir, &seed);
        assert_eq!(sequence.load(&dir).unwrap().len(), 3);
    }
    let case_dir = dir.clone();
    harness::check("stinger folders", seeds(), ITERATIONS, move |input| {
        let dir = &case_dir;
        fill(dir, input);
        let last = input.last().copied().unwrap_or(0);
        let rate = RATES[usize::from(last) % RATES.len()];
        let cut = CUTS[usize::from(last / 8) % CUTS.len()];
        alloc::bounded("the stinger loaders", CAP, || {
            match sequence.load(dir) {
                Ok(frames) => {
                    assert_eq!(frames.len(), 3, "frames lost or added");
                    let size = frames[0].size();
                    assert!(frames.iter().all(|frame| frame.size() == size));
                }
                Err(error) => check_refusal(&error, dir),
            }
            match stingers.load(dir, rate, cut) {
                Ok(loaded) => {
                    assert_eq!(loaded.frames, 3);
                    let start = Timestamp::new(90, 30);
                    for now in [0, 90, 91, 120, i64::MAX / 2, i64::MAX] {
                        for base in [30, 0, 1, u32::MAX] {
                            let _ = loaded.overlay.moment(start, Timestamp::new(now, base));
                        }
                    }
                }
                Err(error) => check_refusal(&error, dir),
            }
        });
    });
    let _ = std::fs::remove_dir_all(&dir);
}

/// More files than a stinger plays are refused from their names: the
/// files are empty, so a decode of any would fail otherwise.
#[test]
fn too_many_frames_are_refused_before_any_is_decoded() {
    let dir = folder("stinger-too-many-frames");
    for index in 0..=MAX_SEQUENCE_FRAMES {
        std::fs::write(dir.join(format!("frame_{index}.png")), b"").unwrap();
    }
    let error = ImageSequenceLoader::new().load(&dir).unwrap_err();
    assert!(error.contains("at most"), "{error}");
    check_refusal(&error, &dir);
    let _ = std::fs::remove_dir_all(&dir);
}
