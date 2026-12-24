//! A minimal PNG encoder for screenshots (`TASK.md` 8.7).
//!
//! The image is written as 8-bit RGB, or RGBA when a pixel is not fully
//! opaque, non-interlaced, every row with filter type 0, in one `IDAT`
//! chunk per 1 MiB of zlib stream. The zlib stream holds stored (not
//! compressed) deflate blocks of at most 65,535 bytes, so the encoder
//! needs no compression library: a file is about as large as the pixels.
//! A `tEXt` chunk right after the header names Open Record as the software
//! that made the picture, which is how the library knows its own (ADR-0354).
//! Chunk CRCs (ISO 3309, the polynomial of PNG section 5.5) and the zlib
//! Adler-32 are computed here.
//!
//! References: PNG (Third Edition), W3C Recommendation, sections 5 and
//! 11; RFC 1950 (zlib) section 2.2; RFC 1951 (deflate) section 3.2.4.

use std::fmt;

/// The 8-byte PNG signature.
const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
/// Largest payload of one stored deflate block.
const STORED_MAX: usize = 65_535;
/// Bytes of zlib stream per `IDAT` chunk.
const IDAT_MAX: usize = 1 << 20;
/// Largest width or height PNG allows: 2^31 - 1.
const DIMENSION_MAX: u32 = i32::MAX as u32;
/// The `tEXt` payload that names the software which made the picture: a
/// keyword PNG registers (section 11.3.3), a zero byte, the text.
const MADE_BY: &[u8] = b"Software\0Open Record";
/// Where the `tEXt` chunk starts: after the signature and `IHDR`.
pub(crate) const MARK_AT: usize = 8 + 25;
/// Bytes from the start of a file to the end of its `tEXt` chunk: all
/// [`picture_size`] and [`made_here`] look at.
pub const HEAD_LEN: usize = MARK_AT + 12 + MADE_BY.len();

/// Why an image could not be encoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PngError {
    /// A dimension is zero or above 2^31 - 1, or the bytes are not
    /// `width * height * 4`.
    InvalidImage,
}

impl fmt::Display for PngError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the image size and bytes do not agree")
    }
}

impl std::error::Error for PngError {}

/// At most how many bytes [`encode_bgra`] writes for a `width` by
/// `height` image: the RGBA case. Saturates instead of wrapping.
#[must_use]
pub fn max_png_len(width: u32, height: u32) -> u64 {
    let row = u64::from(width).saturating_mul(4).saturating_add(1);
    let raw = row.saturating_mul(u64::from(height));
    zlib_len(raw)
        .and_then(|zlib| {
            let chunks = zlib.div_ceil(IDAT_MAX as u64).max(1);
            // Signature, IHDR and tEXt, IEND (12), 12 bytes around each
            // IDAT.
            zlib.checked_add(HEAD_LEN as u64 + 12)?
                .checked_add(chunks.checked_mul(12)?)
        })
        .unwrap_or(u64::MAX)
}

/// Bytes of the zlib stream for `raw` bytes in stored blocks: the 2-byte
/// header, 5 bytes per block, the data, the 4-byte Adler-32.
fn zlib_len(raw: u64) -> Option<u64> {
    let blocks = raw.div_ceil(STORED_MAX as u64).max(1);
    raw.checked_add(blocks.checked_mul(5)?)?.checked_add(6)
}

