//! What the notice of a clip looks like and how it moves, without a window:
//! a dark rounded card over a soft shadow, the logo at its left. Pixels are
//! premultiplied blue, green, red and alpha bytes, from the top row.

use std::time::Duration;

/// The card at 96 DPI, without its shadow.
pub(super) const WIDTH: f32 = 328.0;
/// Its height with the title alone.
pub(super) const SHORT: f32 = 60.0;
/// Its height with a reason under the title.
pub(super) const TALL: f32 = 76.0;
/// The room for the shadow on each side.
pub(super) const SHADOW: f32 = 20.0;
/// The side of the logo, and its distance to the card's left edge.
pub(super) const LOGO: f32 = 36.0;
pub(super) const LOGO_LEFT: f32 = 12.0;
/// Where the text starts.
#[cfg(windows)]
pub(super) const TEXT_LEFT: f32 = 60.0;

const RADIUS: f32 = 14.0;
/// How far from its place the card comes in and goes out.
const TRAVEL: f32 = 36.0;

/// Blue, green and red: the app's graphite, its violet and its red.
const BACKGROUND: [f32; 3] = [32.0, 22.0, 24.0];
const SAVED: [f32; 3] = [255.0, 108.0, 155.0];
const FAILED: [f32; 3] = [107.0, 92.0, 242.0];

const ENTERS: Duration = Duration::from_millis(320);
const LEAVES: Duration = Duration::from_millis(220);
/// The logo grows to its size a little after the card starts.
const LOGO_WAITS: Duration = Duration::from_millis(70);
const LOGO_GROWS: Duration = Duration::from_millis(300);
/// Its size when it starts to grow.
const LOGO_FROM: f32 = 0.6;

/// A square picture, premultiplied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Picture {
    pub(super) side: usize,
    pub(super) pixels: Vec<[u8; 4]>,
}

impl Picture {
    /// This picture with `side` pixels a side, each the average of those it
    /// covers. One that is not larger stays as it is.
    #[allow(clippy::cast_possible_truncation)]
    pub(super) fn shrunk(self, side: usize) -> Self {
        if side == 0 || side >= self.side || self.pixels.len() != self.side * self.side {
            return self;
        }
        let edge = |at: usize| at * self.side / side;
        let mut pixels = Vec::with_capacity(side * side);
        for y in 0..side {
            for x in 0..side {
                let (rows, columns) = (edge(y)..edge(y + 1), edge(x)..edge(x + 1));
                let count = (rows.len() * columns.len()) as u64;
                let mut sum = [0_u64; 4];
                for row in rows {
                    for pixel in &self.pixels[row * self.side..][columns.clone()] {
                        for (total, value) in sum.iter_mut().zip(pixel) {
                            *total += u64::from(*value);
                        }
                    }
                }
                pixels.push(sum.map(|total| ((total + count / 2) / count) as u8));
            }
        }
        Self { side, pixels }
    }
}

/// How the notice stands at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Pose {
    /// Pixels at 96 DPI to the right of its place.
    pub(super) offset: f32,
    pub(super) opacity: f32,
    /// The size of the logo, 1 when whole.
    pub(super) logo: f32,
}

impl Pose {
    const STILL: Self = Self {
        offset: 0.0,
        opacity: 1.0,
        logo: 1.0,
    };
}

/// What a notice does while it shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Course {
    /// From its first picture to its last.
    pub(super) length: Duration,
    /// It takes the place of one already there: the card does not enter.
    pub(super) replaces: bool,
    /// The system asks for no animations.
    pub(super) reduced: bool,
}

