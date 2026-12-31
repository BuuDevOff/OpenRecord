//! Who may change a folder, read from what Windows keeps for it
//! (ADR-0469).
//!
//! A program that runs with administrator rights from a folder is only as
//! safe as that folder: whoever can write in it, rename it, or rename a
//! folder above it, chooses what runs. So an installation folder is taken
//! only when administrators alone can do any of that ([`is_held`]), and a
//! folder the installer makes is given exactly the permissions of
//! [`lock`] ([`is_locked`]).

/// The system itself.
pub const SYSTEM: &str = "S-1-5-18";
/// The administrators of this computer.
pub const ADMINISTRATORS: &str = "S-1-5-32-544";
/// Windows' own installer, which owns Program Files.
pub const TRUSTED_INSTALLER: &str =
    "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";
/// Every account of this computer.
pub const USERS: &str = "S-1-5-32-545";
/// Stands for whoever makes a file, in a permission files inherit.
const CREATOR_OWNER: &str = "S-1-3-0";

/// The rights of a file or a folder, as Windows numbers them.
pub mod right {
    /// Write in a file, or add a file to a folder.
    pub const WRITE: u32 = 0x2;
    /// Add to a file, or add a folder to a folder.
    pub const APPEND: u32 = 0x4;
    /// Change the extended attributes.
    pub const WRITE_EA: u32 = 0x10;
    /// Delete or rename what a folder holds.
    pub const DELETE_CHILD: u32 = 0x40;
    /// Change the attributes.
    pub const WRITE_ATTRIBUTES: u32 = 0x100;
    /// Delete or rename it.
    pub const DELETE: u32 = 0x1_0000;
    /// Change who may do what.
    pub const WRITE_DAC: u32 = 0x4_0000;
    /// Take it.
    pub const WRITE_OWNER: u32 = 0x8_0000;
    /// Everything.
    pub const GENERIC_ALL: u32 = 0x1000_0000;
    /// Every right to write.
    pub const GENERIC_WRITE: u32 = 0x4000_0000;
    /// Read and run, as the accounts have in Program Files.
    pub const READ_AND_RUN: u32 = 0x12_00A9;
    /// Everything, written out.
    pub const FULL: u32 = 0x1F_01FF;

    /// Change who may change it.
    pub const TAKE: u32 = WRITE_DAC | WRITE_OWNER | GENERIC_ALL;
    /// Change it in any way.
    pub const CHANGE: u32 =
        WRITE | APPEND | WRITE_EA | DELETE_CHILD | WRITE_ATTRIBUTES | DELETE | GENERIC_WRITE | TAKE;
}

/// An entry gives its rights to the files of the folder.
pub const TO_FILES: u8 = 0x1;
/// An entry gives its rights to the folders of the folder.
pub const TO_FOLDERS: u8 = 0x2;
/// An entry gives nothing on the folder itself.
pub const ONLY_INHERITED: u8 = 0x8;
/// An entry came from the folder above.
pub const INHERITED: u8 = 0x10;

/// What an entry of the list does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Gives rights.
    Allows,
    /// Takes rights away.
    Denies,
    /// A kind this program does not read: conditions, objects.
    Other,
}

/// One entry of the list of who may do what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// What it does.
    pub kind: Kind,
    /// Whom it is for, as a SID.
    pub sid: String,
    /// The rights.
    pub rights: u32,
    /// How it is inherited.
    pub flags: u8,
}

/// What Windows keeps of who may change a file or a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Access {
    /// Its owner, as a SID. An owner may always change the list.
    pub owner: String,
    /// Whether the list takes nothing from the folder above.
    pub protected: bool,
    /// The list. `None` when there is none: everyone may do everything.
    pub entries: Option<Vec<Entry>>,
}

/// What is looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    /// The top of a disk: it cannot be renamed.
    Disk,
    /// A folder above the installation folder.
    Above,
    /// The installation folder, with what it gives to its files.
    Folder,
    /// A file of the installation.
    File,
}

/// Whom the installer trusts with a folder: the administrators, and for
/// the tests the account that runs them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Trusted<'a> {
    /// The owner of what the installer makes, with every right on it.
    pub owner: &'a str,
}

impl Trusted<'static> {
    /// The administrators of this computer.
    pub const ADMINISTRATORS: Self = Self {
        owner: ADMINISTRATORS,
    };
}