/// Encode rows of 8-bit blue, green, red and alpha, top row first, as a
/// PNG file.
///
/// # Errors
///
/// [`PngError::InvalidImage`] when the size is not allowed or the bytes do
/// not match it.
pub fn encode_bgra(width: u32, height: u32, bgra: &[u8]) -> Result<Vec<u8>, PngError> {
    if width == 0 || height == 0 || width > DIMENSION_MAX || height > DIMENSION_MAX {
        return Err(PngError::InvalidImage);
    }
    let pixels = usize::try_from(u64::from(width) * u64::from(height))
        .map_err(|_| PngError::InvalidImage)?;
    if pixels.checked_mul(4) != Some(bgra.len()) {
        return Err(PngError::InvalidImage);
    }
    let opaque = bgra
        .as_chunks::<4>()
        .0
        .iter()
        .all(|pixel| pixel[3] == u8::MAX);
    let channels: usize = if opaque { 3 } else { 4 };
    let width = usize::try_from(width).map_err(|_| PngError::InvalidImage)?;
    let row_len = width * channels + 1;

    // Filter type 0 then the samples, row by row.
    let mut raw = Vec::with_capacity(row_len * (pixels / width));
    for row in bgra.chunks_exact(width * 4) {
        raw.push(0);
        for pixel in row.as_chunks::<4>().0 {
            raw.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
            if !opaque {
                raw.push(pixel[3]);
            }
        }
    }
    let zlib = zlib_stored(&raw);

    let mut out = Vec::with_capacity(zlib.len() + HEAD_LEN + 12 + 12 * (zlib.len() / IDAT_MAX + 1));
    out.extend_from_slice(&SIGNATURE);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&u32::try_from(width).unwrap_or(0).to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    // Bit depth 8; colour type 2 (truecolour) or 6 (with alpha);
    // compression 0, filter method 0, no interlace.
    ihdr.extend_from_slice(&[8, if opaque { 2 } else { 6 }, 0, 0, 0]);
    chunk(&mut out, *b"IHDR", &ihdr);
    chunk(&mut out, *b"tEXt", MADE_BY);
    for part in zlib.chunks(IDAT_MAX) {
        chunk(&mut out, *b"IDAT", part);
    }
    chunk(&mut out, *b"IEND", &[]);
    Ok(out)
}

/// Width and height of the picture whose file starts with `head`; `None`
/// when it is not a PNG file.
#[must_use]
pub fn picture_size(head: &[u8]) -> Option<(u32, u32)> {
    let ihdr = head
        .strip_prefix(&SIGNATURE)?
        .strip_prefix(b"\0\0\0\x0DIHDR")?;
    let side = |at: usize| Some(u32::from_be_bytes(ihdr.get(at..at + 4)?.try_into().ok()?));
    let (width, height) = (side(0)?, side(4)?);
    (width > 0 && height > 0).then_some((width, height))
}

/// Whether the PNG file that starts with `head` says Open Record made it,
/// as [`encode_bgra`] writes it.
#[must_use]
pub fn made_here(head: &[u8]) -> bool {
    head.get(MARK_AT + 4..HEAD_LEN - 4)
        .and_then(|chunk| chunk.strip_prefix(b"tEXt"))
        .is_some_and(|text| text == MADE_BY)
}

/// A zlib stream of stored deflate blocks holding `raw`.
fn zlib_stored(raw: &[u8]) -> Vec<u8> {
    let blocks = raw.len().div_ceil(STORED_MAX).max(1);
    let mut out = Vec::with_capacity(raw.len() + blocks * 5 + 6);
    // CMF: deflate, 32 KiB window. FLG: no dictionary, fastest level,
    // FCHECK so that CMF * 256 + FLG is a multiple of 31.
    out.extend_from_slice(&[0x78, 0x01]);
    let mut parts = raw.chunks(STORED_MAX).peekable();
    if parts.peek().is_none() {
        // One empty final block.
        out.extend_from_slice(&[1, 0, 0, 0xFF, 0xFF]);
    }
    while let Some(part) = parts.next() {
        let last = parts.peek().is_none();
        // BFINAL in bit 0, BTYPE 00; the rest of the byte pads to the
        // byte boundary the stored length starts at.
        out.push(u8::from(last));
        let len = u16::try_from(part.len()).unwrap_or(u16::MAX);
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(part);
    }
    out.extend_from_slice(&adler32(raw).to_be_bytes());
    out
}