impl Course {
    /// The pose `elapsed` after the start, and how long it holds: nothing
    /// while it moves. `None` once it is over.
    pub(super) fn at(self, elapsed: Duration) -> Option<(Pose, Option<Duration>)> {
        let left = self
            .length
            .checked_sub(elapsed)
            .filter(|left| !left.is_zero())?;
        if self.reduced {
            return Some((Pose::STILL, Some(left)));
        }
        if left <= LEAVES {
            let gone = 1.0 - share(left, LEAVES);
            let gone = gone * gone;
            return Some((
                Pose {
                    offset: TRAVEL * gone,
                    opacity: 1.0 - gone,
                    logo: 1.0,
                },
                None,
            ));
        }
        let logo_ends = LOGO_WAITS + LOGO_GROWS;
        if elapsed >= logo_ends.max(ENTERS) {
            return Some((Pose::STILL, Some(left.saturating_sub(LEAVES))));
        }
        let there = if self.replaces {
            1.0
        } else {
            settle(share(elapsed, ENTERS))
        };
        let grown = settle(share(elapsed.saturating_sub(LOGO_WAITS), LOGO_GROWS));
        Some((
            Pose {
                offset: TRAVEL * (1.0 - there),
                opacity: there,
                logo: LOGO_FROM + (1.0 - LOGO_FROM) * grown,
            },
            None,
        ))
    }
}

fn share(part: Duration, whole: Duration) -> f32 {
    (part.as_secs_f32() / whole.as_secs_f32()).clamp(0.0, 1.0)
}

/// Fast at first, then slowing down to its end.
fn settle(at: f32) -> f32 {
    1.0 - (1.0 - at).powi(4)
}

/// The size of the picture at `scale`, its shadow included.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub(super) fn size(tall: bool, scale: f32) -> (usize, usize) {
    let height = if tall { TALL } else { SHORT };
    let pixels = |length: f32| ((length + 2.0 * SHADOW) * scale).round() as usize;
    (pixels(WIDTH), pixels(height))
}

/// The card and its shadow at `scale`, `width` pixels wide, without the
/// logo and the text.
#[allow(clippy::cast_precision_loss)]
pub(super) fn paint_card(pixels: &mut [[u8; 4]], width: usize, scale: f32, saved: bool) {
    let height = pixels.len() / width.max(1);
    let half = (
        width as f32 / 2.0 - SHADOW * scale,
        height as f32 / 2.0 - SHADOW * scale,
    );
    let middle = (width as f32 / 2.0, height as f32 / 2.0);
    let radius = RADIUS * scale;
    let tint = if saved { SAVED } else { FAILED };
    for (y, row) in pixels.chunks_exact_mut(width).enumerate() {
        for (x, pixel) in row.iter_mut().enumerate() {
            let at = (x as f32 + 0.5 - middle.0, y as f32 + 0.5 - middle.1);
            let outside = distance(at, half, radius);
            let inside = (0.5 - outside).clamp(0.0, 1.0);
            // The shadow falls a little under the card.
            let below = distance((at.0, at.1 - 4.0 * scale), half, radius);
            let fade = (1.0 - below.max(0.0) / ((SHADOW - 4.0) * scale)).max(0.0);
            let shadow = 0.42 * fade * fade * (1.0 - inside);
            // A light border, tinted from the logo's side.
            let border = (1.0 - (outside + 0.5 * scale + 0.5).abs() / scale).clamp(0.0, 1.0);
            let near = (1.0 - (at.0 + half.0) / (half.0 * 1.6)).clamp(0.0, 1.0);
            let glow = 0.16 * near * near + border * (0.16 + 0.5 * near);
            let mut colour = [0.0; 4];
            for (channel, value) in colour.iter_mut().take(3).enumerate() {
                let lit = BACKGROUND[channel] + (tint[channel] - BACKGROUND[channel]) * glow;
                *value = lit * 0.985 * inside;
            }
            colour[3] = 255.0 * (0.985 * inside + shadow).min(1.0);
            *pixel = colour.map(byte);
        }
    }
}

