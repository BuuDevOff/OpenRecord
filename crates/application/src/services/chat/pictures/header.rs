//! What a fetched picture must look like before anything decodes it: a
//! PNG whose header gives sides within [`MAX_PICTURE_SIDE`], in at most
//! [`MAX_PICTURE_BYTES`] bytes. Read from the bytes alone, so a hostile
//! server cannot make a decoder allocate more than a small square.

use std::fmt;

/// Most bytes read for one picture.
pub const MAX_PICTURE_BYTES: u64 = 256 * 1024;

/// Longest side of a picture, in pixels: Twitch's emotes are 28 pixels
/// at their smallest size and 112 at their largest.
pub const MAX_PICTURE_SIDE: u32 = 256;

/// The eight bytes every PNG file starts with.
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// A picture that passed the checks: PNG bytes and the sides its header
/// gives.
#[derive(Clone, PartialEq, Eq)]
pub struct ChatPicture {
    width: u32,
    height: u32,
    png: Vec<u8>,
}

impl ChatPicture {
    /// `bytes` as a picture, if they are a PNG within the caps.
    ///
    /// # Errors
    ///
    /// Why the bytes are not drawn.
    pub fn check(bytes: Vec<u8>) -> Result<Self, PictureProblem> {
        if bytes.len() as u64 > MAX_PICTURE_BYTES {
            return Err(PictureProblem::TooLarge);
        }
        let (width, height) = png_size(&bytes).ok_or(PictureProblem::NotPng)?;
        if width > MAX_PICTURE_SIDE || height > MAX_PICTURE_SIDE {
            return Err(PictureProblem::TooLarge);
        }
        Ok(Self {
            width,
            height,
            png: bytes,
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

    /// The PNG file.
    #[must_use]
    pub fn png(&self) -> &[u8] {
        &self.png
    }
}

impl fmt::Debug for ChatPicture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "ChatPicture({}x{}, {} bytes)",
            self.width,
            self.height,
            self.png.len()
        )
    }
}

/// Why fetched bytes are not drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PictureProblem {
    /// Not a PNG file, or one whose header is damaged.
    NotPng,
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
        assert_eq!(picture.png(), png_header(28, 28).as_slice());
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

    #[test]
    fn what_is_not_a_png_is_refused() {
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
            assert_eq!(ChatPicture::check(bytes), Err(PictureProblem::NotPng));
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
