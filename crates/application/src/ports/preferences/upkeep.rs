//! What Settings > Recovery and Settings > Privacy keep about the files
//! Open Record writes for itself (ADR-0344): the folder of repaired
//! copies, the size of the emergency reserve, and how long its own
//! working files are kept.
//!
//! The three are saved one by one, each by the page that shows it, so two
//! pages never write over each other's choice.

use crate::ports::emergency_reserve::DEFAULT_RESERVE_BYTES;

/// Bytes in a MiB, the unit the reserve is chosen in.
const MIB: u64 = 1024 * 1024;

/// The smallest reserve, in MiB: under it, the last fragment of a
/// high-bitrate recording could not be finished in the room it frees.
pub const MIN_RESERVE_MIB: u32 = 64;
/// The largest reserve, in MiB. More would refuse recordings that have
/// plenty of room, for space no last fragment ever needs.
pub const MAX_RESERVE_MIB: u32 = 4096;

/// The reserve held while nothing else was chosen, in MiB.
#[must_use]
pub const fn default_reserve_mib() -> u32 {
    // The default is 256 MiB: far within an u32.
    #[allow(clippy::cast_possible_truncation)]
    {
        (DEFAULT_RESERVE_BYTES / MIB) as u32
    }
}

/// Whether `mib` is a size the emergency reserve may have.
#[must_use]
pub const fn is_valid_reserve_mib(mib: u32) -> bool {
    mib >= MIN_RESERVE_MIB && mib <= MAX_RESERVE_MIB
}

/// `mib` in bytes, or the default reserve when none was chosen or the
/// size is out of its limits.
#[must_use]
pub fn reserve_bytes_of(mib: Option<u32>) -> u64 {
    mib.filter(|mib| is_valid_reserve_mib(*mib))
        .map_or(DEFAULT_RESERVE_BYTES, |mib| u64::from(mib) * MIB)
}

/// The shortest time working files can be kept, in days.
pub const MIN_KEEP_DAYS: u32 = 1;
/// The longest, in days.
pub const MAX_KEEP_DAYS: u32 = 365;
/// What the page offers first, in days. Nothing is removed until the user
/// turns it on.
pub const DEFAULT_KEEP_DAYS: u32 = 30;

/// Whether working files may be kept `days` days.
#[must_use]
pub const fn is_valid_keep_days(days: u32) -> bool {
    days >= MIN_KEEP_DAYS && days <= MAX_KEEP_DAYS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reserve_keeps_sane_limits_and_falls_back_to_its_default() {
        assert_eq!(default_reserve_mib(), 256);
        assert!(is_valid_reserve_mib(default_reserve_mib()));
        assert!(is_valid_reserve_mib(MIN_RESERVE_MIB));
        assert!(is_valid_reserve_mib(MAX_RESERVE_MIB));
        assert!(!is_valid_reserve_mib(MIN_RESERVE_MIB - 1));
        assert!(!is_valid_reserve_mib(MAX_RESERVE_MIB + 1));
        assert_eq!(reserve_bytes_of(None), DEFAULT_RESERVE_BYTES);
        assert_eq!(reserve_bytes_of(Some(0)), DEFAULT_RESERVE_BYTES);
        assert_eq!(reserve_bytes_of(Some(u32::MAX)), DEFAULT_RESERVE_BYTES);
        assert_eq!(reserve_bytes_of(Some(512)), 512 * MIB);
    }

    #[test]
    fn working_files_are_kept_between_a_day_and_a_year() {
        assert!(is_valid_keep_days(DEFAULT_KEEP_DAYS));
        assert!(is_valid_keep_days(MIN_KEEP_DAYS) && is_valid_keep_days(MAX_KEEP_DAYS));
        assert!(!is_valid_keep_days(0) && !is_valid_keep_days(MAX_KEEP_DAYS + 1));
    }
}
