//! The GUIDs that name codecs, profiles and presets, with the memory layout
//! of the C structure on every system.

use std::fmt;

/// `GUID`: 16 bytes, aligned to 4.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Guid {
    /// `Data1`.
    pub data1: u32,
    /// `Data2`.
    pub data2: u16,
    /// `Data3`.
    pub data3: u16,
    /// `Data4`.
    pub data4: [u8; 8],
}

impl Guid {
    /// The GUID whose digits, read from left to right, are `value`.
    #[must_use]
    #[allow(clippy::cast_possible_truncation)] // Each cast takes its digits.
    pub const fn from_u128(value: u128) -> Self {
        Self {
            data1: (value >> 96) as u32,
            data2: (value >> 80) as u16,
            data3: (value >> 64) as u16,
            data4: (value as u64).to_be_bytes(),
        }
    }
}

impl fmt::Debug for Guid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, rest @ ..] = self.data4;
        write!(
            f,
            "{:08X}-{:04X}-{:04X}-{a:02X}{b:02X}-",
            self.data1, self.data2, self.data3
        )?;
        rest.iter().try_for_each(|byte| write!(f, "{byte:02X}"))
    }
}
