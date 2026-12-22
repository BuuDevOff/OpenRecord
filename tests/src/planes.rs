//! Conversions between the pixel layouts of a Y4M clip and those of the
//! GPU path, for the quality comparison on NVENC (ADR-0326).

/// BGRA of packed BT.709 limited-range 4:2:0 planes, each chroma sample
/// used for its four pixels.
#[must_use]
pub fn bgra_of_i420(planes: &[u8], width: usize, height: usize) -> Vec<u8> {
    let (half_width, half_height) = (width.div_ceil(2), height.div_ceil(2));
    let (luma, chroma) = planes.split_at(width * height);
    let (blue, red) = chroma.split_at(half_width * half_height);
    let mut out = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for x in 0..width {
            let at = y / 2 * half_width + x / 2;
            // Fixed point, 16 fractional bits.
            let l = (i32::from(luma[y * width + x]) - 16) * 76_309;
            let u = i32::from(blue[at]) - 128;
            let v = i32::from(red[at]) - 128;
            let byte =
                |value: i32| u8::try_from(((value + 32_768) >> 16).clamp(0, 255)).unwrap_or(0);
            out.extend_from_slice(&[
                byte(l + u * 138_438),
                byte(l - u * 13_975 - v * 34_925),
                byte(l + v * 117_489),
                255,
            ]);
        }
    }
    out
}

/// Packed 4:2:0 planes of an NV12 image with rows `stride` bytes apart.
#[must_use]
pub fn i420_of_nv12(data: &[u8], stride: usize, width: usize, height: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(width * height * 3 / 2);
    for row in data.chunks(stride).take(height) {
        out.extend_from_slice(&row[..width]);
    }
    for plane in 0..2 {
        for row in data.chunks(stride).skip(height).take(height / 2) {
            out.extend(row[..width].iter().skip(plane).step_by(2));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grey_and_the_primaries_come_out_as_bt709_says() {
        // Limited-range BT.709: black, white, then red, green and blue at
        // full strength (their usual 8-bit codes).
        for (y, u, v, expected) in [
            (16, 128, 128, [0, 0, 0, 255]),
            (235, 128, 128, [255, 255, 255, 255]),
            (63, 102, 240, [0, 0, 255, 255]),
            (173, 42, 26, [0, 255, 0, 255]),
            (32, 240, 118, [255, 0, 0, 255]),
        ] {
            let bgra = bgra_of_i420(&[y, y, y, y, u, v], 2, 2);
            assert_eq!(bgra.len(), 16);
            for pixel in bgra.chunks(4) {
                for (got, want) in pixel.iter().zip(expected) {
                    assert!(got.abs_diff(want) <= 2, "{y} {u} {v}: {pixel:?}");
                }
            }
        }
    }

    #[test]
    fn nv12_rows_lose_their_padding_and_split_into_planes() {
        // 4x2 with a stride of 6: two luma rows, one row of U, V pairs.
        let nv12 = [
            1, 2, 3, 4, 0, 0, //
            5, 6, 7, 8, 0, 0, //
            10, 20, 11, 21, 0, 0,
        ];
        assert_eq!(
            i420_of_nv12(&nv12, 6, 4, 2),
            [1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 20, 21]
        );
    }
}
