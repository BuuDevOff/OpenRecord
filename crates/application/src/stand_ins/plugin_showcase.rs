//! A shop window in memory (ADR-0453): a refresh gives what the test set,
//! and each is counted.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::ports::plugin_showcase::{
    PluginShowcasePort, Showcase, ShowcaseError, ShowcasePicture,
};

#[derive(Debug, Default)]
struct State {
    kept: Option<Showcase>,
    answer: Option<Showcase>,
    pictures: BTreeMap<ShowcasePicture, Vec<u8>>,
    refreshes: usize,
}

/// A shop window that answers what it was told; offline until then.
#[derive(Debug, Default)]
pub struct InMemoryPluginShowcase {
    state: Mutex<State>,
}

impl InMemoryPluginShowcase {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keep `showcase` as the one last read.
    pub fn set(&self, showcase: Showcase) {
        self.state().kept = Some(showcase);
    }

    /// Have every refresh give `showcase`.
    pub fn answer(&self, showcase: Showcase) {
        self.state().answer = Some(showcase);
    }

    /// Have the file of `picture` be `bytes`.
    pub fn draw(&self, picture: ShowcasePicture, bytes: Vec<u8>) {
        self.state().pictures.insert(picture, bytes);
    }

    /// How many times it was read again.
    #[must_use]
    pub fn refreshes(&self) -> usize {
        self.state().refreshes
    }
}

impl PluginShowcasePort for InMemoryPluginShowcase {
    fn showcase(&self) -> Option<Showcase> {
        self.state().kept.clone()
    }

    fn refresh(&self) -> Result<(), ShowcaseError> {
        let mut state = self.state();
        state.refreshes += 1;
        state.kept = Some(state.answer.clone().ok_or(ShowcaseError::Offline)?);
        Ok(())
    }

    fn picture(&self, picture: &ShowcasePicture) -> Option<Vec<u8>> {
        self.state().pictures.get(picture).cloned()
    }
}
