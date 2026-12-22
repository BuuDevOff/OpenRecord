//! A plugin registry in memory (ADR-0320): what a refresh and a download
//! answer is what the test set, and each call is counted.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use openrecord_domain::plugin::{PluginId, PluginVersion};

use crate::ports::plugin_registry::{PluginRegistryError, PluginRegistryPort, RegistryShelf};

/// What the registry was asked, in order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RegistryCalls {
    /// How many refreshes.
    pub refreshes: usize,
    /// Each version downloaded.
    pub downloads: Vec<(PluginId, PluginVersion)>,
}

#[derive(Debug, Default)]
struct State {
    shelf: Option<RegistryShelf>,
    answer: Option<Result<RegistryShelf, PluginRegistryError>>,
    package: Option<Result<PathBuf, PluginRegistryError>>,
    calls: RegistryCalls,
}

/// A registry that answers what it was told; offline until then.
#[derive(Debug, Default)]
pub struct InMemoryPluginRegistry {
    state: Mutex<State>,
}

impl InMemoryPluginRegistry {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keep `accepted` as the last index accepted.
    pub fn set_shelf(&self, accepted: RegistryShelf) {
        self.state().shelf = Some(accepted);
    }

    /// Have every refresh answer `answer`; an accepted one is kept.
    pub fn answer_refresh(&self, answer: Result<RegistryShelf, PluginRegistryError>) {
        self.state().answer = Some(answer);
    }

    /// Have every download give `package`.
    pub fn answer_download(&self, package: Result<PathBuf, PluginRegistryError>) {
        self.state().package = Some(package);
    }

    /// What was asked so far.
    #[must_use]
    pub fn calls(&self) -> RegistryCalls {
        self.state().calls.clone()
    }
}

impl PluginRegistryPort for InMemoryPluginRegistry {
    fn shelf(&self) -> Option<RegistryShelf> {
        self.state().shelf.clone()
    }

    fn refresh(&self) -> Result<Vec<PluginId>, PluginRegistryError> {
        let mut state = self.state();
        state.calls.refreshes += 1;
        let accepted = state
            .answer
            .clone()
            .unwrap_or(Err(PluginRegistryError::Offline))?;
        state.shelf = Some(accepted);
        Ok(Vec::new())
    }

    fn download(
        &self,
        id: &PluginId,
        version: PluginVersion,
    ) -> Result<PathBuf, PluginRegistryError> {
        let mut state = self.state();
        state.calls.downloads.push((id.clone(), version));
        state
            .package
            .clone()
            .unwrap_or(Err(PluginRegistryError::Offline))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_offline_until_told_and_keeps_the_last_shelf_accepted() {
        let registry = InMemoryPluginRegistry::default();
        let port: &dyn PluginRegistryPort = &registry;
        assert_eq!(port.shelf(), None);
        assert_eq!(port.refresh(), Err(PluginRegistryError::Offline));
        registry.answer_refresh(Ok(RegistryShelf::default()));
        assert_eq!(port.refresh(), Ok(Vec::new()));
        registry.answer_refresh(Err(PluginRegistryError::OutOfDate));
        assert_eq!(port.refresh(), Err(PluginRegistryError::OutOfDate));
        assert_eq!(port.shelf(), Some(RegistryShelf::default()));
        let id = PluginId::parse("org.example.notes").unwrap();
        let version = PluginVersion::new(1, 0, 0);
        assert_eq!(
            port.download(&id, version),
            Err(PluginRegistryError::Offline)
        );
        let calls = registry.calls();
        assert_eq!(calls.refreshes, 3);
        assert_eq!(calls.downloads, [(id, version)]);
    }
}
