//! How Instant Delay keeps the stream it holds back (`TASK.md` 17.10b,
//! ADR-0302, `docs/architecture/instant-delay.md` § 4.3, § 4.4 and § 11):
//! the profile, where the delayed content waits, how much memory and disk
//! it may take, how a lower delay is reached, and what a channel does when
//! its delayed content cannot be used.
//!
//! The Competitive profile fixes the storage to the disk with a few
//! blocks of memory, whatever [`DelayPolicyPreferences::storage`] says, so
//! that a game never pays for a mode chosen for another day; the choice
//! is kept for when the profile changes back.

/// The most work Instant Delay may do (spec § 11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DelayProfile {
    /// The least work: the delayed content waits on the disk with a few
    /// MiB of memory, nothing is decoded or encoded again and nothing is
    /// kept live.
    #[default]
    Competitive,
    /// The storage as chosen; sources may be kept live, behind the
    /// warning.
    Balanced,
    /// As [`Self::Balanced`], with room for effects that decode and
    /// encode again.
    Cinematic,
}

impl DelayProfile {
    /// Whether this profile allows sources kept live (ADR-0243).
    #[must_use]
    pub const fn allows_live_sources(self) -> bool {
        !matches!(self, Self::Competitive)
    }

    /// Whether this profile plays content chosen by the user, encoded
    /// before it is needed (ADR-0301).
    #[must_use]
    pub const fn allows_clips(self) -> bool {
        !matches!(self, Self::Competitive)
    }

    /// Whether this profile may decode and encode the stream again while
    /// live (ADR-0301).
    #[must_use]
    pub const fn allows_composition(self) -> bool {
        matches!(self, Self::Cinematic)
    }

    /// Whether this profile lets the user choose where the delayed
    /// content waits.
    #[must_use]
    pub const fn allows_storage_choice(self) -> bool {
        !matches!(self, Self::Competitive)
    }
}

/// Where the delayed content waits (spec § 4.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DelayStorageMode {
    /// A ring file, with a few blocks of memory: any delay.
    #[default]
    Disk,
    /// The ring file and a window of the newest content in memory, up to
    /// the memory budget.
    Hybrid,
    /// Memory only, up to the memory budget: nothing is written, for
    /// short delays.
    Memory,
}

impl DelayStorageMode {
    /// Every mode, in the order the settings list them.
    pub const ALL: [Self; 3] = [Self::Disk, Self::Hybrid, Self::Memory];
}

/// What a channel does when its delayed content cannot be used: a stored
/// packet is lost or damaged, the storage fails, the encoder restarts
/// behind the delay (spec § 8.2). Never live content, in either.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DelayFailure {
    /// Content the viewers saw already, else the pause picture, until the
    /// delayed content can go on; nothing when neither can play.
    #[default]
    Fill,
    /// Nothing more until the stream stops.
    Stop,
}

/// The smallest memory budget, in MiB.
pub const MIN_DELAY_MEMORY_MIB: u32 = 16;
/// The largest memory budget, in MiB: twenty minutes at 12 Mbit/s and
/// more.
pub const MAX_DELAY_MEMORY_MIB: u32 = 4096;
/// The largest disk budget, in GiB.
pub const MAX_DELAY_DISK_GIB: u32 = 64;

/// How the delayed content is kept; see the module documentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DelayPolicyPreferences {
    /// The most work Instant Delay may do.
    pub profile: DelayProfile,
    /// Where the delayed content waits, outside the Competitive profile
    /// ([`Self::effective_storage`]).
    pub storage: DelayStorageMode,
    /// The most memory the delayed content may take, in MiB: the size of
    /// the window of [`DelayStorageMode::Hybrid`] and the limit of
    /// [`DelayStorageMode::Memory`].
    pub memory_mib: u32,
    /// The largest ring file, in GiB; `None` leaves the free space of the
    /// drive as the only limit.
    pub disk_gib: Option<u32>,
    /// Reach a lower delay, or live, little by little rather than at once.
    pub gradual: bool,
    /// Save what a skip to a lower delay jumps over as a clip.
    pub save_skipped: bool,
    /// What a channel does when its delayed content cannot be used.
    pub failure: DelayFailure,
    /// Performance mode (ADR-0414): the file of the delay, and of clips
    /// kept on the disk, is written and read around the system cache. Off,
    /// it goes through the cache, quicker, and the cache may grow by the
    /// size of the file. It applies in every profile.
    pub performance: bool,
}

