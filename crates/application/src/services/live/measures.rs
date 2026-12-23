//! What a stream of several canvases measures: the health of every
//! canvas's stream together, and what each would upload (ADR-0276).

use openrecord_domain::ids::{CanvasId, DestinationId};
use openrecord_domain::stream::Destination;

use super::delay::plan::StreamedDestination;
use super::delay::InstantDelay;
use super::{live_health, platform_cap, LiveService};
use crate::ports::live::LiveHealth;
use crate::services::delay_multistream::Exposure;
use crate::services::destinations::StreamProfiles;

impl LiveService {
    /// The health of the program's stream and of the ones beside it, one
    /// count for all; `None` when none streams.
    pub(super) fn health_of_all(&self) -> Option<LiveHealth> {
        let beside = self
            .canvases
            .as_ref()
            .map_or_else(Vec::new, |canvases| canvases.healths());
        self.outputs
            .stream_health()
            .into_iter()
            .chain(beside)
            .map(live_health)
            .reduce(|all, one| LiveHealth {
                frames_lost: all.frames_lost + one.frames_lost,
                packets_left_out: all.packets_left_out + one.packets_left_out,
                time_jumps: all.time_jumps + one.time_jumps,
                drift_episodes: all.drift_episodes + one.drift_episodes,
            })
    }

    /// Whether a start now would send every channel of `enabled` the
    /// program: a delay holds one of them back, or this build has no
    /// other canvas.
    pub(super) fn all_on_program(&self, enabled: &[Destination]) -> bool {
        let streamed: Vec<StreamedDestination> = enabled
            .iter()
            .map(|one| StreamedDestination {
                destination: one.id,
                exposure: Exposure::of_platform(&one.platform),
                relay: false,
            })
            .collect();
        let delayed = |delay: &InstantDelay| delay.would_delay(&streamed);
        self.canvases.is_none() || self.delay.as_deref().is_some_and(delayed)
    }

    /// The canvas beside the program each of `enabled` would stream at a
    /// start now; `None` for the program's.
    pub(super) fn beside(&self, enabled: &[Destination]) -> Vec<Option<CanvasId>> {
        let ids: Vec<DestinationId> = enabled.iter().map(|one| one.id).collect();
        let Some(canvases) = &self.canvases else {
            return vec![None; ids.len()];
        };
        let profiles = self.destinations.enabled_profiles().unwrap_or_default();
        canvases.beside(&ids, &StreamProfiles::new(profiles))
    }

    /// The video bitrate of the encoder each of `enabled` shares with the
    /// others of its canvas in `beside`; `None` for the program's. A
    /// channel that `chosen` gives a bitrate of its own shares none.
    pub(super) fn shared_beside(
        &self,
        enabled: &[Destination],
        chosen: &[Option<u32>],
        beside: &[Option<CanvasId>],
    ) -> Vec<Option<u32>> {
        beside
            .iter()
            .map(|&canvas| {
                let shared = enabled.iter().zip(chosen).zip(beside);
                let cap = shared
                    .filter(|((_, chosen), other)| chosen.is_none() && **other == canvas)
                    .filter_map(|((one, _), _)| platform_cap(std::iter::once(&one.platform)))
                    .min();
                self.canvases.as_ref()?.shared_kbps(canvas?, cap)
            })
            .collect()
    }
}
