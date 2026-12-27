//! That the welcome was shown (ADR-0373): a small JSON file, normally
//! [`WELCOME_FILE`] in [`crate::paths::config_dir`], whose presence is the
//! answer. Errors never carry the file's path.

use std::fmt;
use std::io;
use std::path::PathBuf;

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::welcome::WelcomeStore;

use crate::atomic::{create_private_dir_all, parent_dir, write_atomic};

/// The file's name in the per-user config directory.
pub const WELCOME_FILE: &str = "welcome.json";

/// What it holds, for who opens it.
const SEEN: &[u8] = b"{ \"format\": \"openrecord.welcome\", \"version\": 1, \"seen\": true }\n";

/// The answer in a file.
pub struct FileWelcome {
    path: PathBuf,
}

impl fmt::Debug for FileWelcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FileWelcome").finish_non_exhaustive()
    }
}

impl FileWelcome {
    /// The answer kept at `path`. Reads and creates nothing yet.
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

impl WelcomeStore for FileWelcome {
    fn seen(&self) -> bool {
        // A file that cannot be looked at must not bring the welcome back
        // at every start.
        self.path.try_exists().unwrap_or(true)
    }

    fn set_seen(&self) -> Result<(), ApplicationError> {
        let write = || -> io::Result<()> {
            create_private_dir_all(parent_dir(&self.path))?;
            write_atomic(&self.path, SEEN)
        };
        write().map_err(|error| {
            ApplicationError::Adapter(format!("the welcome was not kept ({})", error.kind()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn it_is_not_seen_until_it_is_kept() {
        let dir = TempDir::new("welcome");
        let path = dir.path().join("config").join(WELCOME_FILE);
        let store = FileWelcome::new(path.clone());
        assert!(!store.seen());
        assert!(!path.exists(), "reading creates nothing");
        store.set_seen().unwrap();
        store.set_seen().unwrap();
        assert!(FileWelcome::new(path.clone()).seen());
        let kept: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(kept["seen"], true);
    }

    #[test]
    fn a_refusal_does_not_name_the_file() {
        let dir = TempDir::new("welcome-refused");
        let taken = dir.path().join("taken");
        std::fs::write(&taken, "a file where a folder goes").unwrap();
        let said = FileWelcome::new(taken.join(WELCOME_FILE))
            .set_seen()
            .unwrap_err()
            .to_string();
        assert!(!said.contains("taken") && !said.contains("json"), "{said}");
    }
}
