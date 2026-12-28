//! The pictures the browser sends: a PNG in base 64.

use base64::engine::general_purpose::STANDARD;
use base64::Engine;

use crate::browser_source::host::straighten;

/// How the colours of a picture stand against their transparency.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Alpha {
    /// As a PNG says they do.
    Straight,
    /// Already multiplied by it: what Chromium's screencast writes, as if
    /// they were not.
    Premultiplied,
}

/// Put the rows of straight BGRA of the picture `data` in `rows`; `false`
/// when it is no picture of `width` by `height`.
pub(super) fn decode(
    data: &str,
    (width, height): (u32, u32),
    alpha: Alpha,
    rows: &mut Vec<u8>,
) -> bool {
    decoded(data, (width, height), alpha, rows).is_some()
}

fn decoded(
    data: &str,
    (width, height): (u32, u32),
    alpha: Alpha,
    rows: &mut Vec<u8>,
) -> Option<()> {
    let png = STANDARD.decode(data).ok()?;
    let mut reader = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .ok()?;
    let info = reader.info();
    if (info.width, info.height) != (width, height) || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    let pixels = width as usize * height as usize;
    match info.color_type {
        png::ColorType::Rgba => {
            rows.resize(pixels * 4, 0);
            reader.next_frame(rows).ok()?;
            for pixel in rows.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
            if alpha == Alpha::Premultiplied {
                straighten(rows);
            }
        }
        png::ColorType::Rgb => {
            let mut colours = vec![0; pixels * 3];
            reader.next_frame(&mut colours).ok()?;
            rows.clear();
            rows.extend(
                colours
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .flat_map(|[red, green, blue]| [*blue, *green, *red, 255]),
            );
        }
        _ => return None,
    }
    Some(())
}

/// How a picture of nothing but half-transparent blue was written; `None`
/// for a picture of something else.
pub(super) fn alpha_of_half_blue(rows: &[u8]) -> Option<Alpha> {
    // `straighten` leaves a straight picture's blue at its most, and makes
    // it so in a premultiplied one: this one was read as it is.
    let [blue, green, red, alpha] = *rows.first_chunk::<4>()?;
    ((112..=144).contains(&alpha) && green < 8 && red < 8).then_some(if blue > 200 {
        Alpha::Straight
    } else {
        Alpha::Premultiplied
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(color: png::ColorType, width: u32, height: u32, bytes: &[u8]) -> String {
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, width, height);
        encoder.set_color(color);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(bytes).unwrap();
        writer.finish().unwrap();
        STANDARD.encode(file)
    }

    #[test]
    fn a_picture_becomes_straight_bgra() {
        let data = png(
            png::ColorType::Rgba,
            2,
            1,
            &[255, 0, 0, 255, 0, 0, 128, 128],
        );
        let mut rows = Vec::new();
        assert!(decode(&data, (2, 1), Alpha::Straight, &mut rows));
        assert_eq!(rows, [0, 0, 255, 255, 128, 0, 0, 128]);
        assert!(decode(&data, (2, 1), Alpha::Premultiplied, &mut rows));
        assert_eq!(rows, [0, 0, 255, 255, 255, 0, 0, 128]);
        let opaque = png(png::ColorType::Rgb, 2, 1, &[1, 2, 3, 4, 5, 6]);
        assert!(decode(&opaque, (2, 1), Alpha::Premultiplied, &mut rows));
        assert_eq!(rows, [3, 2, 1, 255, 6, 5, 4, 255]);
    }

    #[test]
    fn another_size_or_no_picture_is_refused() {
        let data = png(png::ColorType::Rgba, 2, 1, &[0; 8]);
        let mut rows = Vec::new();
        assert!(!decode(&data, (1, 2), Alpha::Straight, &mut rows));
        assert!(!decode(&data[..20], (2, 1), Alpha::Straight, &mut rows));
        assert!(!decode("not base 64", (2, 1), Alpha::Straight, &mut rows));
        let grey = png(png::ColorType::Grayscale, 2, 1, &[0; 2]);
        assert!(!decode(&grey, (2, 1), Alpha::Straight, &mut rows));
    }

    #[test]
    fn a_half_transparent_picture_says_how_it_is_written() {
        assert_eq!(
            alpha_of_half_blue(&[128, 0, 0, 128]),
            Some(Alpha::Premultiplied)
        );
        assert_eq!(alpha_of_half_blue(&[255, 0, 0, 128]), Some(Alpha::Straight));
        assert_eq!(alpha_of_half_blue(&[255, 255, 255, 255]), None);
        assert_eq!(alpha_of_half_blue(&[0; 4]), None);
        assert_eq!(alpha_of_half_blue(&[]), None);
    }
}
