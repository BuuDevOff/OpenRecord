//! What the plugins of the app hear of the sounds of the mixer (ADR-0459).
//!
//! The plugins start before, after or without the audio engine: they listen
//! to one analyser, which looks for the engine each time it opens a sound.

use std::sync::{Arc, OnceLock, PoisonError, RwLock};

use openrecord_application::ports::sound_analysis::SoundAnalysis;
use openrecord_audio::analysis::{Mixer, SoundAnalyser};

type FindMixer = Box<dyn Fn() -> Option<Mixer> + Send + Sync>;

static MIXER: RwLock<Option<FindMixer>> = RwLock::new(None);

fn mixer() -> Option<Mixer> {
    let find = MIXER.read().unwrap_or_else(PoisonError::into_inner);
    find.as_ref()?()
}

/// The analysis of the app's sounds. Starts nothing.
pub(crate) fn shared() -> Arc<dyn SoundAnalysis> {
    static ANALYSER: OnceLock<Arc<SoundAnalyser>> = OnceLock::new();
    let analyser = ANALYSER.get_or_init(|| Arc::new(SoundAnalyser::new(mixer)));
    Arc::clone(analyser) as Arc<dyn SoundAnalysis>
}

/// Listen to the mixer `find` gives from now on.
pub(crate) fn follow(find: impl Fn() -> Option<Mixer> + Send + Sync + 'static) {
    *MIXER.write().unwrap_or_else(PoisonError::into_inner) = Some(Box::new(find));
}

#[cfg(test)]
#[path = "plugin_analysis_tests.rs"]
mod tests;
