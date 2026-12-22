//! The running stream's bitrate lowered and raised again, for the
//! adaptive policy (ADR-0220).
//!
//! The stream's encoder is the recording's when both run (ADR-0090), so a
//! lower stream bitrate is a lower recording bitrate too. A caller says
//! whether it may lower a recording; without leave, a lowered bitrate is
//! refused while a recording runs, and a recording that joins a lowered
//! stream first gives the stream its configured bitrate back, under the
//! same lock, so it never records a frame at the lowered rate. The
//! bitrate never goes above the one the stream started at, which already
//! keeps within the destinations' documented limits: that one is kept
//! from the start, as a bitrate saved in the settings while live is for
//! the next start.

use thiserror::Error;
use tracing::info;

use super::{
    lock, target_kbps, OutputError, Outputs, ProgramOutputs, ProgramRate, RATE_NOT_SWITCHED,
    SWITCH_WAIT,
};
use crate::services::adaptive_policy::StreamRateControl;

/// The running stream's bitrate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamBitrate {
    /// The bitrate the stream started at, in kbit/s.
    pub configured_kbps: u32,
    /// The bitrate it is sent at now, in kbit/s.
    pub current_kbps: u32,
}

/// Why the stream's bitrate did not change. It stays as it was.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum StreamBitrateError {
    /// No stream runs.
    #[error("No stream is running.")]
    NotStreaming,
    /// A recording shares the stream's encoder, and the caller may not
    /// lower it.
    #[error("A recording shares the stream's encoder, so its bitrate is left as it is.")]
    RecordingShares,
    /// The encoder cannot change its bitrate while it runs, or keeps no
    /// bitrate.
    #[error("This encoder cannot change its bitrate while it runs.")]
    CannotSwitch,
    /// The encoder did not switch.
    #[error("{0}")]
    Switch(String),
}

/// A stream sent below its configured bitrate, and whether a recording
/// may share that.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct LoweredStream {
    pub(super) recording_allowed: bool,
}

impl ProgramOutputs {
    /// The running stream's bitrate, or `None` while no stream runs or its
    /// encoder keeps no bitrate.
    #[must_use]
    pub fn stream_bitrate(&self) -> Option<StreamBitrate> {
        let outputs = lock(&self.outputs);
        outputs.stream.as_ref()?;
        let (rate, current) = outputs.rate?;
        if !matches!(rate, ProgramRate::Stream { .. }) {
            return None;
        }
        let configured = target_kbps(outputs.stream_rate?)?;
        Some(StreamBitrate {
            configured_kbps: configured,
            current_kbps: current.unwrap_or(configured),
        })
    }

    /// Send the running stream at `percent` of the bitrate it started at
    /// (100 and above: that bitrate), waiting for the encoder to switch.
    /// With `recording_allowed` unset, a share below 100 is refused while
    /// a recording runs. Blocks up to a few seconds: call it off the UI
    /// thread.
    ///
    /// # Errors
    ///
    /// [`StreamBitrateError`]; the bitrate stays as it was.
    pub fn set_stream_percent(
        &self,
        percent: u8,
        recording_allowed: bool,
    ) -> Result<StreamBitrate, StreamBitrateError> {
        let mut outputs = lock(&self.outputs);
        if outputs.stream.is_none() {
            return Err(StreamBitrateError::NotStreaming);
        }
        let Some((rate @ ProgramRate::Stream { .. }, current)) = outputs.rate else {
            return Err(StreamBitrateError::NotStreaming);
        };
        let full = outputs
            .stream_rate
            .ok_or(StreamBitrateError::CannotSwitch)?;
        let configured = target_kbps(full).ok_or(StreamBitrateError::CannotSwitch)?;
        let lowering = percent < 100;
        if lowering && outputs.recording.is_some() && !recording_allowed {
            return Err(StreamBitrateError::RecordingShares);
        }
        let (mode, kbps) = if lowering {
            let wanted = u32::try_from(u64::from(configured) * u64::from(percent) / 100)
                .unwrap_or(configured)
                .max(1);
            let mode = self
                .launcher
                .rate_control(ProgramRate::Stream {
                    max_kbps: Some(wanted),
                })
                .ok_or(StreamBitrateError::CannotSwitch)?;
            match target_kbps(mode) {
                // A launcher that ignores the limit cannot lower it.
                Some(kbps) if kbps <= wanted => (mode, kbps),
                _ => return Err(StreamBitrateError::CannotSwitch),
            }
        } else {
            (full, configured)
        };
        let bitrate = StreamBitrate {
            configured_kbps: configured,
            current_kbps: kbps,
        };
        if current.unwrap_or(configured) == kbps {
            // The same bitrate: only the leave may have changed, and a
            // recording that joins later must find the one given now.
            if let Some(lowered) = outputs.lowered.as_mut() {
                lowered.recording_allowed = recording_allowed;
            }
            return Ok(bitrate);
        }
        let pipeline = outputs
            .pipeline
            .as_ref()
            .ok_or(StreamBitrateError::NotStreaming)?;
        pipeline
            .switch_rate(mode, false, Some(SWITCH_WAIT))
            .map_err(StreamBitrateError::Switch)?;
        outputs.rate = Some((rate, Some(kbps)));
        outputs.lowered = (kbps < configured).then_some(LoweredStream { recording_allowed });
        info!(
            configured_kbps = configured,
            kbps,
            recording = outputs.recording.is_some(),
            "the stream's bitrate changed"
        );
        Ok(bitrate)
    }

    /// Before a recording joins the pipeline: give a stream lowered
    /// without leave to lower a recording its configured bitrate back.
    ///
    /// # Errors
    ///
    /// [`OutputError::RateSwitch`] when the encoder did not switch back:
    /// the recording does not start rather than record at the lowered
    /// bitrate.
    pub(super) fn restore_before_recording(
        &self,
        outputs: &mut Outputs,
    ) -> Result<(), OutputError> {
        let Some(lowered) = outputs.lowered else {
            return Ok(());
        };
        if lowered.recording_allowed {
            return Ok(());
        }
        let Some((rate, _)) = outputs.rate else {
            outputs.lowered = None;
            return Ok(());
        };
        let not_switched = || OutputError::RateSwitch(RATE_NOT_SWITCHED.to_owned());
        let mode = outputs.stream_rate.ok_or_else(not_switched)?;
        let pipeline = outputs.pipeline.as_ref().ok_or_else(not_switched)?;
        pipeline
            .switch_rate(mode, false, Some(SWITCH_WAIT))
            .map_err(OutputError::RateSwitch)?;
        outputs.rate = Some((rate, target_kbps(mode)));
        outputs.lowered = None;
        info!("the stream's bitrate is back to its configured value for a recording");
        Ok(())
    }
}

impl StreamRateControl for ProgramOutputs {
    fn set_stream_percent(&self, percent: u8, recording_allowed: bool) -> Result<(), String> {
        Self::set_stream_percent(self, percent, recording_allowed)
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}
