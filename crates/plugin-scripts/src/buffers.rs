//! Work on every pixel of a picture, for both languages: a loop over the
//! millions of values of one is slow in a script.

/// The most bytes [`recolor`] and [`mix`] may be handed come from the
/// protocol's own limits.
const CHANNELS: usize = 4;

/// Replace each value by the one its channel's table gives it; a channel
/// without a table stays.
pub(crate) fn recolor(rgba: &mut [u8], tables: &[Option<[u8; 256]>; CHANNELS]) {
    let (pixels, _) = rgba.as_chunks_mut::<CHANNELS>();
    for (channel, table) in tables.iter().enumerate() {
        let Some(table) = table else { continue };
        for pixel in &mut *pixels {
            pixel[channel] = table[usize::from(pixel[channel])];
        }
    }
}

/// Mix red, green and blue: each new value is a row of `rows`, three
/// factors and what is added, from 0 to 255. Alpha stays.
pub(crate) fn mix(rgba: &mut [u8], rows: &[[f32; 4]; 3]) {
    let (pixels, _) = rgba.as_chunks_mut::<CHANNELS>();
    for pixel in pixels {
        let [red, green, blue, _] = pixel.map(f32::from);
        for (value, [r, g, b, add]) in pixel.iter_mut().zip(rows) {
            *value = level(f64::from(red * r + green * g + blue * b + add));
        }
    }
}

/// `value` as the nearest level of a channel, from 0 to 255.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "held to 0..=255 first; what is not a number becomes 0"
)]
pub(crate) fn level(value: f64) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}

/// A table of 256 levels out of a script's list.
pub(crate) fn table(levels: &[f64]) -> Result<[u8; 256], String> {
    let levels: Vec<u8> = levels.iter().copied().map(level).collect();
    levels
        .try_into()
        .map_err(|_| "a color table has 256 values".to_owned())
}

/// The three rows of [`mix`] out of a script's list of twelve.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a factor needs no more than an f32 holds"
)]
pub(crate) fn rows(matrix: &[f64]) -> Result<[[f32; 4]; 3], String> {
    let matrix: Vec<f32> = matrix.iter().map(|&factor| factor as f32).collect();
    let (rows, rest) = matrix.as_chunks::<4>();
    match rows.try_into() {
        Ok(rows) if rest.is_empty() => Ok(rows),
        _ => Err("a color matrix has 12 numbers: red, green, blue and an addition for each of red, green and blue".to_owned()),
    }
}
