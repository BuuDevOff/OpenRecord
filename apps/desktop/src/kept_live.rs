//! Sources kept live past Instant Delay in the shipped app (TASK.md 17.9b;
//! ADR-0243, ADR-0302): which ones the saved choice keeps for the channels
//! a stream may delay, the engine's mixes split for them while a program
//! runs, and the codecs that mix them in.
//!
//! Read once, when the program's sound is planned: a choice changed while
//! it runs waits for the next one. Anything that does not hold (the
//! Competitive profile, a warning not answered or answered for other
//! inputs, settings that cannot be read) keeps every source delayed.

use std::sync::{Arc, Mutex, PoisonError, Weak};

use openrecord_application::ports::destinations::DestinationRepository;
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::services::audio_plan::live_split::KeptByDestination;
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::services::delay_live_audio::{
    DestinationAudio, LiveChoice, LiveRefusal, LiveSplit,
};
use openrecord_application::services::delay_multistream::Exposure;
use openrecord_application::services::live::delay::plan::{resolve, StreamedDestination};
use openrecord_domain::audio_routing::RoutingDocument;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::delay::StreamDelay;
use tracing::{info, warn};

/// The saved choice of sources kept live, over the enabled channels.
pub struct KeptSources {
    preferences: Arc<dyn PreferencesStore>,
    destinations: Arc<dyn DestinationRepository>,
    /// The split the engine makes now, while a program uses it.
    held: Mutex<Weak<Split>>,
}

impl std::fmt::Debug for KeptSources {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeptSources").finish_non_exhaustive()
    }
}

/// The engine's mixes split for one program or more; whole again once the
/// last lets go of it.
#[derive(Debug)]
pub struct Split {
    routing: Arc<AudioRoutingService>,
    kept: Vec<KeptByDestination>,
}

impl Drop for Split {
    fn drop(&mut self) {
        // Another choice may have taken its place already.
        if self.routing.kept_live() == self.kept {
            if let Err(error) = self.routing.keep_live(Vec::new()) {
                warn!(%error, "the mixes split for sources kept live stayed split");
            }
        }
    }
}

impl KeptSources {
    /// The choice of `preferences` for the channels of `destinations`.
    #[must_use]
    pub fn new(
        preferences: Arc<dyn PreferencesStore>,
        destinations: Arc<dyn DestinationRepository>,
    ) -> Self {
        Self {
            preferences,
            destinations,
            held: Mutex::new(Weak::new()),
        }
    }

    /// The delay each enabled channel would play; a channel's delay may
    /// still change, its mixes do not.
    fn delays(&self) -> Option<Vec<(DestinationId, StreamDelay)>> {
        let settings = self
            .preferences
            .delay_preferences()
            .ok()?
            .unwrap_or_default();
        let plan = self.preferences.delay_plan().ok()?.unwrap_or_default();
        let streamed: Vec<StreamedDestination> = self
            .destinations
            .list()
            .ok()?
            .iter()
            .filter(|destination| destination.enabled)
            .map(|destination| StreamedDestination {
                destination: destination.id,
                exposure: Exposure::of_platform(&destination.platform),
                relay: false,
            })
            .collect();
        Some(
            resolve(&settings, &plan, &streamed)
                .delays
                .iter()
                .map(|planned| (planned.destination, planned.target))
                .collect(),
        )
    }

    /// The channels that keep sources live over `document`, each with its
    /// split; none when nothing may be kept live.
    #[must_use]
    pub fn splits(&self, document: &RoutingDocument) -> Vec<(DestinationId, LiveSplit)> {
        let read = || {
            let live = self.preferences.delay_live().ok()??;
            let policy = self.preferences.delay_policy().ok()?.unwrap_or_default();
            Some((live, policy.profile, self.delays()?))
        };
        let Some((live, profile, delays)) = read() else {
            return Vec::new();
        };
        match LiveChoice::resolve_saved(&live, document, profile, &delays) {
            Ok(plan) => plan
                .destinations
                .into_iter()
                .filter_map(|(destination, audio)| match audio {
                    DestinationAudio::Split(split) => Some((destination, split)),
                    DestinationAudio::NotDelayed | DestinationAudio::AllDelayed => None,
                })
                .collect(),
            Err(LiveRefusal::CompetitiveProfile) => Vec::new(),
            Err(refusal) => {
                info!(%refusal, "every source is delayed");
                Vec::new()
            }
        }
    }

    /// Have the engine of `routing` make the parts of `splits`, until the
    /// last holder of what is returned lets go; `None` when it refuses.
    pub fn split(
        &self,
        routing: &Arc<AudioRoutingService>,
        splits: &[(DestinationId, LiveSplit)],
    ) -> Option<Arc<Split>> {
        let kept: Vec<KeptByDestination> = splits
            .iter()
            .map(|(destination, split)| KeptByDestination::of(*destination, split))
            .collect();
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        // Every canvas plans its own sound: they share one split.
        if let Some(split) = held.upgrade().filter(|split| split.kept == kept) {
            return Some(split);
        }
        if let Err(error) = routing.keep_live(kept.clone()) {
            warn!(%error, "the engine cannot split the mixes: every source is delayed");
            return None;
        }
        info!(
            channels = kept.len(),
            "sources are kept live past the delay"
        );
        let split = Arc::new(Split {
            routing: Arc::clone(routing),
            kept,
        });
        *held = Arc::downgrade(&split);
        Some(split)
    }
}

/// The codecs of a track mixed as `config` encodes.
#[cfg(any(windows, target_os = "macos"))]
pub fn codecs(
    config: openrecord_application::ports::encoding::AudioEncoderConfig,
) -> openrecord_application::services::delay_live_audio::kept_lane::LiveCodecs {
    use openrecord_application::ports::live_audio::LiveMixCodecs;
    use openrecord_audio_codecs::live_mix::AacMixCodecs;

    Arc::new(move |record: &[u8]| {
        AacMixCodecs::new(config, record).map(|codecs| Box::new(codecs) as Box<dyn LiveMixCodecs>)
    })
}

/// No AAC decoder on Linux: nothing is mixed in.
#[cfg(not(any(windows, target_os = "macos")))]
pub fn codecs(
    _config: openrecord_application::ports::encoding::AudioEncoderConfig,
) -> openrecord_application::services::delay_live_audio::kept_lane::LiveCodecs {
    use openrecord_application::ports::live_audio::LiveAudioError;

    Arc::new(|_: &[u8]| {
        Err(LiveAudioError::Open(
            "no AAC codec on this system".to_owned(),
        ))
    })
}

#[cfg(test)]
#[path = "kept_live_tests.rs"]
mod tests;