/// Lay `logo`, `grown` of its whole size, over the card in `pixels`.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
pub(super) fn paint_logo(
    pixels: &mut [[u8; 4]],
    width: usize,
    scale: f32,
    logo: &Picture,
    grown: f32,
) {
    let height = pixels.len() / width.max(1);
    let side = LOGO * scale * grown;
    let left = (SHADOW + LOGO_LEFT + LOGO / 2.0) * scale - side / 2.0;
    let top = height as f32 / 2.0 - side / 2.0;
    if side < 1.0 || logo.side < 2 || logo.pixels.len() != logo.side * logo.side {
        return;
    }
    let step = logo.side as f32 / side;
    let sample = |x: f32, y: f32| {
        // Between the four nearest pixels; nothing outside.
        let (x, y) = (x - 0.5, y - 0.5);
        let mut sum = [0.0_f32; 4];
        for (column, row) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let (cx, cy) = (x.floor() + column, y.floor() + row);
            let weight = (1.0 - (x - cx).abs()) * (1.0 - (y - cy).abs());
            let last = (logo.side - 1) as f32;
            if (0.0..=last).contains(&cx) && (0.0..=last).contains(&cy) {
                let found = logo.pixels[cy as usize * logo.side + cx as usize];
                for (total, value) in sum.iter_mut().zip(found) {
                    *total += f32::from(value) * weight;
                }
            }
        }
        sum
    };
    let rows = (top.floor().max(0.0) as usize)..((top + side).ceil() as usize).min(height);
    let columns = (left.floor().max(0.0) as usize)..((left + side).ceil() as usize).min(width);
    for y in rows {
        for x in columns.clone() {
            let over = sample(
                (x as f32 + 0.5 - left) * step,
                (y as f32 + 0.5 - top) * step,
            );
            lay(&mut pixels[y * width + x], over);
        }
    }
}

/// How many times larger than it shows a text is written: the average of
/// its pixels has smooth edges and keeps the shape of the letters.
pub(super) const FINER: usize = 4;

/// Lay a text over `pixels` with its top left corner at `place`. `written`
/// is the text in white on black, [`FINER`] times larger and `across`
/// pixels wide; `colour` is blue, green and red.
#[allow(clippy::cast_precision_loss)]
pub(super) fn paint_text(
    pixels: &mut [[u8; 4]],
    width: usize,
    place: (usize, usize),
    written: &[[u8; 4]],
    across: usize,
    colour: [u8; 3],
) {
    for (y, rows) in written.chunks_exact(across.max(1) * FINER).enumerate() {
        for x in 0..across / FINER {
            let sum: u32 = rows
                .chunks_exact(across)
                .flat_map(|row| &row[x * FINER..(x + 1) * FINER])
                .map(|pixel| u32::from(pixel[1]))
                .sum();
            let share = sum as f32 / (255 * FINER * FINER) as f32;
            let at = (place.1 + y) * width + place.0 + x;
            if share > 0.0 && place.0 + x < width {
                if let Some(pixel) = pixels.get_mut(at) {
                    let [blue, green, red] = colour.map(|value| f32::from(value) * share);
                    lay(pixel, [blue, green, red, 255.0 * share]);
                }
            }
        }
    }
}

/// Lay the premultiplied `over` on `pixel`.
fn lay(pixel: &mut [u8; 4], over: [f32; 4]) {
    let through = 1.0 - over[3] / 255.0;
    for (under, over) in pixel.iter_mut().zip(over) {
        *under = byte(f32::from(*under) * through + over);
    }
}

