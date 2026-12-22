//! The boxes of an MP4 file, as the checks of several test files read them.

/// The payloads of the boxes of type `kind` directly in `boxes`.
pub fn boxes(mut boxes: &[u8], kind: [u8; 4]) -> Vec<&[u8]> {
    let mut found = Vec::new();
    while !boxes.is_empty() {
        let size = u32::from_be_bytes(boxes[..4].try_into().unwrap());
        // 1: the size follows the type, in 64 bits.
        let (header, size) = match size {
            1 => {
                let large = u64::from_be_bytes(boxes[8..16].try_into().unwrap());
                (16, usize::try_from(large).unwrap())
            }
            size => (8, usize::try_from(size).unwrap()),
        };
        if boxes[4..8] == kind {
            found.push(&boxes[header..size]);
        }
        boxes = &boxes[size..];
    }
    found
}
