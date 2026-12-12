//! Minimal view of `cargo metadata --no-deps` output.

use std::path::Path;
use std::process::Command;

use serde::Deserialize;
use thiserror::Error;

/// A workspace member and its declared dependencies.
#[derive(Debug, Clone, Deserialize)]
pub struct Package {
    /// Package name, e.g. `openrecord-domain`.
    pub name: String,
    /// Every declared dependency, across all kinds and targets.
    pub dependencies: Vec<Dependency>,
}

/// One declared dependency of a [`Package`].
#[derive(Debug, Clone, Deserialize)]
pub struct Dependency {
    /// Package name of the dependency (the real name, even if renamed).
    pub name: String,
    /// `None` for normal dependencies, `"dev"` or `"build"` otherwise.
    pub kind: Option<String>,
}

impl Dependency {
    /// Dev-dependencies never reach a shipped binary.
    pub fn is_dev(&self) -> bool {
        self.kind.as_deref() == Some("dev")
    }
}

#[derive(Debug, Deserialize)]
struct Metadata {
    packages: Vec<Package>,
}

/// Errors raised while reading workspace metadata.
#[derive(Debug, Error)]
pub enum MetadataError {
    /// `cargo` could not be started.
    #[error("failed to run cargo metadata: {0}")]
    Spawn(#[from] std::io::Error),
    /// `cargo metadata` exited with an error.
    #[error("cargo metadata failed: {0}")]
    Cargo(String),
    /// The output was not the expected JSON.
    #[error("unexpected cargo metadata output: {0}")]
    Parse(#[from] serde_json::Error),
}

/// Load the workspace members of the manifest at `manifest_path`.
pub fn load_workspace(manifest_path: &Path) -> Result<Vec<Package>, MetadataError> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--manifest-path",
        ])
        .arg(manifest_path)
        .output()?;
    if !output.status.success() {
        return Err(MetadataError::Cargo(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ));
    }
    let metadata: Metadata = serde_json::from_slice(&output.stdout)?;
    Ok(metadata.packages)
}
