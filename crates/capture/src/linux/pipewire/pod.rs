//! The few PipeWire parameters a video stream negotiates, in the binary
//! form the library takes them (SPA PODs): a size, a type, the content,
//! padded to eight bytes. The library's own builder is header-only C.

// `spa/utils/type.h` and the headers it leads to.
const ID: u32 = 3;
const INT: u32 = 4;
const RECTANGLE: u32 = 10;
const FRACTION: u32 = 11;
const OBJECT: u32 = 15;
const CHOICE: u32 = 19;

const CHOICE_RANGE: u32 = 1;
const CHOICE_ENUM: u32 = 3;
const CHOICE_FLAGS: u32 = 4;

const OBJECT_FORMAT: u32 = 0x4_0003;
const OBJECT_BUFFERS: u32 = 0x4_0004;
const OBJECT_META: u32 = 0x4_0005;

const PARAM_ENUM_FORMAT: u32 = 3;
/// `SPA_PARAM_Format`: the format both sides agreed on.
pub(super) const PARAM_FORMAT: u32 = 4;
const PARAM_BUFFERS: u32 = 5;
const PARAM_META: u32 = 6;

const FORMAT_MEDIA_TYPE: u32 = 1;
const FORMAT_MEDIA_SUBTYPE: u32 = 2;
const FORMAT_VIDEO_FORMAT: u32 = 0x2_0001;
const FORMAT_VIDEO_SIZE: u32 = 0x2_0003;
const FORMAT_VIDEO_RATE: u32 = 0x2_0004;
const MEDIA_TYPE_VIDEO: u32 = 2;
const MEDIA_SUBTYPE_RAW: u32 = 1;

pub(super) const RGBX: u32 = 7;
pub(super) const BGRX: u32 = 8;
pub(super) const RGBA: u32 = 11;
pub(super) const BGRA: u32 = 12;

/// `SPA_DATA_MemPtr` and `SPA_DATA_MemFd`, as flags: memory this process
/// can read, and no graphics buffers.
const READABLE_MEMORY: u32 = 1 << 1 | 1 << 2;

/// The largest picture taken, as elsewhere in this crate.
const MAX_SIDE: u32 = crate::MAX_SIDE;

/// One value, by its type, its size in bytes and its words.
type Value<'a> = (u32, &'a [u32]);

/// A property holding one value.
fn property(out: &mut Vec<u32>, key: u32, (kind, words): Value<'_>) {
    out.extend([key, 0, bytes(words), kind]);
    out.extend(words);
    pad(out);
}

/// A property holding a choice: its default, then the alternatives.
fn choice(out: &mut Vec<u32>, key: u32, choice: u32, kind: u32, values: &[&[u32]]) {
    let words = values.concat();
    let each = values.first().map_or(0, |value| bytes(value));
    out.extend([key, 0, bytes(&words) + 16, CHOICE, choice, 0, each, kind]);
    out.extend(words);
    pad(out);
}

fn bytes(words: &[u32]) -> u32 {
    u32::try_from(words.len() * 4).unwrap_or(u32::MAX)
}

fn pad(out: &mut Vec<u32>) {
    if !out.len().is_multiple_of(2) {
        out.push(0);
    }
}

/// An object of `kind` and `id` with `properties`, eight-byte aligned.
fn object(kind: u32, id: u32, properties: &[u32]) -> Vec<u64> {
    let mut words = vec![bytes(properties) + 8, OBJECT, kind, id];
    words.extend(properties);
    words
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&[first, second]| {
            let mut word = [0; 8];
            word[..4].copy_from_slice(&first.to_ne_bytes());
            word[4..].copy_from_slice(&second.to_ne_bytes());
            u64::from_ne_bytes(word)
        })
        .collect()
}

/// The formats this side takes: four orders of 32-bit pixels, any size,
/// any rate.
pub(super) fn formats() -> Vec<u64> {
    let mut out = Vec::new();
    property(&mut out, FORMAT_MEDIA_TYPE, (ID, &[MEDIA_TYPE_VIDEO]));
    property(&mut out, FORMAT_MEDIA_SUBTYPE, (ID, &[MEDIA_SUBTYPE_RAW]));
    choice(
        &mut out,
        FORMAT_VIDEO_FORMAT,
        CHOICE_ENUM,
        ID,
        &[&[BGRX], &[BGRX], &[BGRA], &[RGBX], &[RGBA]],
    );
    choice(
        &mut out,
        FORMAT_VIDEO_SIZE,
        CHOICE_RANGE,
        RECTANGLE,
        &[&[1920, 1080], &[1, 1], &[MAX_SIDE, MAX_SIDE]],
    );
    choice(
        &mut out,
        FORMAT_VIDEO_RATE,
        CHOICE_RANGE,
        FRACTION,
        &[&[60, 1], &[0, 1], &[1000, 1]],
    );
    object(OBJECT_FORMAT, PARAM_ENUM_FORMAT, &out)
}

/// The buffers asked for: one is kept while the others are filled.
pub(super) fn buffers() -> Vec<u64> {
    const COUNT: u32 = 1;
    const BLOCKS: u32 = 2;
    const DATA_TYPE: u32 = 6;
    let mut out = Vec::new();
    choice(&mut out, COUNT, CHOICE_RANGE, INT, &[&[4], &[3], &[16]]);
    property(&mut out, BLOCKS, (INT, &[1]));
    choice(
        &mut out,
        DATA_TYPE,
        CHOICE_FLAGS,
        INT,
        &[&[READABLE_MEMORY]],
    );
    object(OBJECT_BUFFERS, PARAM_BUFFERS, &out)
}

