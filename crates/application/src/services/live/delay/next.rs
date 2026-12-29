//! The delay the next stream starts with, set while none runs (TASK.md
//! 17.10a, 17.12a; ADR-0258, ADR-0420): one for every channel, or that of
//! one channel. It is saved after the large-drop question and the storage
//! check, and nothing is made.

use std::sync::Arc;

use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::delay::StreamDelay;
use tracing::warn;

use super::plan::{self, Channel, StreamedDestination};
use super::{
    lock, InstantDelay, AUDIO_KBPS, CHANNEL_GONE, CHECK_FRAMES_PER_SECOND, CHECK_VIDEO_KBPS,
    NOT_SAVED, ONE_DELAY_THROUGH_RELAY, TOO_MANY_DELAYS,
};
use crate::ports::instant_delay::DelayCommandError;
use crate::ports::packet_store::DelaySizing;
use crate::ports::preferences::{is_large_drop, DelayPlanPreferences, DelayPreferences};
use crate::services::delay_multistream::Exposure;
use crate::services::live::relay::UploadService;
use crate::services::live::RELAY_UNREADABLE;

/// A refusal in `words`.
pub(super) fn refused(words: &str) -> DelayCommandError {
    DelayCommandError::Refused(words.to_owned())
}

impl InstantDelay {
    /// Go Live sends to the relay `upload` keeps when one is on: a relay
    /// has one delay for all its channels.
    pub fn relayed_by(&self, upload: Arc<UploadService>) {
        *lock(&self.upload) = Some(upload);
    }

    /// Whether the next stream goes through a relay.
    pub(super) fn relays(&self) -> Result<bool, String> {
        let Some(upload) = lock(&self.upload).clone() else {
            return Ok(false);
        };
        upload
            .settings()
            .map(|settings| settings.active_relay().is_some())
            .map_err(|_| {
                warn!("the relay settings could not be read");
                RELAY_UNREADABLE.to_owned()
            })
    }

    /// Every channel the user has, in order. Without the list
    /// ([`Self::with_channels`]), those of the running stream and those
    /// `plan` keeps a delay for.
    pub(super) fn known(&self, plan: &DelayPlanPreferences) -> Result<Vec<Channel>, String> {
        let Some(channels) = &self.channels else {
            let mut streamed = lock(&self.streamed).clone();
            for setting in &plan.destinations {
                if streamed
                    .iter()
                    .all(|known| known.destination != setting.destination)
                {
                    streamed.push(StreamedDestination {
                        destination: setting.destination,
                        exposure: Exposure::Public,
                        relay: false,
                    });
                }
            }
            let on = |streamed| Channel {
                streamed,
                enabled: true,
            };
            return Ok(streamed.into_iter().map(on).collect());
        };
        let listed = channels.list().map_err(|_| {
            // The error may name the file: never logged.
            warn!("the channels could not be read");
            NOT_SAVED.to_owned()
        })?;
        Ok(listed
            .iter()
            .map(|channel| Channel {
                streamed: StreamedDestination {
                    destination: channel.id,
                    exposure: Exposure::of_platform(&channel.platform),
                    relay: false,
                },
                enabled: channel.enabled,
            })
            .collect())
    }

    /// Whether the storage for `delay` could be made for a stream whose
    /// rates are not known yet.
    fn check_next(&self, delay: StreamDelay) -> Result<(), DelayCommandError> {
        self.media
            .storage
            .check(&DelaySizing {
                delay,
                video_kbps: CHECK_VIDEO_KBPS,
                audio_kbps: AUDIO_KBPS,
                frames_per_second: CHECK_FRAMES_PER_SECOND,
            })
            .map_err(DelayCommandError::Refused)
    }

    /// Save `target` as the delay of every channel, after the large-drop
    /// question and the storage check. It ends the separate delays.
    pub(super) fn set_target(
        &self,
        target: StreamDelay,
        confirmed: bool,
    ) -> Result<(), DelayCommandError> {
        let settings = self.settings().map_err(DelayCommandError::Refused)?;
        let plan = self.plan_settings().map_err(DelayCommandError::Refused)?;
        if settings.target == target && !plan.per_destination {
            return Ok(());
        }
        if settings.confirm_large_drop
            && !confirmed
            && self.drops_a_lot(&settings, &plan, target)?
        {
            return Err(DelayCommandError::NeedsConfirmation);
        }
        if !target.is_off() {
            self.check_next(target)?;
        }
        self.save_for_all(target)
    }

