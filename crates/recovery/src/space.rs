//! Free space before a repair (ADR-0025).
//!
//! The standard library has no free-space query, and this crate forbids
//! unsafe code, so the query goes through `fs4`
//! (<https://docs.rs/fs4/latest/fs4/fn.available_space.html>): `statvfs`
//! on Unix, `GetDiskFreeSpaceExW` on Windows, both reporting the bytes
//! available to the calling user, so per-user quotas count.

use std::fmt;
use std::io;
use std::path::Path;

/// Tells how many bytes can still be written in a directory.
pub trait SpaceProbe: Send + Sync + fmt::Debug {
    /// Bytes available to this process on the volume holding `directory`.
    fn available(&self, directory: &Path) -> io::Result<u64>;
}

/// [`SpaceProbe`] of the operating system, through `fs4`.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemSpace;

impl SpaceProbe for SystemSpace {
    fn available(&self, directory: &Path) -> io::Result<u64> {
        fs4::available_space(directory)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_reports_space_where_tests_write() {
        let available = SystemSpace
            .available(Path::new(env!("CARGO_MANIFEST_DIR")))
            .unwrap();
        assert!(available > 0);
    }
}
