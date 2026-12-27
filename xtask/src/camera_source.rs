//! `camera-source`: build the Windows camera component (ADR-0016) with the
//! static C runtime, so that Frame Server needs no Visual C++
//! redistributable, and put it next to the app, where the app's own
//! installation looks for it (ADR-0033).
//!
//! The build uses a target directory of its own, `camera-source` in the
//! workspace's build folder, which keeps the `+crt-static` flag away from
//! the rest of the build cache. The build folder is the one cargo uses
//! (`cargo metadata`), so `CARGO_TARGET_DIR` and a `build.target-dir` in a
//! `.cargo/config.toml` are followed.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const APP: &str = "openrecord-desktop";
const PACKAGE: &str = "openrecord-virtual-camera-source";
/// Must match `ids::COMPONENT_FILE_NAME` in `crates/virtual-camera`.
pub const DLL: &str = "openrecord_virtual_camera_source.dll";
/// The component's own build folder, inside the workspace's.
const OWN_DIR: &str = "camera-source";
const FLAGS: &str = "-C target-feature=+crt-static";

/// Build the component and copy it next to `next_to` (an executable or a
/// folder), or by default into the `debug` and `release` folders of the
/// workspace's build folder.
pub fn run(root: &Path, next_to: Option<&Path>) -> ExitCode {
    if !cfg!(windows) {
        eprintln!("error: the camera component is a Windows DLL; build it on Windows");
        return ExitCode::FAILURE;
    }
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let workspace_build = match build_folder(root, &cargo) {
        Ok(folder) => folder,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::FAILURE;
        }
    };
    let destinations = match destinations(&workspace_build, next_to) {
        Ok(destinations) => destinations,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::FAILURE;
        }
    };
    let target_dir = workspace_build.join(OWN_DIR);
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

/// Build Open Record for release with its camera component, and copy both
/// into `folder`, which is made if needed: a copy of the program alone has
/// no virtual camera to install.
pub fn app(root: &Path, folder: &Path) -> ExitCode {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    match build_app(root, &cargo, folder) {
        Ok(program) => println!("copied {} into {}", program, folder.display()),
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::FAILURE;
        }
    }
    if cfg!(windows) {
        run(root, Some(folder))
    } else {
        ExitCode::SUCCESS
    }
}

fn build_app(root: &Path, cargo: &std::ffi::OsStr, folder: &Path) -> Result<String, String> {
    let program = format!("openrecord{}", std::env::consts::EXE_SUFFIX);
    let status = Command::new(cargo)
        .current_dir(root)
        .args(["build", "--locked", "-p", APP, "--release"])
        .status()
        .map_err(|error| format!("cannot run cargo: {error}"))?;
    if !status.success() {
        return Err(format!("building {APP} failed ({status})"));
    }
    let built = build_folder(root, cargo)?.join("release").join(&program);
    fs::create_dir_all(folder)
        .and_then(|()| fs::copy(&built, folder.join(&program)))
        .map_err(|error| format!("cannot copy {program} into {}: {error}", folder.display()))?;
    Ok(program)
}

/// The workspace's build folder, as cargo resolves it.
fn build_folder(root: &Path, cargo: &std::ffi::OsStr) -> Result<PathBuf, String> {
    let output = Command::new(cargo)
        .current_dir(root)
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .output()
        .map_err(|error| format!("cannot run cargo metadata: {error}"))?;
    if !output.status.success() {
        return Err(format!("cargo metadata failed ({})", output.status));
    }
    target_directory(&output.stdout)
}

/// The `target_directory` of `cargo metadata`'s output.
fn target_directory(metadata: &[u8]) -> Result<PathBuf, String> {
    let metadata: serde_json::Value = serde_json::from_slice(metadata)
        .map_err(|error| format!("cargo metadata gave unreadable output: {error}"))?;
    metadata["target_directory"]
        .as_str()
        .map(PathBuf::from)
        .ok_or_else(|| "cargo metadata gave no target_directory".to_owned())
}

/// The folders the DLL goes to: the folder `next_to` names or holds, or
/// whichever of `debug` and `release` exist in `build`.
fn destinations(build: &Path, next_to: Option<&Path>) -> Result<Vec<PathBuf>, String> {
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
        .map(|profile| build.join(profile))
        .filter(|dir| dir.is_dir())
        .collect();
    if dirs.is_empty() {
        return Err(format!(
            "neither debug nor release exists in {}: build Open Record first, \
             or pass --next-to <executable or folder>",
            build.display()
        ));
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
    fn the_build_folder_is_the_one_cargo_reports() {
        let metadata = br#"{"packages":[],"target_directory":"D:\\builds\\or"}"#;
        assert_eq!(
            target_directory(metadata).unwrap(),
            PathBuf::from("D:\\builds\\or")
        );
        assert!(target_directory(b"{}").is_err());
        assert!(target_directory(b"not json").is_err());
        // The workspace's own: the folder this test was built in holds it.
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let build = build_folder(root, &cargo).unwrap();
        let test_exe = std::env::current_exe().unwrap();
        assert!(
            test_exe.starts_with(&build),
            "{} in {}",
            test_exe.display(),
            build.display()
        );
    }

    #[test]
    fn by_default_the_dll_goes_into_the_built_profiles() {
        let scratch = Scratch::new("profiles");
        assert!(destinations(&scratch.0, None).is_err());
        let debug = scratch.0.join("debug");
        fs::create_dir_all(&debug).unwrap();
        assert_eq!(
            destinations(&scratch.0, None).unwrap(),
            std::slice::from_ref(&debug)
        );
        let release = scratch.0.join("release");
        fs::create_dir_all(&release).unwrap();
        assert_eq!(destinations(&scratch.0, None).unwrap(), [debug, release]);
    }
}
