//! Open Record — persistence adapters.
//!
//! Stores versioned settings (atomic writes, migrations, backup, reset),
//! credentials (OS keystore: DPAPI, Secret Service / libsecret, Keychain)
//! and the recording library index.
//!
//! See `TASK.md` section 3 (Settings) and section 8 (library).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Placeholder for the storage facade.
#[derive(Debug, Default)]
pub struct Storage;
