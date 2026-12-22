//! Writing files a power cut must not empty.
//!
//! A file system may keep a rename, or a file's name, before the bytes
//! written to the file: a cut then leaves an empty file under the right
//! name. What the user cannot get back is therefore synced to the disk
//! before it takes its name, or before the state that names it is saved.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

/// Write `bytes` to `path`, replacing what was there, and sync them.
pub(crate) fn write_synced(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Replace `path` with `bytes`, synced to `temporary` and renamed over
/// it: after a cut `path` holds all of the old bytes or all of the new.
pub(crate) fn replace(path: &Path, temporary: &Path, bytes: &[u8]) -> io::Result<()> {
    write_synced(temporary, bytes)?;
    fs::rename(temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::Scratch;

    #[test]
    fn a_replaced_file_holds_the_new_bytes_and_leaves_no_temporary() {
        let scratch = Scratch::new("durable-replace");
        let path = scratch.path().join("value");
        let temporary = scratch.path().join(".value.new");
        // Left by a run cut short, and longer than what replaces it.
        fs::write(&temporary, b"left by an earlier run").unwrap();
        replace(&path, &temporary, b"one").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"one");
        replace(&path, &temporary, b"").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"");
        assert!(!temporary.exists());
    }

    #[test]
    fn a_write_that_fails_keeps_the_old_file() {
        let scratch = Scratch::new("durable-fails");
        let path = scratch.path().join("value");
        fs::write(&path, b"kept").unwrap();
        // A folder has the temporary file's name: it cannot be written.
        let temporary = scratch.path().join(".value.new");
        fs::create_dir(&temporary).unwrap();
        assert!(replace(&path, &temporary, b"new").is_err());
        assert_eq!(fs::read(&path).unwrap(), b"kept");
    }
}