/// Room for the notes `kind` in each buffer, `size` bytes, or between the
/// last two.
pub(super) fn meta(kind: u32, (size, least, most): (u32, u32, u32)) -> Vec<u64> {
    const TYPE: u32 = 1;
    const SIZE: u32 = 2;
    let mut out = Vec::new();
    property(&mut out, TYPE, (ID, &[kind]));
    if least == most {
        property(&mut out, SIZE, (INT, &[size]));
    } else {
        choice(
            &mut out,
            SIZE,
            CHOICE_RANGE,
            INT,
            &[&[size], &[least], &[most]],
        );
    }
    object(OBJECT_META, PARAM_META, &out)
}

/// The pixel format and the size a format names, or `None` when `pod` is
/// not one of a picture.
pub(super) fn parse_format(pod: &[u32]) -> Option<(u32, (u32, u32))> {
    let [_, OBJECT, OBJECT_FORMAT, _, properties @ ..] = pod else {
        return None;
    };
    let (mut format, mut size) = (None, None);
    let mut rest = properties;
    while let [key, _, length, kind, tail @ ..] = rest {
        let words = (*length as usize).div_ceil(4);
        let mut value = tail.get(..words)?;
        let mut kind = *kind;
        // Settled values may still come wrapped: the first is the one.
        if kind == CHOICE {
            let [_, _, _, inner, first @ ..] = value else {
                return None;
            };
            (kind, value) = (*inner, first);
        }
        match (*key, kind, value) {
            (FORMAT_VIDEO_FORMAT, ID, [id, ..]) => format = Some(*id),
            (FORMAT_VIDEO_SIZE, RECTANGLE, [width, height, ..]) => size = Some((*width, *height)),
            _ => {}
        }
        rest = tail.get(words.next_multiple_of(2)..).unwrap_or_default();
    }
    Some((format?, size?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(pod: &[u64]) -> Vec<u32> {
        let halves = pod.iter().flat_map(|word| {
            let bytes = word.to_ne_bytes();
            let (halves, _) = bytes.as_chunks::<4>();
            [u32::from_ne_bytes(halves[0]), u32::from_ne_bytes(halves[1])]
        });
        halves.collect()
    }

    // The expected words were printed by a C program that built the same
    // parameters with PipeWire 0.3.65's headers.

    #[test]
    fn formats_are_those_the_c_builder_makes() {
        #[rustfmt::skip]
        let expected = [
            0xe0, 0xf, 0x40003, 0x3,
            0x1, 0, 0x4, 0x3, 0x2, 0,
            0x2, 0, 0x4, 0x3, 0x1, 0,
            0x20001, 0, 0x24, 0x13, 0x3, 0, 0x4, 0x3, 0x8, 0x8, 0xc, 0x7, 0xb, 0,
            0x20003, 0, 0x28, 0x13, 0x1, 0, 0x8, 0xa, 0x780, 0x438, 0x1, 0x1, 0x4000, 0x4000,
            0x20004, 0, 0x28, 0x13, 0x1, 0, 0x8, 0xb, 0x3c, 0x1, 0, 0x1, 0x3e8, 0x1,
        ];
        let mut built = words(&formats());
        // The largest side is this crate's own.
        assert_eq!(built[42..44], [MAX_SIDE; 2]);
        built[42..44].fill(0x4000);
        assert_eq!(built, expected);
    }

    #[test]
    fn buffers_and_notes_are_those_the_c_builder_makes() {
        assert_eq!(
            words(&buffers()),
            [
                0x78, 0xf, 0x40004, 0x5, 0x1, 0, 0x1c, 0x13, 0x1, 0, 0x4, 0x4, 0x4, 0x3, 0x10, 0,
                0x2, 0, 0x4, 0x4, 0x1, 0, 0x6, 0, 0x14, 0x13, 0x4, 0, 0x4, 0x4, 0x6, 0
            ]
        );
        assert_eq!(
            words(&meta(5, (0x4030, 0x34, 0x40030))),
            [
                0x50, 0xf, 0x40005, 0x6, 0x1, 0, 0x4, 0x3, 0x5, 0, 0x2, 0, 0x1c, 0x13, 0x1, 0, 0x4,
                0x4, 0x4030, 0x34, 0x40030, 0
            ]
        );
    }

    #[test]
    fn a_settled_format_is_read() {
        let mut properties = Vec::new();
        property(&mut properties, FORMAT_VIDEO_FORMAT, (ID, &[RGBA]));
        property(&mut properties, FORMAT_VIDEO_SIZE, (RECTANGLE, &[640, 480]));
        let pod = words(&object(OBJECT_FORMAT, PARAM_FORMAT, &properties));
        assert_eq!(parse_format(&pod), Some((RGBA, (640, 480))));
        // Not settled yet: the preferred ones.
        assert_eq!(parse_format(&words(&formats())), Some((BGRX, (1920, 1080))));
    }

    #[test]
    fn what_is_no_format_is_refused() {
        assert_eq!(parse_format(&words(&buffers())), None);
        assert_eq!(parse_format(&[]), None);
        let whole = words(&formats());
        for length in 0..38 {
            assert_eq!(parse_format(&whole[..length]), None, "{length}");
        }
    }
}
