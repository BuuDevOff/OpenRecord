//! A settings archive for a session that keeps its settings in memory.

use std::path::Path;

use crate::ports::settings_archive::{
    ExportReport, ImportPreview, PendingSettings, Scheduled, SettingsArchive, SettingsArchiveError,
};

/// What [`UnavailableSettingsArchive`] says it cannot do.
const REASON: &str = "Settings are not saved in this session, so they cannot be exported, \
                      imported or reset.";

/// Refuses every call: the session has no settings folder, or keeps its
/// settings in memory.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnavailableSettingsArchive;

impl SettingsArchive for UnavailableSettingsArchive {
    fn export(&self, _to: &Path) -> Result<ExportReport, SettingsArchiveError> {
        Err(SettingsArchiveError::Unavailable)
    }

    fn check_import(&self, _from: &Path) -> Result<ImportPreview, SettingsArchiveError> {
        Err(SettingsArchiveError::Unavailable)
    }

    fn schedule(&self, _request: &PendingSettings) -> Result<(), SettingsArchiveError> {
        Err(SettingsArchiveError::Unavailable)
    }

    fn scheduled(&self) -> Result<Option<Scheduled>, SettingsArchiveError> {
        Ok(None)
    }

    fn cancel(&self) -> Result<(), SettingsArchiveError> {
        Ok(())
    }

    fn unavailable_reason(&self) -> Option<&'static str> {
        Some(REASON)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_with_a_reason_and_has_nothing_waiting() {
        let archive = UnavailableSettingsArchive;
        assert!(archive.unavailable_reason().is_some());
        assert_eq!(
            archive.export(Path::new("settings.json")),
            Err(SettingsArchiveError::Unavailable)
        );
        assert_eq!(
            archive.check_import(Path::new("settings.json")),
            Err(SettingsArchiveError::Unavailable)
        );
        assert_eq!(
            archive.schedule(&PendingSettings::Reset(Vec::new())),
            Err(SettingsArchiveError::Unavailable)
        );
        assert_eq!(archive.scheduled(), Ok(None));
        assert_eq!(archive.cancel(), Ok(()));
    }
}
