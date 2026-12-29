//! Still images for image sources (ADR-0028).
//!
//! PNG, JPEG, BMP, GIF (first frame) and WebP files are decoded with the
//! `image` crate, already in the build through GPUI. GPUI enables more
//! formats in the same crate (EXR, DDS, TIFF and others); they are
//! refused, so no other decoder sees a user's file. Oversized files and
//! images are refused before they are decoded. A photo is turned as its
//! EXIF orientation says. Errors never repeat the path: it is the user's
//! content.

mod shared;

use std::fs;
use std::path::Path;
use std::sync::{Arc, LazyLock};

use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageError, ImageFormat, ImageReader, Limits};
use openrecord_application::ports::program::StillImageLoader;
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

/// Largest image file read.
pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
/// Largest image side, as the compositors accept.
pub const MAX_SIDE: u32 = 16_384;
/// Most pixels in one image: 100 megapixels, 400 MB once decoded.
pub const MAX_PIXELS: u64 = 100_000_000;

/// Decodes image files into RGBA8 frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageFileLoader {
    largest_file: u64,
    largest_side: u32,
    most_pixels: u64,
}

impl Default for ImageFileLoader {
    fn default() -> Self {
        Self {
            largest_file: MAX_FILE_BYTES,
            largest_side: MAX_SIDE,
            most_pixels: MAX_PIXELS,
        }
    }
}

impl ImageFileLoader {
    /// A loader with the default limits.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// This loader, reading files of up to `bytes`: Open Record's own
    /// screenshots are not compressed, and one of an 8K canvas is larger
    /// than what an image source takes.
    #[must_use]
    pub const fn with_largest_file(mut self, bytes: u64) -> Self {
        self.largest_file = bytes;
        self
    }

    /// A loader with other limits, for tests.
    #[cfg(test)]
    fn with_limits(max_file_bytes: u64, max_side: u32, max_pixels: u64) -> Self {
        Self {
            largest_file: max_file_bytes,
            largest_side: max_side,
            most_pixels: max_pixels,
        }
    }

    fn too_large(&self) -> String {
        format!(
            "The image is too large: at most {} pixels a side and {} megapixels.",
            self.largest_side,
            self.most_pixels / 1_000_000
        )
    }

    /// Read the header only and check the size against the limits.
    fn check_dimensions(&self, path: &Path) -> Result<(), String> {
        let (width, height) = reader(path)?
            .into_dimensions()
            .map_err(|error| describe(&error))?;
        let pixels = u64::from(width) * u64::from(height);
        if width > self.largest_side || height > self.largest_side || pixels > self.most_pixels {
            return Err(self.too_large());
        }
        Ok(())
    }
}