    /// Whether `target` for every channel is a large drop from what they
    /// are set to: for any of them while each has its own.
    fn drops_a_lot(
        &self,
        settings: &DelayPreferences,
        plan: &DelayPlanPreferences,
        target: StreamDelay,
    ) -> Result<bool, DelayCommandError> {
        if !plan.per_destination {
            return Ok(is_large_drop(settings.target, target));
        }
        let channels = self.known(plan).map_err(DelayCommandError::Refused)?;
        let before = plan::next_stream(settings, plan, &channels);
        let shared = DelayPreferences {
            target,
            ..settings.clone()
        };
        let together = DelayPlanPreferences {
            per_destination: false,
            ..plan.clone()
        };
        let after = plan::next_stream(&shared, &together, &channels);
        Ok(before
            .iter()
            .zip(&after)
            .any(|(before, after)| is_large_drop(before.target, after.target)))
    }

    /// Save `target` as the one delay of every channel, then end their
    /// separate delays: when the second save fails, they stay in force.
    /// Read again just before: Settings may have saved since.
    pub(super) fn save_for_all(&self, target: StreamDelay) -> Result<(), DelayCommandError> {
        let mut settings = self.settings().map_err(DelayCommandError::Refused)?;
        if settings.target != target {
            settings.target = target;
            self.preferences
                .save_delay_preferences(&settings)
                .map_err(|_| {
                    // The error may name the preferences file: never logged.
                    warn!("the delay could not be saved");
                    refused(NOT_SAVED)
                })?;
        }
        let mut plan = self.plan_settings().map_err(DelayCommandError::Refused)?;
        if plan.per_destination {
            plan.per_destination = false;
            self.save_plan(&plan)?;
        }
        Ok(())
    }

    fn save_plan(&self, plan: &DelayPlanPreferences) -> Result<(), DelayCommandError> {
        self.preferences.save_delay_plan(plan).map_err(|_| {
            // The error may name the preferences file: never logged.
            warn!("the delay of each channel could not be saved");
            refused(NOT_SAVED)
        })
    }

    /// `plan` with `delay` for `destination` alone, every channel having
    /// its own ([`plan::with_own_delay`]).
    pub(super) fn own_delay(
        &self,
        settings: &DelayPreferences,
        plan: &DelayPlanPreferences,
        destination: DestinationId,
        delay: StreamDelay,
    ) -> Result<DelayPlanPreferences, DelayCommandError> {
        let channels = self.known(plan).map_err(DelayCommandError::Refused)?;
        plan::with_own_delay(settings, plan, &channels, destination, delay)
            .ok_or_else(|| refused(TOO_MANY_DELAYS))
    }

    /// Save `delay` as the delay of `destination` alone, in one save. Read
    /// again just before: Settings may have saved since.
    pub(super) fn save_own_delay(
        &self,
        destination: DestinationId,
        delay: StreamDelay,
    ) -> Result<(), DelayCommandError> {
        let settings = self.settings().map_err(DelayCommandError::Refused)?;
        let plan = self.plan_settings().map_err(DelayCommandError::Refused)?;
        let next = self.own_delay(&settings, &plan, destination, delay)?;
        if next == plan {
            return Ok(());
        }
        self.save_plan(&next)
    }

    /// Set the delay `destination` alone starts the next stream with.
    pub(super) fn set_next(
        &self,
        destination: DestinationId,
        delay: StreamDelay,
        confirmed: bool,
    ) -> Result<(), DelayCommandError> {
        if self.relays().map_err(DelayCommandError::Refused)? {
            return Err(refused(ONE_DELAY_THROUGH_RELAY));
        }
        let settings = self.settings().map_err(DelayCommandError::Refused)?;
        let plan = self.plan_settings().map_err(DelayCommandError::Refused)?;
        let channels = self.known(&plan).map_err(DelayCommandError::Refused)?;
        let Some(at) = channels
            .iter()
            .position(|channel| channel.streamed.destination == destination)
        else {
            return Err(refused(CHANNEL_GONE));
        };
        let next = plan::with_own_delay(&settings, &plan, &channels, destination, delay)
            .ok_or_else(|| refused(TOO_MANY_DELAYS))?;
        let before = plan::next_stream(&settings, &plan, &channels)[at].target;
        let after = plan::next_stream(&settings, &next, &channels);
        if settings.confirm_large_drop && !confirmed && is_large_drop(before, after[at].target) {
            return Err(DelayCommandError::NeedsConfirmation);
        }
        if after[at].target > before {
            // The storage is made for the longest of those that start.
            let longest = channels
                .iter()
                .zip(&after)
                .filter(|(channel, played)| channel.enabled || played.destination == destination)
                .map(|(_, played)| played.target)
                .max();
            self.check_next(longest.unwrap_or(after[at].target))?;
        }
        self.save_own_delay(destination, delay)
    }
}
