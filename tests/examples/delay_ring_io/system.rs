//! What the benchmark asks of the operating system: opening a file with
//! or without the system cache, a low I/O priority hint on a handle,
//! positioned whole-block reads and writes, and the size of the system
//! file cache.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

/// Open `path`, made new when `create`, with the system cache or without
/// it (`FILE_FLAG_NO_BUFFERING` on Windows, `O_DIRECT` on Linux,
/// `F_NOCACHE` on macOS: offsets, lengths and buffer addresses must then
/// be sector multiples).
pub fn open(path: &Path, create: bool, unbuffered: bool) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    if create {
        options.create_new(true);
    }
    if unbuffered {
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt as _;
            use windows::Win32::Storage::FileSystem::FILE_FLAG_NO_BUFFERING;
            options.custom_flags(FILE_FLAG_NO_BUFFERING.0);
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        return Err(io::ErrorKind::Unsupported.into());
    }
    let file = options.open(path)?;
    if unbuffered {
        // Set once the file is open, as the ring does.
        #[cfg(target_os = "linux")]
        rustix::fs::fcntl_setfl(
            &file,
            rustix::fs::fcntl_getfl(&file)? | rustix::fs::OFlags::DIRECT,
        )?;
        #[cfg(target_os = "macos")]
        rustix::fs::fcntl_nocache(&file, true)?;
    }
    Ok(file)
}

/// Ask the system to give the I/O of `file`'s handle a low priority
/// (`FileIoPriorityHintInfo`, `IoPriorityHintLow`).
#[cfg(windows)]
pub fn low_priority(file: &File) -> io::Result<()> {
    use std::os::windows::io::AsRawHandle as _;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        FileIoPriorityHintInfo, IoPriorityHintLow, SetFileInformationByHandle,
        FILE_IO_PRIORITY_HINT_INFO,
    };
    let hint = FILE_IO_PRIORITY_HINT_INFO {
        PriorityHint: IoPriorityHintLow,
    };
    let size = u32::try_from(std::mem::size_of::<FILE_IO_PRIORITY_HINT_INFO>())
        .map_err(io::Error::other)?;
    // SAFETY: the handle is `file`'s, open for the whole call, and `hint`
    // is a live FILE_IO_PRIORITY_HINT_INFO of `size` bytes the call only
    // reads.
    unsafe {
        SetFileInformationByHandle(
            HANDLE(file.as_raw_handle()),
            FileIoPriorityHintInfo,
            (&raw const hint).cast(),
            size,
        )
    }
    .map_err(io::Error::other)
}

#[cfg(not(windows))]
pub fn low_priority(_file: &File) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Bytes of the system file cache: the standby list and the cache's
/// working set (`PERFORMANCE_INFORMATION::SystemCache`) on Windows,
/// `Cached` of `/proc/meminfo` on Linux, the file-backed pages of `vm_stat`
/// on macOS. `None` where it is not read.
#[cfg(windows)]
pub fn system_cache_bytes() -> Option<u64> {
    use windows::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
    let size = u32::try_from(std::mem::size_of::<PERFORMANCE_INFORMATION>()).ok()?;
    let mut info = PERFORMANCE_INFORMATION {
        cb: size,
        ..PERFORMANCE_INFORMATION::default()
    };
    // SAFETY: `info` is a live, writable PERFORMANCE_INFORMATION of
    // `size` bytes, as the call requires.
    unsafe { GetPerformanceInfo(&raw mut info, size) }.ok()?;
    let pages = u64::try_from(info.SystemCache).ok()?;
    let page = u64::try_from(info.PageSize).ok()?;
    Some(pages.saturating_mul(page))
}

#[cfg(target_os = "linux")]
pub fn system_cache_bytes() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let kib = text.lines().find_map(|line| line.strip_prefix("Cached:"))?;
    let kib: u64 = kib.trim().strip_suffix("kB")?.trim().parse().ok()?;
    kib.checked_mul(1024)
}

#[cfg(target_os = "macos")]
pub fn system_cache_bytes() -> Option<u64> {
    let output = std::process::Command::new("/usr/bin/vm_stat")
        .output()
        .ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    let page: u64 = text
        .split_once("page size of ")?
        .1
        .split_once(' ')?
        .0
        .parse()
        .ok()?;
    let pages: u64 = text
        .lines()
        .find_map(|line| line.strip_prefix("File-backed pages:"))?
        .trim()
        .trim_end_matches('.')
        .parse()
        .ok()?;
    pages.checked_mul(page)
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn system_cache_bytes() -> Option<u64> {
    None
}

/// Write all of `buf` at `offset`.
pub fn write_all_at(file: &File, offset: u64, mut buf: &[u8]) -> io::Result<()> {
    let mut at = offset;
    while !buf.is_empty() {
        match write_at(file, buf, at) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(written) => {
                buf = &buf[written..];
                at += written as u64;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// Fill `buf` from `offset`.
pub fn read_exact_at(file: &File, offset: u64, mut buf: &mut [u8]) -> io::Result<()> {
    let mut at = offset;
    while !buf.is_empty() {
        match read_at(file, buf, at) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(read) => {
                buf = &mut buf[read..];
                at += read as u64;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

#[cfg(windows)]
fn write_at(file: &File, buf: &[u8], offset: u64) -> io::Result<usize> {
    std::os::windows::fs::FileExt::seek_write(file, buf, offset)
}

#[cfg(windows)]
fn read_at(file: &File, buf: &mut [u8], offset: u64) -> io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(file, buf, offset)
}

#[cfg(unix)]
fn write_at(file: &File, buf: &[u8], offset: u64) -> io::Result<usize> {
    std::os::unix::fs::FileExt::write_at(file, buf, offset)
}

#[cfg(unix)]
fn read_at(file: &File, buf: &mut [u8], offset: u64) -> io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(file, buf, offset)
}
