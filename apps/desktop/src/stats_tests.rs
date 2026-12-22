//! The Stats panel's wiring over fakes (ADR-0240, ADR-0267): wiring
//! samples nothing, starts no pipeline and reads no resource counter,
//! the GPU's included; a sample reads the destinations and the engine
//! without waiting for one still starting, and starts nothing either.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use crossbeam_channel::Receiver;
use openrecord_application::ports::resources::{MediaMeters, ResourceMonitor, ResourceSnapshot};
use openrecord_application::ports::streaming::{DestinationStatus, LinkStatus, OutputCounters};
use openrecord_application::services::program_output::{
    ProgramLauncher, ProgramPipeline, ProgramRate,
};
use openrecord_domain::ids::DestinationId;
use openrecord_muxing::Muxer;

use super::*;
use crate::sound::AudioEncoders;

/// Counts its samples: the Performance panel's process, memory and GPU
/// figures, whose first sample opens the GPU engine query.
#[derive(Default)]
struct CountingResources {
    samples: AtomicUsize,
}

impl ResourceMonitor for CountingResources {
    fn sample(&self) -> ResourceSnapshot {
        self.samples.fetch_add(1, Ordering::SeqCst);
        ResourceSnapshot::default()
    }
}

/// Counts what is asked of it and starts nothing.
#[derive(Default)]
struct CountingLauncher {
    setups: AtomicUsize,
    launches: AtomicUsize,
}

impl ProgramLauncher for CountingLauncher {
    fn setup(&self) -> Result<String, String> {
        self.setups.fetch_add(1, Ordering::SeqCst);
        Err("Nothing to capture in a test.".to_owned())
    }

    fn launch(&self, _rate: ProgramRate) -> Result<ProgramPipeline, String> {
        self.launches.fetch_add(1, Ordering::SeqCst);
        Err("Nothing to capture in a test.".to_owned())
    }
}

/// Statuses set by the test.
#[derive(Default)]
struct Statuses(Mutex<Vec<DestinationStatus>>);

impl StreamStatusPort for Statuses {
    fn statuses(&self) -> Vec<DestinationStatus> {
        self.0.lock().unwrap().clone()
    }

    fn subscribe(&self) -> Receiver<DestinationStatus> {
        crossbeam_channel::never()
    }
}

fn outputs(launcher: &Arc<CountingLauncher>) -> Arc<ProgramOutputs> {
    Arc::new(ProgramOutputs::new(
        Arc::clone(launcher) as _,
        Arc::new(Muxer::default()),
    ))
}

/// An engine that never finishes starting: a read that waited for it
/// would never return.
fn starting_audio() -> Arc<AppAudio> {
    Arc::new(AppAudio::still_starting(AudioEncoders::platform()))
}

#[test]
fn wiring_and_sampling_the_stats_panel_start_nothing_and_probe_no_gpu() {
    let resources = Arc::new(CountingResources::default());
    let launcher = Arc::new(CountingLauncher::default());
    let outputs = outputs(&launcher);
    let mut services = UiServices::in_memory();
    services.resources = Arc::clone(&resources) as _;
    with_media_meters(&mut services, &starting_audio(), &outputs);
    // Wiring samples nothing.
    assert_eq!(resources.samples.load(Ordering::SeqCst), 0);
    assert_eq!(launcher.setups.load(Ordering::SeqCst), 0);
    assert_eq!(launcher.launches.load(Ordering::SeqCst), 0);
    // A sample of the media figures, as the open panel takes each
    // second, reads no resource counter and starts no pipeline either.
    let _ = services.media_meters.sample();
    let _ = services.media_meters.sample();
    assert_eq!(resources.samples.load(Ordering::SeqCst), 0);
    assert_eq!(launcher.setups.load(Ordering::SeqCst), 0);
    assert_eq!(launcher.launches.load(Ordering::SeqCst), 0);
    // The outputs' stopped pipelines report to the panel's figures: no
    // other hook can take them.
    assert!(!outputs.on_pipeline_stopped(Arc::new(|_: &PipelineReport| {})));
}

#[test]
fn a_sample_reads_what_the_destinations_dropped_and_no_running_pipeline() {
    let launcher = Arc::new(CountingLauncher::default());
    let statuses = Arc::new(Statuses::default());
    let reader = meter_reader(
        Arc::new(MediaMetrics::new()),
        &starting_audio(),
        Arc::clone(&statuses) as _,
        &outputs(&launcher),
    );
    let first = reader.sample();
    assert_eq!(first.drops.network, 0);
    assert_eq!(first.audio_underruns, 0, "the engine is still starting");
    *statuses.0.lock().unwrap() = vec![DestinationStatus {
        destination: DestinationId::from_raw(1),
        status: LinkStatus::Connecting,
        counters: OutputCounters {
            bytes_sent: 250_000,
            dropped_gop: 3,
            ..OutputCounters::default()
        },
        live_for: None,
    }];
    let second = reader.sample();
    assert_eq!(second.drops.network, 3);
    // No pipeline runs: nothing is lost before the encoder.
    assert_eq!(
        (
            second.drops.capture,
            second.drops.canvas,
            second.drops.encoder
        ),
        (0, 0, 0)
    );
    // No render producer ran: those figures are dashes in the panel.
    assert_eq!(second.frame_time.count, 0);
    assert_eq!(second.capture_to_preview.count, 0);
    assert_eq!(launcher.launches.load(Ordering::SeqCst), 0);
}

#[test]
fn every_producer_records_into_one_set_of_figures() {
    assert!(Arc::ptr_eq(media_metrics(), media_metrics()));
}