impl DelayPolicyPreferences {
    /// Competitive, on the disk, 256 MiB of memory when a mode uses it,
    /// no disk limit but the free space; a lower delay reached at once with
    /// nothing saved, content in place of what cannot be used, and
    /// performance mode on.
    pub const DEFAULT: Self = Self {
        profile: DelayProfile::Competitive,
        storage: DelayStorageMode::Disk,
        memory_mib: 256,
        disk_gib: None,
        gradual: false,
        save_skipped: false,
        failure: DelayFailure::Fill,
        performance: true,
    };

    /// Whether the budgets are within their bounds.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        (MIN_DELAY_MEMORY_MIB..=MAX_DELAY_MEMORY_MIB).contains(&self.memory_mib)
            && self
                .disk_gib
                .is_none_or(|gib| (1..=MAX_DELAY_DISK_GIB).contains(&gib))
    }

    /// Where the delayed content waits: the choice, or the disk in the
    /// Competitive profile.
    #[must_use]
    pub const fn effective_storage(&self) -> DelayStorageMode {
        if self.profile.allows_storage_choice() {
            self.storage
        } else {
            DelayStorageMode::Disk
        }
    }

    /// The memory budget, in bytes.
    #[must_use]
    pub const fn memory_bytes(&self) -> u64 {
        (self.memory_mib as u64) << 20
    }

    /// The largest ring file, in bytes.
    #[must_use]
    pub fn disk_bytes(&self) -> Option<u64> {
        self.disk_gib.map(|gib| u64::from(gib) << 30)
    }
}

impl Default for DelayPolicyPreferences {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_competitive_profile_stays_on_the_disk_whatever_was_chosen() {
        let mut policy = DelayPolicyPreferences {
            storage: DelayStorageMode::Memory,
            ..DelayPolicyPreferences::DEFAULT
        };
        assert_eq!(policy.effective_storage(), DelayStorageMode::Disk);
        assert!(!policy.profile.allows_live_sources());
        for profile in [DelayProfile::Balanced, DelayProfile::Cinematic] {
            policy.profile = profile;
            assert_eq!(policy.effective_storage(), DelayStorageMode::Memory);
            assert!(profile.allows_live_sources());
        }
    }

    #[test]
    fn budgets_are_kept_within_their_bounds() {
        let with = |memory_mib, disk_gib| DelayPolicyPreferences {
            memory_mib,
            disk_gib,
            ..DelayPolicyPreferences::DEFAULT
        };
        assert!(DelayPolicyPreferences::DEFAULT.is_valid());
        assert!(with(MIN_DELAY_MEMORY_MIB, Some(1)).is_valid());
        assert!(with(MAX_DELAY_MEMORY_MIB, Some(MAX_DELAY_DISK_GIB)).is_valid());
        assert!(!with(MIN_DELAY_MEMORY_MIB - 1, None).is_valid());
        assert!(!with(MAX_DELAY_MEMORY_MIB + 1, None).is_valid());
        assert!(!with(256, Some(0)).is_valid());
        assert!(!with(256, Some(MAX_DELAY_DISK_GIB + 1)).is_valid());
        assert_eq!(with(256, Some(2)).memory_bytes(), 256 * 1024 * 1024);
        assert_eq!(with(256, Some(2)).disk_bytes(), Some(2 << 30));
        assert_eq!(with(256, None).disk_bytes(), None);
    }
}