impl StillImageLoader for ImageFileLoader {
    fn load(&self, path: &Path) -> Result<VideoFrame, String> {
        let metadata =
            fs::metadata(path).map_err(|_| "The image file could not be opened.".to_owned())?;
        if !metadata.is_file() {
            return Err("Choose a file, not a folder.".into());
        }
        if metadata.len() > self.largest_file {
            return Err(format!(
                "The image file is larger than {} MiB.",
                self.largest_file / (1024 * 1024)
            ));
        }
        self.check_dimensions(path)?;
        let mut limits = Limits::default();
        limits.max_image_width = Some(self.largest_side);
        limits.max_image_height = Some(self.largest_side);
        limits.max_alloc = Some(self.most_pixels.saturating_mul(4).saturating_add(1 << 20));
        let rgba = decode(reader(path)?, limits)
            .map_err(|error| match error {
                ImageError::Limits(_) => self.too_large(),
                other => describe(&other),
            })?
            .into_rgba8();
        let (width, height) = rgba.dimensions();
        Ok(VideoFrame::Cpu {
            format: PixelFormat::Rgba8,
            width,
            height,
            stride: width * 4,
            data: Arc::from(rgba.into_raw().into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(0),
        })
    }

    fn load_shown(&self, path: &Path) -> Result<VideoFrame, String> {
        // Whatever loader the views were given.
        static SHOWN: LazyLock<shared::Shown> = LazyLock::new(shared::Shown::default);
        match shared::Key::of(path) {
            Some(key) if *self == Self::default() => SHOWN.get(key, || self.load(path)),
            _ => self.load(path),
        }
    }
}

/// Decode `reader` within `limits`, upright: a photo taken with the camera
/// turned is stored as the sensor read it, and its EXIF orientation says
/// how to turn it.
fn decode(
    mut reader: ImageReader<std::io::BufReader<fs::File>>,
    mut limits: Limits,
) -> Result<DynamicImage, ImageError> {
    reader.limits(limits.clone());
    let mut decoder = reader.into_decoder()?;
    limits.reserve(decoder.total_bytes())?;
    // A damaged EXIF block does not refuse the picture.
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok(image)
}

/// The formats image sources accept.
const FORMATS: [ImageFormat; 5] = [
    ImageFormat::Png,
    ImageFormat::Jpeg,
    ImageFormat::Bmp,
    ImageFormat::Gif,
    ImageFormat::WebP,
];

/// A reader for `path` that guesses the format from the content, if it is
/// one of [`FORMATS`].
fn reader(path: &Path) -> Result<ImageReader<std::io::BufReader<fs::File>>, String> {
    let reader = ImageReader::open(path)
        .and_then(ImageReader::with_guessed_format)
        .map_err(|_| "The image file could not be opened.".to_owned())?;
    match reader.format() {
        Some(format) if FORMATS.contains(&format) => Ok(reader),
        _ => Err(NOT_AN_IMAGE.to_owned()),
    }
}

/// What the loader says about a file in another format.
const NOT_AN_IMAGE: &str = "Choose a PNG, JPEG, BMP, GIF or WebP image.";

/// `error` in one sentence for the user.
fn describe(error: &ImageError) -> String {
    match error {
        ImageError::Unsupported(_) => NOT_AN_IMAGE.into(),
        ImageError::Limits(_) => "The image is too large.".into(),
        ImageError::IoError(_) => "The image file could not be read.".into(),
        ImageError::Decoding(_) | ImageError::Parameter(_) | ImageError::Encoding(_) => {
            "The image file is damaged or not an image.".into()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use image::{Rgba, RgbaImage};

    use super::*;

    /// A file in a fresh folder of the system's temporary directory,
    /// removed with the guard.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(test: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "openrecord-still-image-{}-{test}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn path(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn png(scratch: &Scratch, width: u32, height: u32) -> PathBuf {
        let path = scratch.path("picture.png");
        RgbaImage::from_fn(width, height, |x, y| {
            Rgba([u8::try_from(x).unwrap(), u8::try_from(y).unwrap(), 200, 128])
        })
        .save(&path)
        .unwrap();
        path
    }

    #[test]
    fn a_png_is_decoded_into_straight_rgba() {
        let scratch = Scratch::new("png");
        let path = png(&scratch, 3, 2);
        let frame = ImageFileLoader::new().load(&path).unwrap();
        let VideoFrame::Cpu {
            format,
            width,
            height,
            stride,
            data,
            ..
        } = frame
        else {
            panic!("a CPU frame");
        };
        assert_eq!(
            (format, width, height, stride),
            (PixelFormat::Rgba8, 3, 2, 12)
        );
        // Pixel (2, 1), the last one: straight alpha, unchanged.
        assert_eq!(data.len(), 3 * 2 * 4);
        assert_eq!(&data[(3 + 2) * 4..], [2, 1, 200, 128]);
    }

    /// A JPEG of 32 × 16 pixels, red on the left and blue on the right,
    /// whose EXIF block gives `orientation`.
    fn turned_jpeg(scratch: &Scratch, orientation: u8) -> PathBuf {
        let mut encoded = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_fn(32, 16, |x, _| {
            image::Rgb(if x < 16 { [255, 0, 0] } else { [0, 0, 255] })
        })
        .write_to(&mut encoded, ImageFormat::Jpeg)
        .unwrap();
        let encoded = encoded.into_inner();
        // APP1: "Exif", a big-endian TIFF header and one entry, tag 0x0112
        // (Orientation), a SHORT.
        let mut exif = b"Exif\0\0MM\0\x2A\0\0\0\x08\0\x01".to_vec();
        exif.extend_from_slice(&[0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, orientation, 0, 0]);
        exif.extend_from_slice(&[0; 4]);
        let mut file = vec![0xFF, 0xD8, 0xFF, 0xE1];
        file.extend_from_slice(&u16::try_from(exif.len() + 2).unwrap().to_be_bytes());
        file.extend_from_slice(&exif);
        file.extend_from_slice(&encoded[2..]);
        let path = scratch.path(&format!("photo-{orientation}.jpg"));
        fs::write(&path, file).unwrap();
        path
    }

    #[test]
    fn a_photo_is_turned_as_its_exif_orientation_says() {
        let scratch = Scratch::new("orientation");
        // Whether the pixel (x, y) is the red of the stored left half.
        let red = |frame: &VideoFrame, x: usize, y: usize| match frame {
            VideoFrame::Cpu { stride, data, .. } => {
                let at = y * *stride as usize + x * 4;
                data[at] > 128 && data[at + 2] < 128
            }
            VideoFrame::Gpu { .. } => panic!("a CPU frame"),
        };
        let load = |orientation| {
            ImageFileLoader::new()
                .load(&turned_jpeg(&scratch, orientation))
                .unwrap()
        };
        let upright = load(1);
        assert_eq!(upright.size(), (32, 16));
        assert!(red(&upright, 2, 8) && !red(&upright, 29, 8));
        // Turned a quarter clockwise: the stored left side is on top.
        let portrait = load(6);
        assert_eq!(portrait.size(), (16, 32));
        assert!(red(&portrait, 8, 2) && !red(&portrait, 8, 29));
        let upside_down = load(3);
        assert_eq!(upside_down.size(), (32, 16));
        assert!(!red(&upside_down, 2, 8) && red(&upside_down, 29, 8));
    }

    #[test]
    fn what_is_not_an_image_is_refused_without_naming_the_file() {
        let scratch = Scratch::new("refused");
        let text = scratch.path("notes.txt");
        fs::write(&text, b"not an image at all").unwrap();
        let loader = ImageFileLoader::new();
        for path in [text, scratch.path("missing.png"), scratch.0.clone()] {
            let error = loader.load(&path).unwrap_err();
            assert!(
                !error.contains("notes") && !error.contains("missing"),
                "{error}"
            );
            assert!(error.ends_with('.'), "{error}");
        }
        assert_eq!(
            loader.load(&scratch.0).unwrap_err(),
            "Choose a file, not a folder."
        );
    }

    #[test]
    fn two_loaders_show_one_picture_of_a_file() {
        let scratch = Scratch::new("shown");
        let path = png(&scratch, 3, 2);
        let data = |frame: Result<VideoFrame, String>| match frame.unwrap() {
            VideoFrame::Cpu { data, .. } => data,
            VideoFrame::Gpu { .. } => panic!("a CPU frame"),
        };
        let first = data(ImageFileLoader::new().load_shown(&path));
        let second = data(ImageFileLoader::new().load_shown(&path));
        assert!(Arc::ptr_eq(&first, &second));
        let alone = data(ImageFileLoader::new().load(&path));
        assert!(!Arc::ptr_eq(&first, &alone));
        assert_eq!(first, alone);
        // Written again, it is decoded again.
        png(&scratch, 5, 5);
        assert_eq!(
            data(ImageFileLoader::new().load_shown(&path)).len(),
            5 * 5 * 4
        );
        fs::remove_file(&path).unwrap();
        assert!(ImageFileLoader::new().load_shown(&path).is_err());
    }

    #[test]
    fn formats_outside_the_list_are_refused_before_decoding() {
        let scratch = Scratch::new("formats");
        // A valid 1 x 1 PPM, a format GPUI enables but image sources do not.
        let ppm = scratch.path("pixel.ppm");
        fs::write(&ppm, b"P6\n1 1\n255\n\x10\x20\x30").unwrap();
        assert_eq!(ImageFileLoader::new().load(&ppm).unwrap_err(), NOT_AN_IMAGE);
        let text = scratch.path("notes.txt");
        fs::write(&text, b"not an image").unwrap();
        assert_eq!(
            ImageFileLoader::new().load(&text).unwrap_err(),
            NOT_AN_IMAGE
        );
    }

    #[test]
    fn oversized_files_and_images_are_refused_before_decoding() {
        let scratch = Scratch::new("oversized");
        let path = png(&scratch, 8, 4);
        let small_file = ImageFileLoader::with_limits(16, MAX_SIDE, MAX_PIXELS);
        assert!(small_file.load(&path).unwrap_err().contains("larger than"));
        let narrow = ImageFileLoader::with_limits(MAX_FILE_BYTES, 4, MAX_PIXELS);
        assert!(narrow
            .load(&path)
            .unwrap_err()
            .starts_with("The image is too large"));
        let few_pixels = ImageFileLoader::with_limits(MAX_FILE_BYTES, MAX_SIDE, 31);
        assert!(few_pixels
            .load(&path)
            .unwrap_err()
            .starts_with("The image is too large"));
        assert!(ImageFileLoader::new().load(&path).is_ok());
    }
}