impl Trusted<'_> {
    fn has(&self, sid: &str) -> bool {
        [SYSTEM, ADMINISTRATORS, TRUSTED_INSTALLER, self.owner].contains(&sid)
    }
}

/// Whether only who is trusted can change `what`, or put another in its
/// place:
///
/// - its owner is trusted;
/// - nobody else may change its permissions or take it;
/// - nobody else may rename it, or rename what it holds (a disk cannot be
///   renamed, and accounts may add folders to it);
/// - for the installation folder and its files, nobody else may write
///   anything, now or in a file made later.
///
/// Entries that take rights away are not counted, and an entry of a kind
/// this program does not read refuses the folder.
#[must_use]
pub fn is_held(access: &Access, what: What, trusted: Trusted<'_>) -> bool {
    let Some(entries) = &access.entries else {
        return false;
    };
    if !trusted.has(&access.owner) {
        return false;
    }
    let refused = match what {
        What::Disk => right::DELETE_CHILD | right::TAKE,
        What::Above => right::DELETE | right::DELETE_CHILD | right::TAKE,
        What::Folder | What::File => right::CHANGE,
    };
    entries.iter().all(|entry| {
        let inherited_only = entry.flags & ONLY_INHERITED != 0;
        match entry.kind {
            Kind::Denies => true,
            Kind::Other => false,
            Kind::Allows if trusted.has(&entry.sid) => true,
            // Whoever makes a file here is trusted, or could not make it.
            Kind::Allows if entry.sid == CREATOR_OWNER && inherited_only => true,
            // What the folders above give to their other folders.
            Kind::Allows if inherited_only && what != What::Folder => true,
            Kind::Allows => entry.rights & refused == 0,
        }
    })
}

/// The permissions of a folder the installer makes, as those of Program
/// Files: the system and the owner everything, the accounts read and run,
/// for the folder and all it will hold, and nothing from the folder above.
#[must_use]
pub fn lock(trusted: Trusted<'_>) -> Access {
    let entry = |sid: &str, rights| Entry {
        kind: Kind::Allows,
        sid: sid.to_owned(),
        rights,
        flags: TO_FILES | TO_FOLDERS,
    };
    Access {
        owner: trusted.owner.to_owned(),
        protected: true,
        entries: Some(vec![
            entry(SYSTEM, right::FULL),
            entry(trusted.owner, right::FULL),
            entry(USERS, right::READ_AND_RUN),
        ]),
    }
}

/// [`lock`] in the words Windows reads permissions from (SDDL).
#[must_use]
pub fn lock_text(trusted: Trusted<'_>) -> String {
    let lock = lock(trusted);
    let entries = lock.entries.unwrap_or_default();
    entries.iter().fold(
        format!("O:{owner}G:{owner}D:PAI", owner = lock.owner),
        |text, entry| format!("{text}(A;OICI;{:#x};;;{})", entry.rights, entry.sid),
    )
}

