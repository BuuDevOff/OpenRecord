//! The browsers of this computer that can draw a page.
//!
//! Looked for in the folders where packages put them, never through the
//! `PATH` of the user, which can name a folder anyone writes in.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

/// The names packages give the browsers, the plainest first.
const NAMES: [&str; 13] = [
    "chromium",
    "chromium-browser",
    "google-chrome-stable",
    "google-chrome",
    "microsoft-edge-stable",
    "microsoft-edge",
    "brave-browser-stable",
    "brave-browser",
    "brave",
    "vivaldi-stable",
    "vivaldi",
    "google-chrome-beta",
    "microsoft-edge-beta",
];

/// Where packages put them: most systems, those built by hand, and NixOS.
const FOLDERS: [&str; 3] = ["usr/bin", "usr/local/bin", "run/current-system/sw/bin"];

/// How a browser was installed, which says where it may write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// By the system's packages: it writes where the user may.
    Plain,
    /// As a snap: it writes in its own folder of the user's home only.
    Snap,
}

/// A browser of this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Program {
    /// What is started.
    pub path: PathBuf,
    /// How it was installed.
    pub kind: Kind,
}

impl Program {
    /// The first words of the command that starts it.
    pub(super) fn command(&self) -> OsString {
        self.path.clone().into_os_string()
    }
}

/// The browsers under `root` (normally `/`), each program once, the ones
/// to try first in front.
pub(super) fn browsers(root: &Path) -> Vec<Program> {
    let mut found: Vec<Program> = Vec::new();
    let mut seen: Vec<PathBuf> = Vec::new();
    for folder in FOLDERS {
        for name in NAMES {
            let path = root.join(folder).join(name);
            let Ok(real) = fs::canonicalize(&path) else {
                continue;
            };
            if seen.contains(&real) || !real.is_file() || starts_a_snap(&real) {
                continue;
            }
            seen.push(real);
            found.push(Program {
                path,
                kind: Kind::Plain,
            });
        }
    }
    let snap = root.join("snap/bin/chromium");
    if snap.exists() {
        found.push(Program {
            path: snap,
            kind: Kind::Snap,
        });
    }
    found
}

/// Whether the program is Ubuntu's `chromium-browser`, a script that only
/// starts the snap, or asks for it.
fn starts_a_snap(program: &Path) -> bool {
    let mut head = Vec::new();
    File::open(program).is_ok_and(|file| file.take(4096).read_to_end(&mut head).is_ok())
        && head.starts_with(b"#!")
        && String::from_utf8_lossy(&head).contains("/snap/bin/chromium")
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn each_browser_is_found_once_and_ubuntus_script_is_not_one() {
        let root = std::env::temp_dir().join(format!("openrecord-find-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        assert_eq!(browsers(&root), []);
        for folder in ["usr/bin", "opt/google/chrome", "snap/bin"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        let bin = root.join("usr/bin");
        fs::write(
            bin.join("chromium-browser"),
            "#!/bin/sh\nexec /snap/bin/chromium \"$@\"\n",
        )
        .unwrap();
        assert_eq!(browsers(&root), []);
        fs::write(root.join("opt/google/chrome/google-chrome"), "#!/bin/sh\n").unwrap();
        for name in ["google-chrome", "google-chrome-stable"] {
            symlink(root.join("opt/google/chrome/google-chrome"), bin.join(name)).unwrap();
        }
        fs::write(bin.join("brave-browser"), "\u{7f}ELF").unwrap();
        fs::write(root.join("snap/bin/chromium"), "").unwrap();
        let found = browsers(&root);
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(
            found
                .iter()
                .map(|program| (
                    program.path.strip_prefix(&root).unwrap().to_str().unwrap(),
                    program.kind
                ))
                .collect::<Vec<_>>(),
            [
                ("usr/bin/google-chrome-stable", Kind::Plain),
                ("usr/bin/brave-browser", Kind::Plain),
                ("snap/bin/chromium", Kind::Snap),
            ]
        );
    }
}
