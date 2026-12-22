//! The mouse pointer in desktop duplication frames (ADR-0140).
//!
//! Desktop duplication leaves the pointer out of the desktop image and
//! reports it apart: its position and visibility with each frame that
//! moved it, and its shape, through `GetFramePointerShape`, with each frame
//! that changed it. This module keeps the latest of both and draws the
//! shape into a BGRA desktop image the way the hardware cursor would:
//!
//! - **Monochrome**: a 1 bit per pixel AND mask above a 1 bit per pixel
//!   XOR mask (so the shape's reported height is twice the pointer's).
//!   Each pixel becomes `(desktop AND and) XOR xor`, applied to colour
//!   only: black (AND 0, XOR 0), white (AND 0, XOR 1), unchanged (AND 1,
//!   XOR 0) or inverted (AND 1, XOR 1).
//! - **Colour**: 32-bit BGRA with straight alpha, blended over the desktop.
//! - **Masked colour**: 32-bit BGRA whose alpha byte is a mask: 0 replaces
//!   the desktop pixel by the shape's colour, 0xFF XORs the shape's colour
//!   into it.
//!
//! The position is where the shape's top-left corner goes on the
//! duplicated display (the hot spot is already accounted for); parts of
//! the shape outside the image are clipped. Drawn pixels are opaque.

/// How a pointer shape's pixels combine with the desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ShapeKind {
    Monochrome,
    Color,
    MaskedColor,
}

impl ShapeKind {
    /// The kind of a `DXGI_OUTDUPL_POINTER_SHAPE_TYPE` value.
    pub(super) fn from_dxgi(value: u32) -> Option<Self> {
        match value {
            1 => Some(Self::Monochrome),
            2 => Some(Self::Color),
            4 => Some(Self::MaskedColor),
            _ => None,
        }
    }
}

/// One pointer shape as `GetFramePointerShape` returns it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PointerShape {
    pub kind: ShapeKind,
    /// Width of the pointer in pixels.
    pub width: u32,
    /// Height of the pointer in pixels: for a monochrome shape, half the
    /// reported height.
    pub height: u32,
    /// Bytes per row of `data`.
    pub pitch: u32,
    pub data: Vec<u8>,
}

impl PointerShape {
    /// A shape from what `GetFramePointerShape` reported: its type, width,
    /// height (both masks for a monochrome shape), pitch and buffer.
    /// `None` when the type is unknown or the buffer is too short for the
    /// size, which would otherwise be read past.
    pub(super) fn new(
        kind: u32,
        width: u32,
        height: u32,
        pitch: u32,
        data: Vec<u8>,
    ) -> Option<Self> {
        let kind = ShapeKind::from_dxgi(kind)?;
        let row_bytes = match kind {
            ShapeKind::Monochrome => width.div_ceil(8),
            ShapeKind::Color | ShapeKind::MaskedColor => width.checked_mul(4)?,
        };
        // A monochrome shape's reported height counts both masks' rows.
        let needed = if height == 0 {
            0
        } else {
            (height as usize - 1)
                .checked_mul(pitch as usize)?
                .checked_add(row_bytes as usize)?
        };
        if pitch < row_bytes || data.len() < needed {
            return None;
        }
        Some(Self {
            kind,
            width,
            height: match kind {
                ShapeKind::Monochrome => height / 2,
                ShapeKind::Color | ShapeKind::MaskedColor => height,
            },
            pitch,
            data,
        })
    }

    /// Bit `x` of 1-bit row `row`, most significant bit first.
    fn bit(&self, row: u32, x: u32) -> bool {
        let byte = self.data[(row * self.pitch + x / 8) as usize];
        byte & (0x80 >> (x % 8)) != 0
    }

