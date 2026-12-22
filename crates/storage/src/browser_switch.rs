//! Whether browser sources are on (ADR-0313), kept in a small JSON file,
//! normally [`BROWSER_SWITCH_FILE`] in [`crate::paths::config_dir`]:
//!
//! ```json
//! { "format": "openrecord.browser-sources", "version": 1, "on": false }
//! ```
//!
//! Without the file they are on: nothing of them runs until a scene holds
//! one. A file that is there but cannot be read means off, so a choice to
//! turn them off is never lost to a damaged file; the next choice writes
//! it anew. Errors never carry the file's path.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use openrecord_application::ports::browser_page::BrowserSwitchStore;
use serde::{Deserialize, Serialize};

use crate::atomic::{create_private_dir_all, parent_dir, write_atomic};

/// The file's name in the per-user config directory.
pub const BROWSER_SWITCH_FILE: &str = "browser-sources.json";

const FORMAT: &str = "openrecord.browser-sources";
const VERSION: u64 = 1;
/// The largest file read.
const MAX_BYTES: u64 = 4096;

#[derive(Serialize, Deserialize)]
struct SwitchFile {
    format: String,
    version: u64,
    on: bool,
}

/// The switch of the browser sources in a JSON file.
pub struct JsonBrowserSwitch {
    path: PathBuf,
}

impl fmt::Debug for JsonBrowserSwitch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JsonBrowserSwitch").finish_non_exhaustive()
    }
}

impl JsonBrowserSwitch {
    /// The switch kept at `path`. Reads and creates nothing yet.
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

/// What the file at `path` says; `None` when it cannot be read.
pub(crate) fn read_switch(path: &Path) -> Option<bool> {
    if fs::metadata(path).ok()?.len() > MAX_BYTES {
        return None;
    }
    let file: SwitchFile = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    (file.format == FORMAT && file.version == VERSION).then_some(file.on)
}

impl BrowserSwitchStore for JsonBrowserSwitch {
    fn load(&self) -> bool {
        match fs::metadata(&self.path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => true,
            _ => read_switch(&self.path).unwrap_or(false),
        }
    }

    fn save(&self, on: bool) -> Result<(), String> {
        let file = SwitchFile {
            format: FORMAT.to_owned(),
            version: VERSION,
            on,
        };
        let write = || -> io::Result<()> {
            let mut bytes = serde_json::to_vec_pretty(&file)?;
            bytes.push(b'\n');
            create_private_dir_all(parent_dir(&self.path))?;
            write_atomic(&self.path, &bytes)
        };
        write().map_err(|error| format!("The choice was not saved ({}).", error.kind()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn the_switch_is_on_until_it_is_turned_off_and_stays_off() {
        let dir = TempDir::new("browser-switch");
        let path = dir.path().join("config").join(BROWSER_SWITCH_FILE);
        let switch = JsonBrowserSwitch::new(path.clone());
        assert!(switch.load());
        assert!(!path.exists(), "reading creates nothing");
        switch.save(false).unwrap();
        assert!(!JsonBrowserSwitch::new(path.clone()).load());
        switch.save(true).unwrap();
        assert!(JsonBrowserSwitch::new(path).load());
    }

    #[test]
    fn a_file_that_cannot_be_read_means_off() {
        let dir = TempDir::new("browser-switch-damaged");
        let path = dir.path().join(BROWSER_SWITCH_FILE);
        let switch = JsonBrowserSwitch::new(path.clone());
        for damaged in [
            String::new(),
            "{".to_owned(),
            r#"{"format":"openrecord.studio","version":1,"on":true}"#.to_owned(),
            r#"{"format":"openrecord.browser-sources","version":2,"on":true}"#.to_owned(),
            " ".repeat(5000),
        ] {
            fs::write(&path, damaged).unwrap();
            assert!(!switch.load());
        }
        switch.save(true).unwrap();
        assert!(switch.load());
    }

    #[test]
    fn a_choice_that_cannot_be_saved_says_so_without_the_path() {
        let dir = TempDir::new("browser-switch-refused");
        let taken = dir.path().join("taken");
        fs::write(&taken, "a file where a folder goes").unwrap();
        let said = JsonBrowserSwitch::new(taken.join(BROWSER_SWITCH_FILE))
            .save(false)
            .unwrap_err();
        assert!(!said.contains("taken") && !said.contains("json"), "{said}");
    }
}
