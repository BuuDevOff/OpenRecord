//! Whether this copy of Open Record is the one of the Microsoft Store, an
//! MSIX package (ADR-0472).
//!
//! The same program is in every Windows download. Started from its package it
//! has an identity Windows gives it; what depends on that is asked here: the
//! Store updates it, no administrator may be asked for anything, and the
//! start with Windows is a task the package declares.

#[cfg(windows)]
mod win32;

/// Whether this process runs from an MSIX package. The answer never changes
/// while the process runs.
#[must_use]
pub fn is_packaged() -> bool {
    #[cfg(windows)]
    {
        win32::app_id().is_some()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// The app user model id Windows gave the package, `None` outside one.
#[cfg(windows)]
pub(crate) fn app_id() -> Option<&'static str> {
    win32::app_id()
}

/// Whether Windows started the package with the user's session, by the task
/// it declares. A packaged program is told so by its activation, not by an
/// argument.
#[must_use]
pub fn started_by_task() -> bool {
    #[cfg(windows)]
    {
        is_packaged() && win32::started_by_task()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    /// Tests run from the build folder, in no package.
    #[test]
    fn a_program_outside_a_package_has_no_identity() {
        assert!(!super::is_packaged());
        assert!(!super::started_by_task());
    }
}
