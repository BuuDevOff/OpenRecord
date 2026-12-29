//! The delay of one channel changed while the stream runs (TASK.md 17.12a,
//! ADR-0420): only its controller is told, or only its lane taken over. The
//! others keep the delay they play, and nothing is connected again.

use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::delay::state::OutputState;
use openrecord_domain::stream::delay::StreamDelay;
use tracing::info;

use super::super::next::refused;
use super::super::plan::{self, StreamedDestination};
use super::super::{
    lock, InstantDelay, Phase, CHANGE_WHILE_FINISHING, CHANNEL_FINISHING, HELD_BACK,
    ONE_DELAY_THROUGH_RELAY, SET_BEFORE_LIVE,
};
use super::Stream;
use crate::ports::instant_delay::{DelayCommandError, InstantDelayControl};
use crate::ports::preferences::{is_large_drop, DelayPlanPreferences, DelayPreferences};
use crate::services::delay_multistream::ResolvedPlan;
use crate::services::live::NOT_IN_STREAM;

impl Stream {
    /// Whether what `destination` was given plays out, after which it ends.
    fn plays_out(&self, destination: DestinationId) -> bool {
        self.running.as_ref().is_some_and(|running| {
            lock(&running.shared.lanes)
                .iter()
                .any(|lane| lane.destination == destination && lane.output == OutputState::Stopping)
        })
    }
}

impl InstantDelay {
    /// What each channel of `streamed` plays now: no delay for all when the
    /// stream started without a plan.
    pub(in super::super) fn in_force(&self, streamed: &[StreamedDestination]) -> ResolvedPlan {
        lock(&self.plan).clone().unwrap_or_else(|| {
            plan::resolve(
                &DelayPreferences::DEFAULT,
                &DelayPlanPreferences::DEFAULT,
                streamed,
            )
        })
    }

    /// `destination` as the running stream started it, when its delay can
    /// change on its own.
    fn alone(
        &self,
        stream: &Stream,
        destination: DestinationId,
    ) -> Result<StreamedDestination, DelayCommandError> {
        if stream.finishing {
            return Err(refused(CHANGE_WHILE_FINISHING));
        }
        let streamed = lock(&self.streamed);
        if streamed.iter().any(|channel| channel.relay) {
            return Err(refused(ONE_DELAY_THROUGH_RELAY));
        }
        let found = streamed
            .iter()
            .find(|channel| channel.destination == destination)
            .copied();
        drop(streamed);
        let Some(found) = found else {
            let elsewhere = lock(&self.on_air).contains(&destination);
            return Err(refused(if elsewhere {
                SET_BEFORE_LIVE
            } else {
                NOT_IN_STREAM
            }));
        };
        if stream.holding {
            return Err(refused(HELD_BACK));
        }
        if stream.plays_out(destination) {
            return Err(refused(CHANNEL_FINISHING));
        }
        Ok(found)
    }

    /// Have `destination` alone reach `delay`, or its Competitive
    /// Protection minimum, on the running stream. The caller holds the
    /// commands' lock, as for [`Self::change`].
    pub(in super::super) fn change_channel(
        &self,
        destination: DestinationId,
        delay: StreamDelay,
        confirmed: bool,
    ) -> Result<(), DelayCommandError> {
        let settings = self.settings().map_err(DelayCommandError::Refused)?;
        let saved = self.plan_settings().map_err(DelayCommandError::Refused)?;
        let mut phase = lock(&self.phase);
        let Phase::Live(stream) = &mut *phase else {
            // It ended just now: the next one starts with the delay.
            drop(phase);
            return self.set_next(destination, delay, confirmed);
        };
        let channel = self.alone(stream, destination)?;
        let own = self.own_delay(&settings, &saved, destination, delay)?;
        let mut resolved = self.in_force(&lock(&self.streamed));
        let (Some(asked), Some(played)) = (
            plan::resolve(&settings, &own, &[channel])
                .of(destination)
                .copied(),
            resolved
                .delays
                .iter_mut()
                .find(|played| played.destination == destination),
        ) else {
            return Err(refused(NOT_IN_STREAM));
        };
        let from = std::mem::replace(played, asked).target;
        if settings.confirm_large_drop && !confirmed && is_large_drop(from, asked.target) {
            return Err(DelayCommandError::NeedsConfirmation);
        }
        let longest = plan::longest(&resolved);
        // A lowering never waits for the storage another channel lacks.
        let need = if asked.target < from {
            None
        } else {
            self.storage_needed(stream, longest)?
        };
        drop(phase);
        let made = need.map(|need| self.make_storage(&need)).transpose()?;
        let mut phase = lock(&self.phase);
        let stream = match &mut *phase {
            Phase::Live(stream) => Some(stream),
            Phase::Idle | Phase::Starting(_) => None,
        };
        if let Some(stream) = &stream {
            // It may have been told to finish meanwhile.
            self.alone(stream, destination)?;
        }
        self.save_own_delay(destination, delay)?;
        let Some(stream) = stream else {
            // The next stream starts with the delay.
            return Ok(());
        };
        if let Some(made) = made {
            stream.stored(made);
        }
        self.reach(stream, destination, asked.target, self.lowering());
        stream.target = longest;
        *lock(&self.plan) = Some(resolved);
        info!(
            destination = destination.get(),
            delay_seconds = asked.target.seconds(),
            "the delay of one channel changes while the stream runs"
        );
        Ok(())
    }
}
