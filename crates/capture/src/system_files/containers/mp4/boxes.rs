//! The boxes of an MP4 or QuickTime file (ISO/IEC 14496-12 4.2).

use super::super::super::bits::Bytes;

/// The four characters a box is named by.
pub(super) type Kind = [u8; 4];

/// The boxes one after another in `bytes`, until one is cut short.
pub(super) fn inside(bytes: &[u8]) -> impl Iterator<Item = (Kind, &[u8])> {
    let mut rest = Bytes(bytes);
    std::iter::from_fn(move || {
        let all = rest.0;
        let mut header = Bytes(all);
        let short = header.u32()?;
        let kind = header.array()?;
        let size = match short {
            0 => all.len(),
            1 => usize::try_from(header.u64()?).ok()?,
            size => size as usize,
        };
        let begins = all.len() - header.0.len();
        let held = all.get(begins..size)?;
        rest.0 = &all[size..];
        Some((kind, held))
    })
}

/// The first box named `kind` in `bytes`.
pub(super) fn find(bytes: &[u8], kind: Kind) -> Option<&[u8]> {
    inside(bytes)
        .find(|(name, _)| *name == kind)
        .map(|(_, held)| held)
}

/// The box found by following the names of `path`.
pub(super) fn follow<'a>(bytes: &'a [u8], path: &[&Kind]) -> Option<&'a [u8]> {
    path.iter().try_fold(bytes, |held, name| find(held, **name))
}
