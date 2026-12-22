//! What a fetched picture must look like before anything decodes it: a
//! PNG, or a JPEG as the authors' photos often are, whose header gives
//! sides within [`MAX_PICTURE_SIDE`], in at most [`MAX_PICTURE_BYTES`]
//! bytes. Read from the bytes alone, so a hostile
//! server cannot make a decoder allocate more than a small square.

use std::fmt;

/// Most bytes read for one picture.
pub const MAX_PICTURE_BYTES: u64 = 256 * 1024;

/// Longest side of a picture, in pixels: Twitch's emotes are 28 pixels
/// at their smallest size and 112 at their largest.
pub const MAX_PICTURE_SIDE: u32 = 256;

/// The eight bytes every PNG file starts with.
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// The format of a picture's file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PictureFormat {
    /// PNG.
    Png,
    /// JPEG.
    Jpeg,
}

/// A picture that passed the checks: its file and the sides its header
/// gives.
#[derive(Clone, PartialEq, Eq)]
pub struct ChatPicture {
    format: PictureFormat,
    width: u32,
    height: u32,
    bytes: Vec<u8>,
}

impl ChatPicture {
    /// `bytes` as a picture, if they are a PNG or a JPEG within the caps.
    ///
    /// # Errors
    ///
    /// Why the bytes are not drawn.
    pub fn check(bytes: Vec<u8>) -> Result<Self, PictureProblem> {
        if bytes.len() as u64 > MAX_PICTURE_BYTES {
            return Err(PictureProblem::TooLarge);
        }
        let (format, (width, height)) = png_size(&bytes)
            .map(|size| (PictureFormat::Png, size))
            .or_else(|| jpeg_size(&bytes).map(|size| (PictureFormat::Jpeg, size)))
            .ok_or(PictureProblem::Unreadable)?;
        if width > MAX_PICTURE_SIDE || height > MAX_PICTURE_SIDE {
            return Err(PictureProblem::TooLarge);
        }
        Ok(Self {
            format,
            width,
            height,
            bytes,
        })
    }

    /// Width in pixels, from the header.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Height in pixels, from the header.
    #[must_use]
    pub fn height(&self) -> u32 {
        self.height
    }

    /// The file's format.
    #[must_use]
    pub fn format(&self) -> PictureFormat {
        self.format
    }

    /// The file.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

impl fmt::Debug for ChatPicture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "ChatPicture({}x{}, {} bytes)",
            self.width,
            self.height,
            self.bytes.len()
        )
    }
}

/// Why fetched bytes are not drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PictureProblem {
    /// Neither a PNG nor a JPEG file, or one whose header is damaged.
    Unreadable,
    /// More bytes or larger sides than the caps.
    TooLarge,
}

/// The sides a PNG file's header gives: the signature, then the `IHDR`
/// chunk of 13 bytes with the width and the height, big-endian, neither
/// zero (PNG specification, sections 5.2 and 11.2.2).
fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.get(..8)? != PNG_SIGNATURE {
        return None;
    }
    let length = u32::from_be_bytes(bytes.get(8..12)?.try_into().ok()?);
    if length != 13 || bytes.get(12..16)? != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?);
    let height = u32::from_be_bytes(bytes.get(20..24)?.try_into().ok()?);
    (width > 0 && height > 0).then_some((width, height))
}