    /// The BGRA bytes of pixel (`x`, `y`) of a colour shape.
    fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let at = (y * self.pitch + x * 4) as usize;
        [
            self.data[at],
            self.data[at + 1],
            self.data[at + 2],
            self.data[at + 3],
        ]
    }

    /// Draw this shape with its top-left corner at (`left`, `top`) of a
    /// BGRA `image` of `width` by `height` pixels and `stride` bytes per
    /// row.
    fn draw(&self, image: &mut [u8], width: u32, height: u32, stride: u32, left: i32, top: i32) {
        for y in 0..self.height {
            let Some(row) = offset(top, y, height) else {
                continue;
            };
            for x in 0..self.width {
                let Some(column) = offset(left, x, width) else {
                    continue;
                };
                let at = row as usize * stride as usize + column as usize * 4;
                let Some(target) = image.get_mut(at..at + 4) else {
                    continue;
                };
                self.blend(x, y, target);
            }
        }
    }

    /// Combine shape pixel (`x`, `y`) into the desktop pixel `target`.
    fn blend(&self, x: u32, y: u32, target: &mut [u8]) {
        match self.kind {
            ShapeKind::Monochrome => {
                let and = self.bit(y, x);
                let xor = self.bit(y + self.height, x);
                for channel in &mut target[..3] {
                    let kept = if and { *channel } else { 0 };
                    *channel = if xor { kept ^ 0xFF } else { kept };
                }
            }
            ShapeKind::Color => {
                let [blue, green, red, alpha] = self.pixel(x, y);
                let alpha = u32::from(alpha);
                for (channel, source) in target[..3].iter_mut().zip([blue, green, red]) {
                    let mixed =
                        (u32::from(source) * alpha + u32::from(*channel) * (255 - alpha) + 127)
                            / 255;
                    *channel = u8::try_from(mixed).unwrap_or(u8::MAX);
                }
            }
            ShapeKind::MaskedColor => {
                let [blue, green, red, mask] = self.pixel(x, y);
                for (channel, source) in target[..3].iter_mut().zip([blue, green, red]) {
                    *channel = if mask == 0 { source } else { *channel ^ source };
                }
            }
        }
        target[3] = 0xFF;
    }
}

/// `origin + step` when it falls inside `0..limit`.
fn offset(origin: i32, step: u32, limit: u32) -> Option<u32> {
    let at = i64::from(origin) + i64::from(step);
    u32::try_from(at).ok().filter(|&at| at < limit)
}

/// What one acquired frame said about the pointer.
#[derive(Debug, Default)]
pub(super) struct PointerUpdate {
    /// The new position (top-left of the shape) and whether the pointer is
    /// visible on this display, when the frame moved it.
    pub moved: Option<((i32, i32), bool)>,
    /// The new shape, when the frame changed it.
    pub shape: Option<PointerShape>,
}

/// The pointer as the latest frames described it.
#[derive(Debug, Default)]
pub(super) struct Pointer {
    position: (i32, i32),
    visible: bool,
    shape: Option<PointerShape>,
}

impl Pointer {
    /// Take in `update`; `true` when what would be drawn changed.
    pub(super) fn update(&mut self, update: PointerUpdate) -> bool {
        let was_drawn = self.drawn();
        let mut changed = false;
        if let Some((position, visible)) = update.moved {
            changed |= visible != self.visible || (visible && position != self.position);
            self.position = position;
            self.visible = visible;
        }
        if let Some(shape) = update.shape {
            changed |= self.visible && self.shape.as_ref() != Some(&shape);
            self.shape = Some(shape);
        }
        changed && (was_drawn || self.drawn())
    }

    /// Whether the pointer is drawn: visible here, with a known shape.
    fn drawn(&self) -> bool {
        self.visible && self.shape.is_some()
    }

