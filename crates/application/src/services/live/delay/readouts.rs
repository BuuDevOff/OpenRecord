//! What the interface shows of the delay of each channel (TASK.md 17.8a,
//! 17.12a; ADR-0282, ADR-0420), and of what a delay takes to hold.

use std::time::Duration;

use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::delay::state::OutputState;
use openrecord_domain::stream::delay::StreamDelay;

use super::plan::{self, Channel, StreamedDestination};
use super::{lock, InstantDelay, Phase, AUDIO_KBPS, CHECK_FRAMES_PER_SECOND, CHECK_VIDEO_KBPS};
use crate::ports::instant_delay::{ChannelDelayReadout, ChannelDelays, DestinationDelayReadout};
use crate::ports::live::upload::RELAY_DESTINATION;
use crate::ports::packet_store::{DelaySizing, StorageEstimate};
use crate::services::delay_multistream::{Exposure, MinimumNote, ResolvedDelay};

/// The channels of the running stream.
struct OnAir {
    streamed: Vec<StreamedDestination>,
    /// What each was asked, and plays.
    plan: Vec<ResolvedDelay>,
    lanes: Vec<DestinationDelayReadout>,
}

impl OnAir {
    /// The relay, when the stream goes through one.
    fn relay(&self) -> Option<DestinationId> {
        let relay = self.streamed.iter().find(|channel| channel.relay)?;
        Some(relay.destination)
    }

    /// `channel` in this stream; `None` when it is not part of it.
    fn readout(
        &self,
        channel: &Channel,
        elsewhere: &[DestinationId],
    ) -> Option<ChannelDelayReadout> {
        let id = channel.streamed.destination;
        let lane = self.relay().filter(|_| channel.enabled).unwrap_or(id);
        let planned = self.plan.iter().find(|planned| planned.destination == lane);
        if planned.is_none() && !elsewhere.contains(&id) {
            return None;
        }
        let played = self.lanes.iter().find(|played| played.destination == lane);
        let asked = planned.map_or(StreamDelay::OFF, |planned| planned.asked);
        Some(ChannelDelayReadout {
            destination: id,
            enabled: channel.enabled,
            in_stream: true,
            asked,
            played: played.map_or(StreamDelay::OFF, |played| played.target),
            current: played.map_or(Duration::ZERO, |played| played.current),
            output: played.map_or(OutputState::Disabled, |played| played.output),
            minimum: planned.and_then(|planned| planned.note),
        })
    }
}

impl InstantDelay {
    /// The running stream's channels; `None` while none runs.
    fn on_air(&self) -> Option<OnAir> {
        if !matches!(&*lock(&self.phase), Phase::Live(_)) {
            return None;
        }
        let streamed = lock(&self.streamed).clone();
        Some(OnAir {
            plan: self.in_force(&streamed).delays,
            streamed,
            lanes: self.streamed_readouts(),
        })
    }

    /// Every channel with its delay. Settings that cannot be read list
    /// none.
    pub(super) fn channel_delays(&self) -> ChannelDelays {
        let (Ok(settings), Ok(saved)) = (self.settings(), self.plan_settings()) else {
            return ChannelDelays::default();
        };
        let channels = self.known(&saved).unwrap_or_default();
        let on_air = self.on_air();
        let elsewhere = lock(&self.on_air).clone();
        let relayed = match &on_air {
            Some(stream) => stream.relay().is_some(),
            None => self.relays().unwrap_or(false),
        };
        let mut next = plan::next_stream(&settings, &saved, &channels);
        if relayed && on_air.is_none() {
            // The relay's one delay, whatever each was asked.
            let relay = StreamedDestination {
                destination: RELAY_DESTINATION,
                exposure: Exposure::Public,
                relay: true,
            };
            let all = plan::resolve(&settings, &saved, &[relay]);
            for (channel, planned) in channels.iter().zip(&mut next) {
                if channel.enabled {
                    planned.target = plan::longest(&all);
                    planned.note = all.delays.first().and_then(|relay| relay.note);
                }
            }
        }
        ChannelDelays {
            separate: saved.per_destination,
            relayed,
            channels: channels
                .iter()
                .zip(next)
                .map(|(channel, planned)| {
                    on_air
                        .as_ref()
                        .and_then(|stream| stream.readout(channel, &elsewhere))
                        .unwrap_or(ChannelDelayReadout {
                            destination: planned.destination,
                            enabled: channel.enabled,
                            in_stream: false,
                            asked: planned.asked,
                            played: planned.target,
                            current: Duration::ZERO,
                            output: OutputState::Disabled,
                            minimum: planned.note,
                        })
                })
                .collect(),
        }
    }

    /// The delay `destination` would play if `delay` were set for it alone.
    pub(super) fn played_by(&self, destination: DestinationId, delay: StreamDelay) -> StreamDelay {
        let (Ok(settings), Ok(saved)) = (self.settings(), self.plan_settings()) else {
            return delay;
        };
        let channels = self.known(&saved).unwrap_or_default();
        let Some(channel) = channels
            .iter()
            .find(|channel| channel.streamed.destination == destination)
        else {
            return delay;
        };
        plan::with_own_delay(&settings, &saved, &channels, destination, delay)
            .map_or(delay, |own| {
                plan::longest(&plan::resolve(&settings, &own, &[channel.streamed]))
            })
    }

    /// What each destination of the running stream plays.
    pub(super) fn streamed_readouts(&self) -> Vec<DestinationDelayReadout> {
        let lanes = match &*lock(&self.phase) {
            Phase::Live(stream) => stream
                .running
                .as_ref()
                .map_or_default(|running| lock(&running.shared.lanes).clone()),
            Phase::Idle | Phase::Starting(_) => Vec::new(),
        };
        let Some(plan) = lock(&self.plan).clone() else {
            return lanes;
        };
        plan.delays
            .iter()
            .map(|resolved| {
                let below_minimum = match resolved.note {
                    Some(MinimumNote::BelowMinimum { minimum }) => Some(minimum),
                    Some(MinimumNote::Raised { .. }) | None => None,
                };
                let lane = lanes
                    .iter()
                    .find(|lane| lane.destination == resolved.destination);
                match lane {
                    Some(lane) => DestinationDelayReadout {
                        below_minimum,
                        ..*lane
                    },
                    // A destination at 0 streams live; one with a delay and
                    // no lane does not stream.
                    None => DestinationDelayReadout {
                        destination: resolved.destination,
                        target: resolved.target,
                        current: Duration::ZERO,
                        output: if resolved.target.is_off() {
                            OutputState::Disabled
                        } else {
                            OutputState::Failed
                        },
                        below_minimum,
                    },
                }
            })
            .collect()
    }

    /// What holding `delay` would take, by the settings saved now.
    pub(super) fn estimated(&self, delay: StreamDelay) -> Option<StorageEstimate> {
        if delay.is_off() {
            return None;
        }
        // The highest rate the saved encoder settings let a stream reach,
        // or the highest one the platforms take.
        let video_kbps = self
            .preferences
            .output_video()
            .ok()
            .flatten()
            .map_or(CHECK_VIDEO_KBPS, |video| {
                video.peak_kbps.max(video.bitrate_kbps)
            })
            .min(CHECK_VIDEO_KBPS);
        self.media.storage.estimate(&DelaySizing {
            delay,
            video_kbps,
            audio_kbps: AUDIO_KBPS,
            frames_per_second: CHECK_FRAMES_PER_SECOND,
        })
    }
}
