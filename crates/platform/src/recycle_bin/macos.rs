//! The macOS Trash (ADR-0398), through `NSFileManager`, which puts a file
//! in the Trash of its own volume and never deletes one that cannot go
//! there. This module may use `unsafe`; each block states why it is sound.
//!
//! Sources:
//! <https://developer.apple.com/documentation/foundation/filemanager/trashitem(at:resultingitemurl:)>,
//! `libproc.h` and `sys/proc_info.h` of the macOS SDK.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::c_int;
use std::fs;
use std::mem::{size_of, MaybeUninit};
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use objc2::rc::autoreleasepool;
use objc2_foundation::{NSFileManager, NSURL};
use openrecord_application::ports::recycle_bin::RecycleError;

/// `NSFileNoSuchFileError`.
const NO_SUCH_FILE: isize = 4;
/// `NSFeatureUnsupportedError`: the volume has no Trash.
const UNSUPPORTED: isize = 3328;

/// Move `files` to the Trash, all or none.
pub(super) fn recycle(files: &[PathBuf]) -> Result<(), RecycleError> {
    autoreleasepool(|_| {
        // Where each file was and is now.
        let mut taken: Vec<(&Path, Option<PathBuf>)> = Vec::new();
        for file in files {
            match take(file) {
                Ok(now) => taken.push((file, now)),
                Err(error) => {
                    // One undo brings a whole recording back, so half of
                    // one never goes.
                    for (from, now) in taken.iter().rev() {
                        let back = now
                            .as_ref()
                            .is_some_and(|now| fs::rename(now, from).is_ok());
                        if !back {
                            tracing::warn!("a file stays in the Trash");
                        }
                    }
                    return Err(error);
                }
            }
        }
        Ok(())
    })
}

/// Move one file; where it is in the Trash, when macOS says.
fn take(file: &Path) -> Result<Option<PathBuf>, RecycleError> {
    let url = NSURL::from_file_path(file).ok_or(RecycleError::Refused)?;
    let mut now = None;
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, Some(&mut now))
        .map_err(|error| {
            let code = error.code();
            tracing::warn!(code, "a file was not moved to the Trash");
            match code {
                NO_SUCH_FILE => RecycleError::Gone,
                UNSUPPORTED => RecycleError::NoRecycleBin,
                _ => RecycleError::Refused,
            }
        })?;
    Ok(now.and_then(|now| now.to_file_path()))
}

/// `PROC_ALL_PIDS`.
const ALL_PROCESSES: u32 = 1;
/// `PROX_FDTYPE_VNODE`.
const A_FILE: u32 = 1;
/// `PROC_PIDFDVNODEINFO`.
const FILE_INFO: c_int = 1;
/// `FWRITE` of `sys/fcntl.h`, as `fi_openflags` has it.
const WRITES: u32 = 0x2;

/// `struct proc_fileinfo`.
#[repr(C)]
struct FileInfo {
    openflags: u32,
    status: u32,
    offset: libc::off_t,
    kind: i32,
    guardflags: u32,
}

/// `struct vnode_fdinfo`.
#[repr(C)]
struct OpenFile {
    file: FileInfo,
    vnode: libc::vnode_info,
}

/// Whether a program of this user has `file` open for writing, as the
/// kernel lists the files each has open. macOS locks no file for a writer;
/// the programs of other users are not seen.
pub(super) fn has_a_writer(file: &Path) -> bool {
    let Ok(wanted) = fs::metadata(file) else {
        return false;
    };
    processes().into_iter().any(|process| {
        descriptors(process)
            .into_iter()
            .filter(|open| open.proc_fdtype == A_FILE)
            .filter_map(|open| open_file(process, open.proc_fd))
            .any(|open| {
                open.file.openflags & WRITES != 0
                    && open.vnode.vi_stat.vst_ino == wanted.ino()
                    && u64::from(open.vnode.vi_stat.vst_dev) == wanted.dev()
            })
    })
}

fn processes() -> Vec<c_int> {
    list(|buffer, size| {
        // SAFETY: the buffer is null or takes `size` bytes, which is all
        // the call may write.
        unsafe { libc::proc_listpids(ALL_PROCESSES, 0, buffer, size) }
    })
}

/// What `process` has open; nothing for one this user may not ask about.
fn descriptors(process: c_int) -> Vec<libc::proc_fdinfo> {
    list(|buffer, size| {
        // SAFETY: as above.
        unsafe { libc::proc_pidinfo(process, libc::PROC_PIDLISTFDS, 0, buffer, size) }
    })
}

/// The records `fill` writes into a buffer of the size it asks for. `T` is
/// one of the kernel's records of integers.
fn list<T>(fill: impl Fn(*mut libc::c_void, c_int) -> c_int) -> Vec<T> {
    let Ok(needed) = usize::try_from(fill(std::ptr::null_mut(), 0)) else {
        return Vec::new();
    };
    // Some more, for those that come meanwhile.
    let mut records: Vec<T> = Vec::with_capacity(needed / size_of::<T>() + 32);
    let Ok(size) = c_int::try_from(records.capacity() * size_of::<T>()) else {
        return Vec::new();
    };
    let written = usize::try_from(fill(records.as_mut_ptr().cast(), size)).unwrap_or(0);
    let count = (written / size_of::<T>()).min(records.capacity());
    // SAFETY: the kernel wrote `written` bytes, so `count` whole records of
    // integers, any bits of which are valid, within the capacity.
    unsafe { records.set_len(count) };
    records
}

fn open_file(process: c_int, descriptor: i32) -> Option<OpenFile> {
    let mut found = MaybeUninit::<OpenFile>::zeroed();
    let size = c_int::try_from(size_of::<OpenFile>()).ok()?;
    // SAFETY: `found` takes the `size` bytes the call may write.
    let written = unsafe {
        libc::proc_pidfdinfo(
            process,
            descriptor,
            FILE_INFO,
            found.as_mut_ptr().cast(),
            size,
        )
    };
    // SAFETY: zeroed, then filled whole; it holds integers only.
    (written == size).then(|| unsafe { found.assume_init() })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The files go back to the test's folder: the Trash keeps nothing.
    #[test]
    fn files_go_to_the_trash_and_can_come_back() {
        let folder = std::env::temp_dir().join(format!("openrecord-trash-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join(format!("Été 100% {}.mp4", std::process::id()));
        fs::write(&file, "video").unwrap();
        let now = take(&file).unwrap().expect("where it is");
        assert!(!file.exists());
        assert_eq!(fs::read_to_string(&now).unwrap(), "video");
        assert!(now.to_string_lossy().contains("Trash"));
        fs::rename(&now, &file).unwrap();

        // The second one is gone: the first comes back.
        let gone = folder.join("gone.mp4");
        assert_eq!(recycle(&[file.clone(), gone]), Err(RecycleError::Gone));
        assert_eq!(fs::read_to_string(&file).unwrap(), "video");
        fs::remove_dir_all(&folder).unwrap();
    }
}
