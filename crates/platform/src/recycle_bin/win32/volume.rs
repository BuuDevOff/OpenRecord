//! Whether files can go to the Recycle Bin of their drive, asked before
//! the shell is given them (ADR-0241). A drive without a Recycle Bin, a
//! bin set to remove files at once and a file larger than the bin holds
//! all make the shell delete for good: each is refused here, and the
//! files stay.
//!
//! Sources: `GetVolumePathNameW`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getvolumepathnamew>;
//! `GetDriveTypeW` and its `DRIVE_*` codes,
//! <https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getdrivetypew>;
//! `GetVolumeNameForVolumeMountPointW`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getvolumenameforvolumemountpointw>;
//! `SHQueryRecycleBinW`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/shellapi/nf-shellapi-shqueryrecyclebinw>;
//! the `NoRecycleFiles` policy ("Do not move deleted files to the Recycle
//! Bin") under `Software\Microsoft\Windows\CurrentVersion\Policies\Explorer`.
//! The per-volume settings of the Recycle Bin's properties (`NukeOnDelete`,
//! `MaxCapacity` in megabytes) under
//! `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{volume GUID}`
//! are not documented by Microsoft; they were read on Windows 11 and are
//! only trusted to refuse, never to allow what the other checks refuse.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::path::{Path, PathBuf};

use openrecord_application::ports::recycle_bin::RecycleError;
use windows::core::HSTRING;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Storage::FileSystem::{
    GetDriveTypeW, GetVolumeNameForVolumeMountPointW, GetVolumePathNameW,
};
use windows::Win32::System::Registry::{
    RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD,
};
use windows::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};

/// The kind of drive a file is on, from `GetDriveTypeW`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Drive {
    /// `DRIVE_FIXED` (3): an internal disk, or an external one that
    /// reports itself as fixed.
    Fixed,
    /// `DRIVE_REMOVABLE` (2): a USB flash drive, a memory card.
    Removable,
    /// `DRIVE_REMOTE` (4): a network share.
    Remote,
    /// `DRIVE_CDROM` (5).
    Optical,
    /// `DRIVE_RAMDISK` (6).
    RamDisk,
    /// `DRIVE_NO_ROOT_DIR` (1), `DRIVE_UNKNOWN` (0), any other code, or a
    /// root the system could not give.
    Unknown,
}

impl Drive {
    /// The drive a `GetDriveTypeW` code names.
    pub(super) const fn from_code(code: u32) -> Self {
        match code {
            2 => Self::Removable,
            3 => Self::Fixed,
            4 => Self::Remote,
            5 => Self::Optical,
            6 => Self::RamDisk,
            _ => Self::Unknown,
        }
    }
}

/// What the system says about the Recycle Bin of a file's volume.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Volume {
    /// The kind of drive.
    pub(super) drive: Drive,
    /// `SHQueryRecycleBinW` answered for the volume's root.
    pub(super) has_bin: bool,
    /// The bin removes files at once: `NukeOnDelete` for the volume, or
    /// the `NoRecycleFiles` policy.
    pub(super) removes_at_once: bool,
    /// The most the bin holds, in bytes, where the system exposes it.
    pub(super) capacity: Option<u64>,
}

impl Volume {
    /// A volume nothing could be learnt about: refused.
    const UNKNOWN: Self = Self {
        drive: Drive::Unknown,
        has_bin: false,
        removes_at_once: false,
        capacity: None,
    };
}

/// Bytes per megabyte of `MaxCapacity`, read as 10^6 rather than 2^20 so
/// the capacity compared is never larger than the one the shell applies.
const BYTES_PER_MEGABYTE: u64 = 1_000_000;