/// The sides a JPEG file's frame header gives: after the start of image,
/// each segment is a marker and a length, up to the first start of frame,
/// which holds the height and the width, big-endian, neither zero (ITU-T
/// T.81, sections B.1.1 and B.2.2).
fn jpeg_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.get(..2)? != [0xFF, 0xD8] {
        return None;
    }
    let mut at = 2;
    loop {
        if *bytes.get(at)? != 0xFF {
            return None;
        }
        let marker = *bytes.get(at + 1)?;
        if marker == 0xFF {
            // A fill byte before the marker.
            at += 1;
            continue;
        }
        let half = |from: usize| -> Option<u32> {
            let pair = bytes.get(from..from + 2)?;
            Some(u32::from(u16::from_be_bytes(pair.try_into().ok()?)))
        };
        let length = half(at + 2)?;
        match marker {
            // The starts of frame; C4, C8 and CC are other segments.
            0xC0..=0xCF if !matches!(marker, 0xC4 | 0xC8 | 0xCC) => {
                let (height, width) = (half(at + 5)?, half(at + 7)?);
                return (width > 0 && height > 0).then_some((width, height));
            }
            // The image or its end, before any frame.
            0xD0..=0xDA => return None,
            _ => {}
        }
        if length < 2 {
            return None;
        }
        at += 2 + usize::try_from(length).ok()?;
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The header of a PNG of `width` by `height`, with no pixel data:
    /// enough for the checks, which read the header only.
    pub(crate) fn png_header(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = PNG_SIGNATURE.to_vec();
        bytes.extend_from_slice(&13u32.to_be_bytes());
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
        bytes.extend_from_slice(&[0; 4]);
        bytes
    }

    #[test]
    fn a_small_png_passes() {
        let picture = ChatPicture::check(png_header(28, 28)).expect("passes");
        assert_eq!((picture.width(), picture.height()), (28, 28));
        assert_eq!(picture.format(), PictureFormat::Png);
        assert_eq!(picture.bytes(), png_header(28, 28).as_slice());
        assert_eq!(format!("{picture:?}"), "ChatPicture(28x28, 33 bytes)");
    }

    #[test]
    fn sides_past_the_cap_are_refused() {
        for (width, height) in [(257, 1), (1, 257), (u32::MAX, u32::MAX)] {
            assert_eq!(
                ChatPicture::check(png_header(width, height)),
                Err(PictureProblem::TooLarge),
                "{width}x{height}"
            );
        }
        assert!(ChatPicture::check(png_header(256, 256)).is_ok());
    }

    #[test]
    fn too_many_bytes_are_refused_before_the_header_is_read() {
        let mut bytes = png_header(1, 1);
        bytes.resize(usize::try_from(MAX_PICTURE_BYTES).unwrap() + 1, 0);
        assert_eq!(ChatPicture::check(bytes), Err(PictureProblem::TooLarge));
    }

    /// The start of a JPEG of `width` by `height`: a comment segment, then
    /// the header of a progressive frame.
    fn jpeg_header(width: u16, height: u16) -> Vec<u8> {
        let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xFE, 0, 4, 0xFF, 0xC0, 0xFF];
        bytes.extend_from_slice(&[0xFF, 0xC2, 0, 11, 8]);
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&[1, 1, 0x11, 0]);
        bytes
    }

    #[test]
    fn a_small_jpeg_passes_and_a_large_or_damaged_one_does_not() {
        let picture = ChatPicture::check(jpeg_header(88, 44)).expect("passes");
        assert_eq!((picture.width(), picture.height()), (88, 44));
        assert_eq!(picture.format(), PictureFormat::Jpeg);
        assert_eq!(
            ChatPicture::check(jpeg_header(4000, 88)),
            Err(PictureProblem::TooLarge)
        );
        let whole = jpeg_header(88, 88);
        for end in 0..whole.len() - 4 {
            assert_eq!(
                ChatPicture::check(whole[..end].to_vec()),
                Err(PictureProblem::Unreadable),
                "cut at {end}"
            );
        }
        for hostile in [
            jpeg_header(0, 88),
            vec![0xFF, 0xD8, 0xFF, 0xDA, 0, 2],
            vec![0xFF, 0xD8, 0xFF, 0xFE, 0, 0, 0xFF, 0xFE],
            vec![0xFF, 0xD8, 0xFF, 0xFF, 0xFF],
        ] {
            assert_eq!(ChatPicture::check(hostile), Err(PictureProblem::Unreadable));
        }
    }

    #[test]
    fn what_is_not_a_picture_is_refused() {
        let gif = b"GIF89a\x01\x00\x01\x00".to_vec();
        let mut no_ihdr = png_header(1, 1);
        no_ihdr[12..16].copy_from_slice(b"IDAT");
        let mut wrong_length = png_header(1, 1);
        wrong_length[11] = 12;
        let empty_side = png_header(0, 4);
        for bytes in [
            Vec::new(),
            gif,
            no_ihdr,
            wrong_length,
            empty_side,
            png_header(1, 1)[..20].to_vec(),
        ] {
            assert_eq!(ChatPicture::check(bytes), Err(PictureProblem::Unreadable));
        }
    }

    #[test]
    fn any_bytes_are_checked_without_panic() {
        // Seeded, so a failure repeats.
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed.to_le_bytes()
        };
        for round in 0..2000 {
            let [width, height, cut, stride, flip, ..] = next();
            let mut bytes = if round % 2 == 0 {
                png_header(u32::from(width) + 1, u32::from(height) * 2 + 1)
            } else {
                Vec::new()
            };
            bytes.truncate(usize::from(cut % 40).max(24));
            for (index, byte) in bytes.iter_mut().enumerate() {
                if index % 7 == usize::from(stride % 7) {
                    *byte ^= flip;
                }
            }
            if let Ok(picture) = ChatPicture::check(bytes) {
                assert!(picture.width() <= MAX_PICTURE_SIDE);
                assert!(picture.height() <= MAX_PICTURE_SIDE);
            }
        }
    }
}