/// Whether `access` is exactly [`lock`]: the disk kept what was asked.
#[must_use]
pub fn is_locked(access: &Access, trusted: Trusted<'_>) -> bool {
    *access == lock(trusted)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANA: &str = "S-1-5-21-1-2-3-1001";
    const AUTHENTICATED: &str = "S-1-5-11";
    const PACKAGES: &str = "S-1-15-2-1";
    const ADMINS: Trusted<'static> = Trusted::ADMINISTRATORS;
    /// Modify, as Explorer names it.
    const MODIFY: u32 = 0x13_01BF;
    const GENERIC_READ_RUN: u32 = 0xA000_0000;

    fn allows(sid: &str, rights: u32, flags: u8) -> Entry {
        Entry {
            kind: Kind::Allows,
            sid: sid.into(),
            rights,
            flags,
        }
    }

    fn access(owner: &str, entries: Vec<Entry>) -> Access {
        Access {
            owner: owner.into(),
            protected: false,
            entries: Some(entries),
        }
    }

    const ALL: u8 = TO_FILES | TO_FOLDERS;
    const BELOW: u8 = ALL | ONLY_INHERITED;

    /// `C:\` as Windows sets it up.
    fn system_disk() -> Access {
        access(
            TRUSTED_INSTALLER,
            vec![
                allows(ADMINISTRATORS, right::FULL, ALL),
                allows(SYSTEM, right::FULL, ALL),
                allows(USERS, right::READ_AND_RUN, ALL),
                allows(AUTHENTICATED, MODIFY, BELOW),
                allows(AUTHENTICATED, right::APPEND, 0),
            ],
        )
    }

    /// A second disk as Windows formats it.
    fn data_disk() -> Access {
        access(
            ADMINISTRATORS,
            vec![
                allows(ADMINISTRATORS, right::FULL, 0),
                allows(ADMINISTRATORS, right::FULL, BELOW),
                allows(SYSTEM, right::FULL, 0),
                allows(SYSTEM, right::FULL, BELOW),
                allows(AUTHENTICATED, MODIFY, 0),
                allows(AUTHENTICATED, MODIFY, BELOW),
                allows(USERS, right::READ_AND_RUN, 0),
                allows(USERS, GENERIC_READ_RUN, BELOW),
            ],
        )
    }

    /// `C:\Program Files`, and with `INHERITED` a folder made in it.
    fn program_files(flags: u8) -> Access {
        access(
            TRUSTED_INSTALLER,
            vec![
                allows(TRUSTED_INSTALLER, right::FULL, flags),
                allows(
                    TRUSTED_INSTALLER,
                    right::GENERIC_ALL,
                    flags | TO_FOLDERS | ONLY_INHERITED,
                ),
                allows(SYSTEM, MODIFY, flags),
                allows(SYSTEM, right::GENERIC_ALL, flags | BELOW),
                allows(ADMINISTRATORS, MODIFY, flags),
                allows(ADMINISTRATORS, right::GENERIC_ALL, flags | BELOW),
                allows(USERS, right::READ_AND_RUN, flags),
                allows(USERS, GENERIC_READ_RUN, flags | BELOW),
                allows(CREATOR_OWNER, right::GENERIC_ALL, flags | BELOW),
                allows(PACKAGES, right::READ_AND_RUN, flags),
                allows(PACKAGES, GENERIC_READ_RUN, flags | BELOW),
            ],
        )
    }

    #[test]
    fn the_folders_windows_sets_up_are_held_by_administrators() {
        assert!(is_held(&system_disk(), What::Disk, ADMINS));
        assert!(is_held(&data_disk(), What::Disk, ADMINS));
        assert!(is_held(&program_files(0), What::Above, ADMINS));
        // An installation of a published version, in Program Files.
        let mut installed = program_files(INHERITED);
        installed.owner = ADMINISTRATORS.into();
        assert!(is_held(&installed, What::Folder, ADMINS));
        installed.owner = SYSTEM.into();
        assert!(is_held(&installed, What::Folder, ADMINS));
    }

    #[test]
    fn a_folder_an_account_can_change_is_not() {
        // A folder a person made on a second disk: theirs, and it has what
        // the disk gives to its folders.
        let made_by_ana = access(
            ANA,
            vec![
                allows(ADMINISTRATORS, right::FULL, ALL | INHERITED),
                allows(AUTHENTICATED, MODIFY, ALL | INHERITED),
            ],
        );
        let made_by_an_administrator = Access {
            owner: ADMINISTRATORS.into(),
            ..made_by_ana.clone()
        };
        for what in [What::Disk, What::Above, What::Folder, What::File] {
            assert!(!is_held(&made_by_ana, what, ADMINS), "{what:?}: its owner");
        }
        // Accounts may rename it, and write in it.
        assert!(!is_held(&made_by_an_administrator, What::Above, ADMINS));
        assert!(!is_held(&made_by_an_administrator, What::Folder, ADMINS));
        // A disk whose folders accounts may write in is no installation folder.
        assert!(!is_held(&data_disk(), What::Above, ADMINS));
        assert!(!is_held(&data_disk(), What::Folder, ADMINS));
        assert!(!is_held(&system_disk(), What::Folder, ADMINS));
    }

    #[test]
    fn each_right_that_changes_a_folder_refuses_it() {
        let with = |rights: u32, flags: u8| {
            access(
                ADMINISTRATORS,
                vec![
                    allows(ADMINISTRATORS, right::FULL, ALL),
                    allows(USERS, right::READ_AND_RUN | rights, flags),
                ],
            )
        };
        for one in [
            right::WRITE,
            right::APPEND,
            right::WRITE_EA,
            right::DELETE_CHILD,
            right::WRITE_ATTRIBUTES,
            right::DELETE,
            right::WRITE_DAC,
            right::WRITE_OWNER,
            right::GENERIC_ALL,
            right::GENERIC_WRITE,
        ] {
            assert!(!is_held(&with(one, ALL), What::Folder, ADMINS), "{one:#x}");
            assert!(!is_held(&with(one, 0), What::File, ADMINS), "{one:#x}");
            // Also when only the files made later would get it.
            assert!(
                !is_held(&with(one, BELOW), What::Folder, ADMINS),
                "{one:#x}"
            );
        }
        assert!(is_held(&with(0, ALL), What::Folder, ADMINS));
        // Above, writing is allowed; renaming and taking are not.
        for one in [right::WRITE, right::APPEND, right::WRITE_ATTRIBUTES] {
            assert!(is_held(&with(one, 0), What::Above, ADMINS), "{one:#x}");
        }
        for one in [
            right::DELETE,
            right::DELETE_CHILD,
            right::WRITE_DAC,
            right::WRITE_OWNER,
        ] {
            assert!(!is_held(&with(one, 0), What::Above, ADMINS), "{one:#x}");
            assert!(is_held(&with(one, BELOW), What::Above, ADMINS), "{one:#x}");
        }
        assert!(is_held(&with(right::DELETE, 0), What::Disk, ADMINS));
        assert!(!is_held(&with(right::DELETE_CHILD, 0), What::Disk, ADMINS));
    }

    #[test]
    fn no_list_an_unread_entry_or_a_creator_with_rights_now_refuse_it() {
        let mut open = lock(ADMINS);
        open.entries = None;
        assert!(!is_held(&open, What::Folder, ADMINS));

        let mut odd = lock(ADMINS);
        odd.entries.as_mut().unwrap().push(Entry {
            kind: Kind::Other,
            sid: USERS.into(),
            rights: 0,
            flags: 0,
        });
        assert!(!is_held(&odd, What::Above, ADMINS));

        let mut creator = lock(ADMINS);
        let entries = creator.entries.as_mut().unwrap();
        entries.push(allows(CREATOR_OWNER, right::GENERIC_ALL, BELOW));
        assert!(is_held(&creator, What::Folder, ADMINS));
        let entries = creator.entries.as_mut().unwrap();
        entries.push(allows(CREATOR_OWNER, right::GENERIC_ALL, ALL));
        assert!(!is_held(&creator, What::Folder, ADMINS));

        // Rights taken away never open a folder.
        let mut denied = lock(ADMINS);
        denied.entries.as_mut().unwrap().push(Entry {
            kind: Kind::Denies,
            sid: USERS.into(),
            rights: right::FULL,
            flags: ALL,
        });
        assert!(is_held(&denied, What::Folder, ADMINS));
    }

    #[test]
    fn the_lock_is_held_and_nothing_else_is_the_lock() {
        let lock = lock(ADMINS);
        assert!(is_locked(&lock, ADMINS));
        for what in [What::Above, What::Folder, What::File] {
            assert!(is_held(&lock, what, ADMINS));
        }
        assert_eq!(
            lock_text(ADMINS),
            "O:S-1-5-32-544G:S-1-5-32-544D:PAI(A;OICI;0x1f01ff;;;S-1-5-18)\
             (A;OICI;0x1f01ff;;;S-1-5-32-544)(A;OICI;0x1200a9;;;S-1-5-32-545)"
        );
        let mut inherits = lock.clone();
        inherits.protected = false;
        assert!(!is_locked(&inherits, ADMINS));
        let mut more = lock.clone();
        more.entries
            .as_mut()
            .unwrap()
            .push(allows(ANA, right::READ_AND_RUN, ALL));
        assert!(!is_locked(&more, ADMINS));
        assert!(!is_locked(&lock, Trusted { owner: ANA }));
        // The tests lock with the account that runs them.
        let ana = Trusted { owner: ANA };
        assert!(is_held(&super::lock(ana), What::Folder, ana));
        assert!(!is_held(&super::lock(ana), What::Folder, ADMINS));
    }
}