    /// Draw the pointer into a BGRA `image`, if it is visible and its
    /// shape is known.
    pub(super) fn draw(&self, image: &mut [u8], width: u32, height: u32, stride: u32) {
        if !self.visible {
            return;
        }
        if let Some(shape) = &self.shape {
            let (left, top) = self.position;
            shape.draw(image, width, height, stride, left, top);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GREY: [u8; 4] = [0x40, 0x80, 0xC0, 0xFF];

    /// A `width` by `height` image of grey pixels with `pad` spare bytes
    /// per row.
    fn image(width: u32, height: u32, pad: u32) -> (Vec<u8>, u32) {
        let stride = width * 4 + pad;
        let mut data = vec![0xEE_u8; (stride * height) as usize];
        for y in 0..height {
            for x in 0..width {
                let at = (y * stride + x * 4) as usize;
                data[at..at + 4].copy_from_slice(&GREY);
            }
        }
        (data, stride)
    }

    fn at(data: &[u8], stride: u32, x: u32, y: u32) -> [u8; 4] {
        let at = (y * stride + x * 4) as usize;
        [data[at], data[at + 1], data[at + 2], data[at + 3]]
    }

    fn pointer(shape: PointerShape, position: (i32, i32)) -> Pointer {
        let mut pointer = Pointer::default();
        pointer.update(PointerUpdate {
            moved: Some((position, true)),
            shape: Some(shape),
        });
        pointer
    }

    /// A 4 by 1 monochrome shape covering the four mask combinations:
    /// AND 0 XOR 0 (black), AND 0 XOR 1 (white), AND 1 XOR 0 (desktop) and
    /// AND 1 XOR 1 (inverted desktop). Rows are padded to 2 bytes.
    fn monochrome() -> PointerShape {
        PointerShape::new(1, 4, 2, 2, vec![0b0011_0000, 0, 0b0101_0000, 0]).unwrap()
    }

    #[test]
    fn a_monochrome_shape_blackens_whitens_keeps_and_inverts() {
        let shape = monochrome();
        assert_eq!((shape.width, shape.height), (4, 1));
        let (mut data, stride) = image(6, 3, 8);
        pointer(shape, (1, 1)).draw(&mut data, 6, 3, stride);
        assert_eq!(at(&data, stride, 1, 1), [0, 0, 0, 0xFF]);
        assert_eq!(at(&data, stride, 2, 1), [0xFF, 0xFF, 0xFF, 0xFF]);
        assert_eq!(at(&data, stride, 3, 1), GREY);
        assert_eq!(at(&data, stride, 4, 1), [0xBF, 0x7F, 0x3F, 0xFF]);
        // Nothing else moved, row padding included.
        assert_eq!(at(&data, stride, 0, 1), GREY);
        assert_eq!(at(&data, stride, 5, 1), GREY);
        assert_eq!(at(&data, stride, 1, 0), GREY);
        assert_eq!(at(&data, stride, 1, 2), GREY);
        for row in 0..3 {
            let padding = (row * stride + 24) as usize..((row + 1) * stride) as usize;
            assert!(data[padding].iter().all(|&byte| byte == 0xEE));
        }
    }

    #[test]
    fn a_colour_shape_is_blended_with_straight_alpha() {
        // Opaque red, half-transparent white, fully transparent blue.
        let shape = PointerShape::new(
            2,
            3,
            1,
            12,
            vec![0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x80, 0xFF, 0, 0, 0],
        )
        .unwrap();
        let (mut data, stride) = image(4, 1, 0);
        pointer(shape, (0, 0)).draw(&mut data, 4, 1, stride);
        assert_eq!(at(&data, stride, 0, 0), [0, 0, 0xFF, 0xFF]);
        // 0xFF * 128/255 + desktop * 127/255, rounded.
        assert_eq!(at(&data, stride, 1, 0), [0xA0, 0xC0, 0xE0, 0xFF]);
        assert_eq!(at(&data, stride, 2, 0), GREY);
        assert_eq!(at(&data, stride, 3, 0), GREY);
    }

    #[test]
    fn a_masked_colour_shape_replaces_or_xors() {
        // Mask 0: replaced by green; mask 0xFF: XOR with white (inverts).
        let shape =
            PointerShape::new(4, 2, 1, 8, vec![0, 0xFF, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF]).unwrap();
        let (mut data, stride) = image(2, 1, 0);
        pointer(shape, (0, 0)).draw(&mut data, 2, 1, stride);
        assert_eq!(at(&data, stride, 0, 0), [0, 0xFF, 0, 0xFF]);
        assert_eq!(at(&data, stride, 1, 0), [0xBF, 0x7F, 0x3F, 0xFF]);
    }

    #[test]
    fn a_shape_past_the_edges_is_clipped() {
        // A 3 by 3 opaque black colour shape.
        let shape = PointerShape::new(2, 3, 3, 12, [0, 0, 0, 0xFF].repeat(9)).unwrap();
        for (position, inside) in [
            ((-2, -2), vec![(0, 0)]),
            ((3, 3), vec![(3, 3)]),
            ((-1, 2), vec![(0, 2), (1, 2), (0, 3), (1, 3)]),
            ((10, 0), vec![]),
            ((i32::MIN, i32::MAX), vec![]),
        ] {
            let (mut data, stride) = image(4, 4, 4);
            pointer(shape.clone(), position).draw(&mut data, 4, 4, stride);
            for y in 0..4 {
                for x in 0..4 {
                    let expected = if inside.contains(&(x, y)) {
                        [0, 0, 0, 0xFF]
                    } else {
                        GREY
                    };
                    assert_eq!(at(&data, stride, x, y), expected, "{position:?} ({x}, {y})");
                }
            }
        }
    }

    #[test]
    fn short_or_unknown_shapes_are_refused() {
        assert!(PointerShape::new(3, 1, 1, 4, vec![0; 4]).is_none());
        assert!(PointerShape::new(2, 2, 2, 8, vec![0; 15]).is_none());
        assert!(PointerShape::new(2, 2, 2, 4, vec![0; 16]).is_none());
        assert!(PointerShape::new(1, 16, 4, 2, vec![0; 7]).is_none());
        assert!(PointerShape::new(1, 16, 4, 2, vec![0; 8]).is_some());
        assert!(PointerShape::new(2, 0, 0, 0, Vec::new()).is_some());
    }

    #[test]
    fn a_hidden_pointer_or_one_without_a_shape_is_not_drawn() {
        let (mut data, stride) = image(4, 1, 0);
        let mut pointer = Pointer::default();
        assert!(!pointer.update(PointerUpdate {
            moved: Some(((0, 0), true)),
            shape: None,
        }));
        pointer.draw(&mut data, 4, 1, stride);
        assert!(pointer.update(PointerUpdate {
            moved: None,
            shape: Some(monochrome()),
        }));
        assert!(pointer.update(PointerUpdate {
            moved: Some(((0, 0), false)),
            shape: None,
        }));
        pointer.draw(&mut data, 4, 1, stride);
        assert_eq!(data, image(4, 1, 0).0);
    }

    #[test]
    fn only_a_visible_change_asks_for_a_redraw() {
        let mut pointer = pointer(monochrome(), (1, 1));
        // The same position and shape again: nothing to redraw.
        assert!(!pointer.update(PointerUpdate {
            moved: Some(((1, 1), true)),
            shape: Some(monochrome()),
        }));
        assert!(pointer.update(PointerUpdate {
            moved: Some(((2, 1), true)),
            shape: None,
        }));
        // Hidden, then moved while hidden: one redraw, for the hiding.
        assert!(pointer.update(PointerUpdate {
            moved: Some(((2, 1), false)),
            shape: None,
        }));
        assert!(!pointer.update(PointerUpdate {
            moved: Some(((5, 5), false)),
            shape: None,
        }));
        // A new shape while hidden is kept for later, without a redraw.
        let color = PointerShape::new(2, 1, 1, 4, vec![0, 0, 0, 0xFF]).unwrap();
        assert!(!pointer.update(PointerUpdate {
            moved: None,
            shape: Some(color.clone()),
        }));
        assert!(pointer.update(PointerUpdate {
            moved: Some(((0, 0), true)),
            shape: None,
        }));
        let (mut data, stride) = image(2, 1, 0);
        pointer.draw(&mut data, 2, 1, stride);
        assert_eq!(at(&data, stride, 0, 0), [0, 0, 0, 0xFF]);
        assert_eq!(at(&data, stride, 1, 0), GREY);
    }
}
