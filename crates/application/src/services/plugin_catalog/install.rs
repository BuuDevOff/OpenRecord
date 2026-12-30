//! Installing, updating and replacing a plugin from its files
//! (ADR-0290): what the user is shown first, then the install itself.
//!
//! [`PluginCatalog::plan_install`] has the host check the package where
//! it is and write nothing, then says what installing it would do to the
//! plugin of the same identifier, if one is installed. The user reads the
//! plan and answers. [`PluginCatalog::install_planned`] then has the host
//! check and stage the package again and installs it only when it is still
//! the one shown: a package changed in between is refused, not installed
//! with an answer given for another.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use openrecord_domain::plugin::{Capability, PluginId, PluginVersion};
use thiserror::Error;

use super::PluginCatalog;
use crate::ports::plugin_host::{
    InstalledPlugin, PackageInspection, PluginHostError, PluginStatus, PluginTrust,
};

/// What installing a package does to what is installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallChange {
    /// No plugin with its identifier is installed.
    New,
    /// It replaces the older version `from`, kept to go back to.
    Update {
        /// The version installed now.
        from: PluginVersion,
    },
    /// The same version is installed: its files are replaced.
    Repair,
    /// It replaces the newer version `from`, kept to go back to.
    Older {
        /// The version installed now.
        from: PluginVersion,
    },
}

/// A package the host accepts, and what installing it would do. Nothing
/// was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedInstall {
    /// Where the package is: what the user picked.
    pub package: PathBuf,
    /// What the host read in it.
    pub shown: PackageInspection,
    /// What it does to what is installed.
    pub change: InstallChange,
    /// The capabilities the installed version did not ask for; empty for
    /// a new plugin, whose capabilities are all new.
    pub added: Vec<Capability>,
    /// Whether the installed version is on: it is stopped first, and the
    /// new one is started.
    pub restarts: bool,
    /// Whether the user was warned that nobody vouches for the package and
    /// takes it all the same (ADR-0448). False until they say so.
    pub accepted: bool,
}

/// Why a package is not offered for installation.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PlanError {
    /// The host refused the package, or could not read what is installed.
    #[error(transparent)]
    Host(#[from] PluginHostError),
    /// The user asked to update one plugin and picked another's package.
    #[error("The package holds another plugin.")]
    OtherPlugin {
        /// The name of the plugin picked.
        name: String,
    },
}

impl PluginCatalog {
    /// Whom the user trusts to sign plugins, and whether a registry is
    /// set up. Reads nothing from the disk.
    #[must_use]
    pub fn trust(&self) -> PluginTrust {
        self.host.trust()
    }

    /// Have the host check `package`, a package in one file, a package's
    /// folder or its manifest file, and say what installing it would do.
    /// Writes nothing. With `only`, a package of any other plugin is refused.
    pub fn plan_install(
        &self,
        package: &Path,
        only: Option<&PluginId>,
    ) -> Result<PlannedInstall, PlanError> {
        let shown = self.host.inspect(package)?;
        self.check(&shown.manifest)?;
        if only.is_some_and(|only| shown.manifest.id != *only) {
            return Err(PlanError::OtherPlugin {
                name: shown.manifest.name,
            });
        }
        let installed = self.host.installed()?;
        let current = installed
            .iter()
            .find(|plugin| plugin.manifest.id == shown.manifest.id);
        let (change, added, restarts) = match current {
            None => (InstallChange::New, Vec::new(), false),
            Some(current) => {
                let from = current.manifest.version;
                let change = match shown.manifest.version.cmp(&from) {
                    Ordering::Greater => InstallChange::Update { from },
                    Ordering::Equal => InstallChange::Repair,
                    Ordering::Less => InstallChange::Older { from },
                };
                (
                    change,
                    shown.manifest.added_since(&current.manifest),
                    is_on(current.status),
                )
            }
        };
        Ok(PlannedInstall {
            package: package.to_path_buf(),
            shown,
            change,
            added,
            restarts,
            accepted: false,
        })
    }

    /// Install `plan`'s package with every capability it asks for, which
    /// the user was shown and allowed. One nobody
    /// vouches for is refused unless the plan is `accepted`. The host checks the package again
    /// and copies it: [`PluginHostError::Damaged`] when it is no longer
    /// the one shown, or no longer there, and nothing is installed. A new
    /// plugin stays off; one that was on is stopped first and started
    /// again.
    pub fn install_planned(
        &self,
        plan: &PlannedInstall,
    ) -> Result<InstalledPlugin, PluginHostError> {
        let mut review = self.review(&plan.package).map_err(|error| match error {
            // It was a plugin when it was shown: its files went, such as
            // with the drive that held them.
            PluginHostError::Invalid => PluginHostError::Damaged,
            other => other,
        })?;
        let staged = review.staged;
        // The digest too: another package can show the same manifest, signed
        // by the same key, and hold other files.
        if review.digest != plan.shown.digest
            || review.manifest != plan.shown.manifest
            || review.signature != plan.shown.signature
        {
            self.host.discard(staged);
            return Err(PluginHostError::Damaged);
        }
        review.accepted = plan.accepted;
        let granted = plan.shown.manifest.capabilities.clone();
        let installed = self.install(review, &granted);
        if installed.is_err() {
            self.host.discard(staged);
        }
        installed
    }
}

/// Whether a plugin runs, or is about to: starting, running, or waiting
/// for its next restart.
#[must_use]
pub const fn is_on(status: PluginStatus) -> bool {
    matches!(
        status,
        PluginStatus::Starting | PluginStatus::Running | PluginStatus::Faulted { .. }
    )
}

#[cfg(test)]
#[path = "install_tests.rs"]
mod tests;