/// How far `at` is outside a rounded rectangle of `half` its size around
/// the origin; negative inside.
fn distance(at: (f32, f32), half: (f32, f32), radius: f32) -> f32 {
    let x = at.0.abs() - half.0 + radius;
    let y = at.1.abs() - half.1 + radius;
    x.max(0.0).hypot(y.max(0.0)) + x.max(y).min(0.0) - radius
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn byte(value: f32) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    const LENGTH: Duration = Duration::from_millis(2_500);

    fn course(replaces: bool, reduced: bool) -> Course {
        Course {
            length: LENGTH,
            replaces,
            reduced,
        }
    }

    /// The poses of `course` every 5 ms.
    fn poses(course: Course) -> Vec<(Pose, Option<Duration>)> {
        (0..)
            .map_while(|step| course.at(Duration::from_millis(step * 5)))
            .collect()
    }

    #[test]
    fn it_comes_in_stands_still_and_goes_without_a_jump() {
        let poses = poses(course(false, false));
        assert_eq!(poses.len(), 500, "it ends on time");
        let first = poses[0].0;
        assert!(first.opacity < 0.01 && first.offset > 30.0);
        let last = poses[499].0;
        assert!(last.opacity < 0.1 && last.offset > 30.0);
        for pair in poses.windows(2) {
            let (one, next) = (pair[0].0, pair[1].0);
            assert!((one.opacity - next.opacity).abs() < 0.08);
            assert!((one.offset - next.offset).abs() < 2.8);
            assert!((one.logo - next.logo).abs() < 0.04);
        }
        // Still from the end of the entrance to the start of the exit, in
        // one wait: nothing is drawn meanwhile.
        let (pose, holds) = course(false, false).at(Duration::from_millis(400)).unwrap();
        assert_eq!(pose, Pose::STILL);
        assert_eq!(holds, Some(Duration::from_millis(1_880)));
    }

    #[test]
    fn one_that_replaces_another_is_there_at_once() {
        let (pose, _) = course(true, false).at(Duration::ZERO).unwrap();
        assert!((pose.opacity - 1.0).abs() < f32::EPSILON && pose.offset.abs() < f32::EPSILON);
        assert!(pose.logo < 1.0, "its logo says it is a new one");
    }

    #[test]
    fn reduced_motion_shows_one_pose_for_the_whole_time() {
        assert_eq!(
            course(false, true).at(Duration::ZERO),
            Some((Pose::STILL, Some(LENGTH)))
        );
        assert_eq!(course(false, true).at(LENGTH), None);
    }

    #[test]
    fn the_card_is_solid_inside_and_clear_at_the_corners_of_the_picture() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for tall in [false, true] {
                let (width, height) = size(tall, scale);
                let mut pixels = vec![[9; 4]; width * height];
                paint_card(&mut pixels, width, scale, true);
                assert_eq!(pixels[0], [0; 4]);
                assert_eq!(pixels[width * height - 1], [0; 4]);
                assert!(pixels[height / 2 * width + width / 2][3] > 240);
                // Premultiplied: no colour is above its alpha.
                assert!(pixels.iter().all(|[b, g, r, a]| b.max(g).max(r) <= a));
            }
        }
    }

    #[test]
    fn a_picture_shrinks_to_the_average_of_its_pixels() {
        let checks = Picture {
            side: 4,
            pixels: (0..16)
                .map(|at| [if (at + at / 4) % 2 == 0 { 200 } else { 0 }; 4])
                .collect(),
        };
        let small = checks.clone().shrunk(2);
        assert_eq!((small.side, small.pixels), (2, vec![[100; 4]; 4]));
        assert_eq!(checks.clone().shrunk(8), checks);
    }

    #[test]
    fn the_logo_and_the_text_are_laid_over_the_card() {
        let (width, height) = size(false, 1.0);
        let mut pixels = vec![[0; 4]; width * height];
        paint_card(&mut pixels, width, 1.0, true);
        let card = pixels.clone();
        let logo = Picture {
            side: 72,
            pixels: vec![[200, 100, 50, 255]; 72 * 72],
        };
        paint_logo(&mut pixels, width, 1.0, &logo, 1.0);
        let middle = height / 2 * width + 20 + 12 + 18;
        assert_eq!(pixels[middle], [200, 100, 50, 255]);
        assert_eq!(pixels[middle + 40], card[middle + 40]);
        // Two pixels of text: one covered, one not.
        let mut written = vec![[0; 4]; 2 * FINER * FINER];
        for (at, pixel) in written.iter_mut().enumerate() {
            if at % (2 * FINER) < FINER {
                *pixel = [255; 4];
            }
        }
        let place = (20 + 12 + 18 + 40, height / 2);
        paint_text(&mut pixels, width, place, &written, 2 * FINER, [1, 2, 3]);
        assert_eq!(pixels[middle + 40], [1, 2, 3, 255]);
        assert_eq!(pixels[middle + 41], card[middle + 41]);
    }
}