/// Append a chunk: length, type, data, CRC of type and data.
fn chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) {
    out.extend_from_slice(&u32::try_from(data.len()).unwrap_or(u32::MAX).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(&kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// The CRC table of the reflected polynomial 0xEDB88320, built at
/// compile time.
const CRC_TABLE: [u32; 256] = {
    let mut table = [0_u32; 256];
    let mut n: u32 = 0;
    while n < 256 {
        let mut c = n;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 == 1 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        table[n as usize] = c;
        n += 1;
    }
    table
};

/// CRC-32 as PNG and zip compute it.
#[must_use]
pub fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(u32::MAX, |crc, &byte| {
        CRC_TABLE[((crc ^ u32::from(byte)) & 0xFF) as usize] ^ (crc >> 8)
    })
}

/// Adler-32 of RFC 1950, summed in runs short enough never to overflow.
#[must_use]
pub fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65_521;
    // The largest run whose sums stay below 2^32 (RFC 1950's NMAX).
    const RUN: usize = 5_552;
    let (mut a, mut b) = (1_u32, 0_u32);
    for run in data.chunks(RUN) {
        for &byte in run {
            a += u32::from(byte);
            b += a;
        }
        a %= MOD;
        b %= MOD;
    }
    (b << 16) | a
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A chunk read back: its type and data, its CRC checked.
    fn chunks(png: &[u8]) -> Vec<([u8; 4], Vec<u8>)> {
        assert_eq!(png[..8], SIGNATURE);
        let mut at = 8;
        let mut found = Vec::new();
        while at < png.len() {
            let len = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
            let kind: [u8; 4] = png[at + 4..at + 8].try_into().unwrap();
            let data = png[at + 8..at + 8 + len].to_vec();
            let crc = u32::from_be_bytes(png[at + 8 + len..at + 12 + len].try_into().unwrap());
            assert_eq!(crc, bitwise_crc32(&png[at + 4..at + 8 + len]));
            found.push((kind, data));
            at += 12 + len;
        }
        assert_eq!(at, png.len());
        found
    }

    /// CRC-32 bit by bit, without the table, as an independent check.
    fn bitwise_crc32(data: &[u8]) -> u32 {
        let mut crc = u32::MAX;
        for &byte in data {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            }
        }
        !crc
    }

    /// The stored blocks of a zlib stream, joined, with its checks.
    fn inflate_stored(zlib: &[u8]) -> Vec<u8> {
        assert_eq!((u16::from(zlib[0]) << 8 | u16::from(zlib[1])) % 31, 0);
        assert_eq!(zlib[0] & 0x0F, 8, "deflate");
        let mut at = 2;
        let mut out = Vec::new();
        loop {
            let header = zlib[at];
            assert_eq!(header >> 1 & 3, 0, "stored block");
            let len = u16::from_le_bytes([zlib[at + 1], zlib[at + 2]]);
            let nlen = u16::from_le_bytes([zlib[at + 3], zlib[at + 4]]);
            assert_eq!(len, !nlen);
            out.extend_from_slice(&zlib[at + 5..at + 5 + usize::from(len)]);
            at += 5 + usize::from(len);
            if header & 1 == 1 {
                break;
            }
        }
        assert_eq!(
            u32::from_be_bytes(zlib[at..at + 4].try_into().unwrap()),
            adler32(&out)
        );
        assert_eq!(at + 4, zlib.len());
        out
    }

    fn pattern(width: u32, height: u32, alpha: impl Fn(usize) -> u8) -> Vec<u8> {
        (0..(width * height) as usize)
            .flat_map(|i| {
                let byte = |k: usize| (i * k).to_le_bytes()[0];
                [byte(7), byte(13), byte(29), alpha(i)]
            })
            .collect()
    }

    #[test]
    fn known_checksums_match_their_references() {
        // The check values of the CRC-32 and Adler-32 catalogues.
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
        assert_eq!(adler32(b""), 1);
        // Long runs of 0xFF reach the modulus many times.
        let ones = vec![0xFF_u8; 100_000];
        let (mut a, mut b) = (1_u64, 0_u64);
        for &byte in &ones {
            a = (a + u64::from(byte)) % 65_521;
            b = (b + a) % 65_521;
        }
        assert_eq!(adler32(&ones), u32::try_from((b << 16) | a).unwrap());
    }

    #[test]
    fn an_opaque_image_is_rgb_and_reads_back_exactly() {
        let (width, height) = (5, 3);
        let bgra = pattern(width, height, |_| 0xFF);
        let png = encode_bgra(width, height, &bgra).unwrap();
        let found = chunks(&png);
        let kinds: Vec<_> = found.iter().map(|(kind, _)| kind).collect();
        assert_eq!(kinds, [b"IHDR", b"tEXt", b"IDAT", b"IEND"]);
        assert_eq!(found[1].1, MADE_BY);
        assert_eq!(picture_size(&png[..HEAD_LEN]), Some((width, height)));
        assert!(made_here(&png[..HEAD_LEN]));
        assert!(!made_here(&png[..HEAD_LEN - 5]));
        let ihdr = &found[0].1;
        assert_eq!(ihdr[..8], [0, 0, 0, 5, 0, 0, 0, 3]);
        assert_eq!(ihdr[8..], [8, 2, 0, 0, 0]);
        let raw = inflate_stored(&found[2].1);
        assert_eq!(raw.len(), 3 * (1 + 5 * 3));
        for (y, row) in raw.chunks(16).enumerate() {
            assert_eq!(row[0], 0);
            for (x, rgb) in row[1..].chunks(3).enumerate() {
                let i = (y * 5 + x) * 4;
                assert_eq!(rgb, [bgra[i + 2], bgra[i + 1], bgra[i]]);
            }
        }
        assert!(png.len() as u64 <= max_png_len(width, height));
    }

    #[test]
    fn one_translucent_pixel_keeps_the_alpha_channel() {
        let bgra = pattern(2, 2, |i| if i == 3 { 0x80 } else { 0xFF });
        let png = encode_bgra(2, 2, &bgra).unwrap();
        let found = chunks(&png);
        assert_eq!(found[0].1[9], 6);
        let raw = inflate_stored(&found[2].1);
        assert_eq!(raw[1..5], [bgra[2], bgra[1], bgra[0], 0xFF]);
        assert_eq!(raw[14..18], [bgra[14], bgra[13], bgra[12], 0x80]);
        assert_eq!(png.len() as u64, max_png_len(2, 2));
    }

    #[test]
    fn a_large_image_spans_many_blocks_and_chunks() {
        // 1,000 x 700 with alpha: 2,800,700 raw bytes, 43 stored blocks,
        // 3 IDAT chunks.
        let (width, height) = (1_000, 700);
        let bgra = pattern(width, height, |i| i.to_le_bytes()[0]);
        let png = encode_bgra(width, height, &bgra).unwrap();
        let found = chunks(&png);
        let idat: Vec<u8> = found
            .iter()
            .filter(|(kind, _)| kind == b"IDAT")
            .flat_map(|(_, data)| data.clone())
            .collect();
        assert_eq!(found.iter().filter(|(kind, _)| kind == b"IDAT").count(), 3);
        let raw = inflate_stored(&idat);
        assert_eq!(raw.len(), 700 * 4_001);
        assert_eq!(png.len() as u64, max_png_len(width, height));
    }

    #[test]
    fn sizes_that_do_not_match_are_refused() {
        assert_eq!(encode_bgra(0, 1, &[]), Err(PngError::InvalidImage));
        assert_eq!(encode_bgra(1, 0, &[]), Err(PngError::InvalidImage));
        assert_eq!(encode_bgra(2, 1, &[0; 4]), Err(PngError::InvalidImage));
        assert_eq!(
            encode_bgra(1u32 << 31, 1, &[0; 4]),
            Err(PngError::InvalidImage)
        );
        assert_eq!(max_png_len(u32::MAX, u32::MAX), u64::MAX);
    }
}
