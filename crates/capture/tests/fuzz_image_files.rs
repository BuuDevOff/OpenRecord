//! Malformed and randomized image files for image sources
//! (`docs/security/fuzzing.md`): the image file loader (ADR-0028) reads
//! PNG, JPEG, BMP, GIF and WebP files the user picks, which may be
//! damaged or made to harm.
//!
//! The seeds are small pictures in each format, encoded by the `image`
//! crate the loader decodes with. The cases are those files cut short
//! and mutated, with width and height fields among the bytes rewritten
//! to the values decoders must bound. Each is written to a file and
//! loaded: it must decode or be refused without a panic or a hang, and
//! the loader must hold no more than the allocation limit it gives the
//! decoder, plus a margin.

#[path = "../../../tests/fuzz/alloc.rs"]
mod alloc;
#[path = "../../../tests/fuzz/harness.rs"]
mod harness;

use std::io::Cursor;
use std::path::PathBuf;

use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use openrecord_application::ports::program::StillImageLoader;
use openrecord_capture::{ImageFileLoader, MAX_PIXELS};

#[global_allocator]
static ALLOCATOR: alloc::Counting = alloc::Counting;

/// Random files unless `OPENRECORD_FUZZ_ITERATIONS` says otherwise. A
/// mutated size can make a decoder fill a buffer of hundreds of MiB, so
/// the default run stays short.
const ITERATIONS: usize = 600;

/// The allocation limit the loader gives the decoder (4 bytes per pixel
/// of the largest picture, and 1 MiB), with 16 MiB for the loader's own
/// copies of a small picture.
#[allow(clippy::cast_possible_truncation)] // 100 million pixels fit
const CAP: usize = (MAX_PIXELS as usize) * 4 + (17 << 20);

fn picture() -> DynamicImage {
    let image = RgbaImage::from_fn(17, 11, |x, y| {
        Rgba([
            u8::try_from(x * 15).unwrap(),
            u8::try_from(y * 23).unwrap(),
            u8::try_from((x + y) * 7).unwrap(),
            if x % 3 == 0 { 128 } else { 255 },
        ])
    });
    DynamicImage::ImageRgba8(image)
}

fn encoded(format: ImageFormat) -> Vec<u8> {
    let image = match format {
        // JPEG has no alpha.
        ImageFormat::Jpeg => DynamicImage::ImageRgb8(picture().to_rgb8()),
        _ => picture(),
    };
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, format).unwrap();
    out.into_inner()
}

#[test]
fn fuzz_image_files() {
    let seeds: Vec<Vec<u8>> = [
        ImageFormat::Png,
        ImageFormat::Jpeg,
        ImageFormat::Bmp,
        ImageFormat::Gif,
        ImageFormat::WebP,
    ]
    .into_iter()
    .map(encoded)
    .collect();
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("fuzz-image-files-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("picture");
    let loader = ImageFileLoader::new();
    for seed in &seeds {
        std::fs::write(&path, seed).unwrap();
        loader.load(&path).unwrap();
    }
    harness::check("image files", seeds, ITERATIONS, move |input| {
        std::fs::write(&path, input).unwrap();
        alloc::bounded("the image file loader", CAP, || {
            let _ = loader.load(&path);
        });
    });
    let _ = std::fs::remove_dir_all(&dir);
}