/// Whether `size` bytes of files on `volume` can go to its Recycle Bin.
/// Only a fixed drive whose bin answered passes; an unknown capacity
/// passes (the shell's own check and the progress sink stay behind it),
/// a capacity of zero holds nothing.
pub(super) fn decide(volume: &Volume, size: u64) -> Result<(), RecycleError> {
    if volume.drive != Drive::Fixed || !volume.has_bin {
        return Err(RecycleError::NoRecycleBin);
    }
    if volume.removes_at_once {
        return Err(RecycleError::RecycleBinOff);
    }
    if volume
        .capacity
        .is_some_and(|capacity| capacity == 0 || size > capacity)
    {
        return Err(RecycleError::TooLargeForRecycleBin);
    }
    Ok(())
}

/// The `{GUID}` of a volume name such as `\\?\Volume{GUID}\`, the key of
/// its Recycle Bin settings.
pub(super) fn volume_key(name: &str) -> Option<&str> {
    let key = name.strip_prefix(r"\\?\Volume")?.strip_suffix('\\')?;
    (key.len() > 2 && key.starts_with('{') && key.ends_with('}') && !key.contains('\\'))
        .then_some(key)
}

/// The text of a NUL-terminated wide buffer.
fn text(buffer: &[u16]) -> String {
    let end = buffer
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

/// `path` without the `\\?\` prefix `std::fs::canonicalize` adds:
/// `\\?\C:\x` is `C:\x`, `\\?\UNC\server\share` is `\\server\share`;
/// any other path as it is.
fn plain(path: &str) -> String {
    if let Some(share) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{share}")
    } else if let Some(local) = path
        .strip_prefix(r"\\?\")
        .filter(|rest| rest.as_bytes().get(1) == Some(&b':'))
    {
        local.to_owned()
    } else {
        path.to_owned()
    }
}

/// Where `file` really is: its folder with links and junctions followed
/// (a recordings folder linked to a removable drive is on that drive),
/// and its own name, since a link itself is what is recycled. The path as
/// given when the folder cannot be resolved.
fn resolved(file: &Path) -> PathBuf {
    let (Some(folder), Some(name)) = (file.parent(), file.file_name()) else {
        return file.to_path_buf();
    };
    std::fs::canonicalize(folder).map_or_else(
        |_| file.to_path_buf(),
        |folder| PathBuf::from(plain(&folder.to_string_lossy())).join(name),
    )
}

/// What the system says about the Recycle Bin of the volume `file` is on.
/// Reads only: nothing is written, the bin is not emptied or changed.
pub(super) fn probe(file: &Path) -> Volume {
    let Some(root) = root_of(&resolved(file)) else {
        return Volume::UNKNOWN;
    };
    let root_wide = HSTRING::from(root.as_str());
    // SAFETY: `root_wide` is a NUL-terminated wide string that outlives
    // the call.
    let drive = Drive::from_code(unsafe { GetDriveTypeW(&root_wide) });
    let mut info = SHQUERYRBINFO {
        cbSize: u32::try_from(std::mem::size_of::<SHQUERYRBINFO>()).unwrap_or(u32::MAX),
        ..SHQUERYRBINFO::default()
    };
    // SAFETY: as above; `info` is a writable structure whose `cbSize`
    // names its size, as the call requires.
    let has_bin = unsafe { SHQueryRecycleBinW(&root_wide, &raw mut info) }.is_ok();
    let key = volume_name(&root_wide);
    let settings = key.as_deref().and_then(volume_key).map(|guid| {
        format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{guid}")
    });
    let nuke = settings
        .as_deref()
        .and_then(|key| dword(HKEY_CURRENT_USER, key, "NukeOnDelete"))
        .is_some_and(|value| value != 0);
    let policy = [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .any(|hive| {
            dword(
                hive,
                r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer",
                "NoRecycleFiles",
            )
            .is_some_and(|value| value != 0)
        });
    let capacity = settings
        .as_deref()
        .and_then(|key| dword(HKEY_CURRENT_USER, key, "MaxCapacity"))
        .map(|megabytes| u64::from(megabytes) * BYTES_PER_MEGABYTE);
    Volume {
        drive,
        has_bin,
        removes_at_once: nuke || policy,
        capacity,
    }
}

/// The root of the volume `file` is on (`C:\`, a mounted folder, or
/// `\\server\share\`), as `GetVolumePathNameW` gives it.
fn root_of(file: &Path) -> Option<String> {
    let path = HSTRING::from(file);
    // A volume path is never longer than the file's own path.
    let mut buffer = vec![0_u16; path.len() + 2];
    // SAFETY: `path` is a NUL-terminated wide string that outlives the
    // call; the slice gives the buffer and its length.
    unsafe { GetVolumePathNameW(&path, &mut buffer) }.ok()?;
    Some(text(&buffer)).filter(|root| !root.is_empty())
}

/// The volume name (`\\?\Volume{GUID}\`) of the mount point `root`, when
/// it has one (a network share has none).
fn volume_name(root: &HSTRING) -> Option<String> {
    // "\\?\Volume{" + 36 + "}\" + NUL is 50 units.
    let mut buffer = [0_u16; 64];
    // SAFETY: `root` is a NUL-terminated wide string that outlives the
    // call; the slice gives the buffer and its length.
    unsafe { GetVolumeNameForVolumeMountPointW(root, &mut buffer) }.ok()?;
    Some(text(&buffer))
}

/// The `DWORD` `value` of the registry key `key` under `hive`, if there.
fn dword(hive: HKEY, key: &str, value: &str) -> Option<u32> {
    let key = HSTRING::from(key);
    let value = HSTRING::from(value);
    let mut data = 0_u32;
    let mut size = u32::try_from(std::mem::size_of::<u32>()).unwrap_or(4);
    // SAFETY: reads one value; both names are NUL-terminated wide strings
    // that outlive the call, `data` and `size` are writable and `size`
    // gives the four bytes of `data`; `RRF_RT_REG_DWORD` refuses any
    // other type rather than writing more.
    let status = unsafe {
        RegGetValueW(
            hive,
            &key,
            &value,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut data).cast()),
            Some(&raw mut size),
        )
    };
    (status == ERROR_SUCCESS).then_some(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXED: Volume = Volume {
        drive: Drive::Fixed,
        has_bin: true,
        removes_at_once: false,
        capacity: None,
    };

    #[test]
    fn each_drive_code_names_its_drive() {
        assert_eq!(Drive::from_code(0), Drive::Unknown);
        assert_eq!(Drive::from_code(1), Drive::Unknown, "no root directory");
        assert_eq!(Drive::from_code(2), Drive::Removable);
        assert_eq!(Drive::from_code(3), Drive::Fixed);
        assert_eq!(Drive::from_code(4), Drive::Remote);
        assert_eq!(Drive::from_code(5), Drive::Optical);
        assert_eq!(Drive::from_code(6), Drive::RamDisk);
        assert_eq!(Drive::from_code(7), Drive::Unknown);
    }

    #[test]
    fn only_a_fixed_drive_with_a_bin_takes_files() {
        assert_eq!(decide(&FIXED, 1 << 30), Ok(()));
        for drive in [
            Drive::Removable,
            Drive::Remote,
            Drive::Optical,
            Drive::RamDisk,
            Drive::Unknown,
        ] {
            let volume = Volume { drive, ..FIXED };
            assert_eq!(
                decide(&volume, 1),
                Err(RecycleError::NoRecycleBin),
                "{drive:?}"
            );
        }
        let silent = Volume {
            has_bin: false,
            ..FIXED
        };
        assert_eq!(decide(&silent, 1), Err(RecycleError::NoRecycleBin));
        assert_eq!(
            decide(&Volume::UNKNOWN, 0),
            Err(RecycleError::NoRecycleBin),
            "a volume the system could not describe is refused"
        );
    }

    #[test]
    fn a_bin_that_removes_at_once_is_refused_before_its_size() {
        let off = Volume {
            removes_at_once: true,
            ..FIXED
        };
        assert_eq!(decide(&off, 1), Err(RecycleError::RecycleBinOff));
        let off_and_small = Volume {
            capacity: Some(0),
            ..off
        };
        assert_eq!(decide(&off_and_small, 1), Err(RecycleError::RecycleBinOff));
        let no_drive = Volume {
            drive: Drive::Removable,
            ..off
        };
        assert_eq!(
            decide(&no_drive, 1),
            Err(RecycleError::NoRecycleBin),
            "the drive is named first"
        );
    }

    #[test]
    fn files_larger_than_the_bin_are_refused() {
        let bin = Volume {
            capacity: Some(10 * BYTES_PER_MEGABYTE),
            ..FIXED
        };
        assert_eq!(decide(&bin, 10 * BYTES_PER_MEGABYTE), Ok(()));
        assert_eq!(
            decide(&bin, 10 * BYTES_PER_MEGABYTE + 1),
            Err(RecycleError::TooLargeForRecycleBin)
        );
        let none = Volume {
            capacity: Some(0),
            ..FIXED
        };
        assert_eq!(
            decide(&none, 0),
            Err(RecycleError::TooLargeForRecycleBin),
            "a bin of size zero holds nothing"
        );
        assert_eq!(
            decide(&FIXED, u64::MAX),
            Ok(()),
            "an unknown capacity is left to the shell and the progress sink"
        );
    }

    #[test]
    fn the_key_of_a_volume_is_its_guid() {
        assert_eq!(
            volume_key(r"\\?\Volume{2b41a7dd-1436-11f0-87a9-f057a6a104e0}\"),
            Some("{2b41a7dd-1436-11f0-87a9-f057a6a104e0}")
        );
        assert_eq!(volume_key(r"\\?\Volume{x}"), None, "no trailing slash");
        assert_eq!(volume_key(r"C:\"), None);
        assert_eq!(volume_key(r"\\?\Volume\"), None);
        assert_eq!(volume_key(r"\\?\Volume{}\"), None);
        assert_eq!(volume_key(r"\\?\Volume{a\b}\"), None);
    }

    #[test]
    fn a_canonical_path_loses_its_verbatim_prefix() {
        assert_eq!(plain(r"\\?\C:\Videos\clip.mp4"), r"C:\Videos\clip.mp4");
        assert_eq!(
            plain(r"\\?\UNC\server\share\clip.mp4"),
            r"\\server\share\clip.mp4"
        );
        assert_eq!(
            plain(r"\\?\Volume{2b41a7dd-1436-11f0-87a9-f057a6a104e0}\x"),
            r"\\?\Volume{2b41a7dd-1436-11f0-87a9-f057a6a104e0}\x",
            "a volume path stays whole"
        );
        assert_eq!(plain(r"D:\clip.mp4"), r"D:\clip.mp4");
    }

    #[test]
    fn a_file_is_found_in_its_resolved_folder() {
        let folder = std::env::temp_dir();
        let file = folder.join("openrecord-recycle-missing.mp4");
        let found = resolved(&file);
        assert_eq!(found.file_name(), file.file_name());
        assert!(!found.to_string_lossy().starts_with(r"\\?\"));
        let bare = Path::new("clip.mp4");
        assert_eq!(
            resolved(bare).file_name(),
            Some(std::ffi::OsStr::new("clip.mp4"))
        );
    }

    #[test]
    fn a_wide_buffer_ends_at_its_first_nul() {
        let wide: Vec<u16> = "C:\\\0junk".encode_utf16().collect();
        assert_eq!(text(&wide), "C:\\");
        let full: Vec<u16> = "D:\\".encode_utf16().collect();
        assert_eq!(text(&full), "D:\\");
    }

    /// Reads, for the temporary folder's volume, what `probe` sees: the
    /// drive, the bin, its settings. Nothing is moved or written. Run by
    /// hand: `cargo test -p openrecord-platform volume -- --ignored --nocapture`.
    #[test]
    #[ignore = "reads this machine's volumes and Recycle Bin settings"]
    fn probe_of_the_temporary_folder() {
        let volume = probe(&std::env::temp_dir());
        println!("{volume:?} -> {:?}", decide(&volume, 0));
        assert_ne!(volume.drive, Drive::Unknown);
    }
}
