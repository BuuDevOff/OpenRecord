//! The opt-in adaptive resource policy in the app (ADR-0220, ADR-0266).
//!
//! The policy reads the load once a [`READING_PERIOD`] on a thread of its
//! own: the system's CPU and GPU through a resource monitor of its own
//! (ADR-0015), the outputs' and media meters (ADR-0162, ADR-0240), the
//! destinations while a stream runs, and what runs now: a preview drawn,
//! a stream and a recording of the program pipeline (ADR-0090). It acts
//! only through the preview's cap, which the window draws at, and the
//! stream's bitrate on the program pipeline, never above the one the
//! stream started at and never while a recording shares the encoder
//! unless the user allowed it. It is off until the user turns it on in
//! Settings > Advanced, and while it is off its thread makes, samples and
//! asks nothing: starting it probes no GPU and opens no device.

use std::sync::{Arc, Mutex, PoisonError};

use openrecord_application::ports::program::{PreviewStatus, ProgramPreview};
use openrecord_application::ports::resources::ResourceMonitor;
use openrecord_application::services::adaptive_policy::{
    AdaptiveLoop, AdaptiveService, AdaptiveSources, MonitorFactory, OutputsNow, RunningOutputs,
    StreamRateControl, READING_PERIOD,
};
use openrecord_application::services::program_output::{AttachedNow, ProgramOutputs};
use openrecord_platform::SystemResourceMonitor;
use openrecord_ui::UiServices;
use tracing::warn;

/// What runs now, read from the previews of the services and the program
/// pipeline's outputs.
struct AppOutputs {
    outputs: Arc<ProgramOutputs>,
    /// The stage's preview and the studio's Program view.
    previews: [Arc<dyn ProgramPreview>; 2],
    /// What was attached when last read, for a reading made while a start
    /// or a stop holds the outputs.
    last: Mutex<AttachedNow>,
}

impl AppOutputs {
    /// The outputs attached now, or as last read while a start, a stop or
    /// a rate switch holds them: never waits for it.
    fn attached(&self) -> AttachedNow {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(now) = self.outputs.attached_now() {
            *last = now;
        }
        *last
    }
}

impl RunningOutputs for AppOutputs {
    fn now(&self) -> OutputsNow {
        let attached = self.attached();
        OutputsNow {
            previewing: self
                .previews
                .iter()
                .any(|preview| matches!(preview.status(), PreviewStatus::Running { .. })),
            streaming: attached.streaming,
            recording: attached.recording,
        }
    }

    fn frames_lost(&self) -> Option<u64> {
        self.outputs
            .stream_health()
            .map(|health| health.frames_lost)
    }
}

/// The policy over the ports of `services` and the program pipeline's
/// `outputs`, its monitor made by `monitor` at the first reading that
/// needs one, handed to the views through `services`. Reads nothing yet.
pub(crate) fn wire(
    services: &mut UiServices,
    outputs: Arc<ProgramOutputs>,
    monitor: MonitorFactory,
) -> Arc<AdaptiveService> {
    let running = AppOutputs {
        outputs: Arc::clone(&outputs),
        previews: [
            Arc::clone(&services.preview),
            Arc::clone(&services.studio.program),
        ],
        last: Mutex::default(),
    };
    let sources = AdaptiveSources {
        monitor,
        meters: Arc::clone(&services.output_meters),
        media: Arc::clone(&services.media_meters),
        streams: Arc::clone(&services.stream_status),
        outputs: Arc::new(running),
    };
    let service = Arc::new(AdaptiveService::new(
        Arc::clone(&services.preferences),
        sources,
        outputs as Arc<dyn StreamRateControl>,
    ));
    services.adaptive = Some(Arc::clone(&service));
    service
}

/// [`wire`] with the system's resource monitor, reading the load every
/// [`READING_PERIOD`] until the returned loop is dropped. Call it once
/// the outputs' ports of `services` are final. `None` when the thread
/// could not start: the policy's settings still show and save, and
/// nothing adapts.
pub(crate) fn start(
    services: &mut UiServices,
    outputs: Arc<ProgramOutputs>,
) -> Option<AdaptiveLoop> {
    let monitor: MonitorFactory =
        Box::new(|| Arc::new(SystemResourceMonitor::new()) as Arc<dyn ResourceMonitor>);
    let service = wire(services, outputs, monitor);
    match service.start(READING_PERIOD) {
        Ok(running) => Some(running),
        Err(error) => {
            warn!(%error, "the adaptive policy's thread did not start: nothing adapts");
            None
        }
    }
}

#[cfg(test)]
#[path = "adaptive_tests.rs"]
mod tests;
