//! `camera-source`: build the Windows camera component (ADR-0016) with the
//! static C runtime, so that Frame Server needs no Visual C++
//! redistributable, and put it next to the app, where the app's own
//! installation looks for it (ADR-0033).
//!
//! The build uses a target directory of its own, `target/camera-source`,
//! which keeps the `+crt-static` flag away from the rest of the
//! workspace's build cache.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const PACKAGE: &str = "openrecord-virtual-camera-source";
/// Must match `ids::COMPONENT_FILE_NAME` in `crates/virtual-camera`.
pub const DLL: &str = "openrecord_virtual_camera_source.dll";
const TARGET_DIR: [&str; 2] = ["target", "camera-source"];
const FLAGS: &str = "-C target-feature=+crt-static";

/// Build the component and copy it next to `next_to` (an executable or a
/// folder), or by default into `target/debug` and `target/release`.
pub fn run(root: &Path, next_to: Option<&Path>) -> ExitCode {
    if !cfg!(windows) {
        eprintln!("error: the camera component is a Windows DLL; build it on Windows");
        return ExitCode::FAILURE;
    }
    let destinations = match destinations(root, next_to) {
        Ok(destinations) => destinations,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::FAILURE;
        }
    };
    let target_dir = TARGET_DIR
        .iter()
        .fold(root.to_path_buf(), |path, part| path.join(part));
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let status = Command::new(cargo)
        .current_dir(root)
        .args(["build", "-p", PACKAGE, "--release", "--target-dir"])
        .arg(&target_dir)
        .env("RUSTFLAGS", FLAGS)
        // It would take precedence over RUSTFLAGS.
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .status();
    match status {
        Ok(status) if status.success() => {}
        Ok(status) => {
            eprintln!("error: building {PACKAGE} failed ({status})");
            return ExitCode::FAILURE;
        }
        Err(error) => {
            eprintln!("error: cannot run cargo: {error}");
            return ExitCode::FAILURE;
        }
    }
    let built = target_dir.join("release").join(DLL);
    for dir in &destinations {
        if let Err(error) = fs::copy(&built, dir.join(DLL)) {
            eprintln!("error: cannot copy {DLL} into {}: {error}", dir.display());
            return ExitCode::FAILURE;
        }
        println!("copied {DLL} into {}", dir.display());
    }
    println!(
        "Open Record installs it from there the first time you click Virtual camera \
         (Windows asks for permission once)."
    );
    ExitCode::SUCCESS
}

/// The folders the DLL goes to: the folder `next_to` names or holds, or
/// whichever of `target/debug` and `target/release` exist.
fn destinations(root: &Path, next_to: Option<&Path>) -> Result<Vec<PathBuf>, String> {
    if let Some(path) = next_to {
        let dir = if path.is_dir() {
            path.to_path_buf()
        } else if path.is_file() {
            path.parent()
                .map(Path::to_path_buf)
                .ok_or_else(|| format!("{} has no folder", path.display()))?
        } else {
            return Err(format!("{} does not exist", path.display()));
        };
        return Ok(vec![dir]);
    }
    let dirs: Vec<PathBuf> = ["debug", "release"]
        .iter()
        .map(|profile| root.join("target").join(profile))
        .filter(|dir| dir.is_dir())
        .collect();
    if dirs.is_empty() {
        return Err(
            "neither target/debug nor target/release exists: build Open Record first, \
             or pass --next-to <executable or folder>"
                .to_owned(),
        );
    }
    Ok(dirs)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch folder, removed when dropped.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(tag: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("openrecord-xtask-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_dll_goes_next_to_the_executable_or_into_the_folder_given() {
        let scratch = Scratch::new("next-to");
        let exe = scratch.0.join("openrecord.exe");
        fs::write(&exe, b"").unwrap();
        assert_eq!(
            destinations(&scratch.0, Some(&exe)).unwrap(),
            std::slice::from_ref(&scratch.0)
        );
        assert_eq!(
            destinations(&scratch.0, Some(&scratch.0)).unwrap(),
            std::slice::from_ref(&scratch.0)
        );
        let missing = scratch.0.join("missing.exe");
        assert!(destinations(&scratch.0, Some(&missing)).is_err());
    }

    #[test]
    fn by_default_the_dll_goes_into_the_built_profiles() {
        let scratch = Scratch::new("profiles");
        assert!(destinations(&scratch.0, None).is_err());
        let debug = scratch.0.join("target").join("debug");
        fs::create_dir_all(&debug).unwrap();
        assert_eq!(
            destinations(&scratch.0, None).unwrap(),
            std::slice::from_ref(&debug)
        );
        let release = scratch.0.join("target").join("release");
        fs::create_dir_all(&release).unwrap();
        assert_eq!(destinations(&scratch.0, None).unwrap(), [debug, release]);
    }
}
