//! The program's capture reports what its device moved while a session
//! ran (TASK.md 4.6b, ADR-0128): on the WARP software rasterizer, over a
//! capture that delivers nothing, with an upload counted on the device
//! as the capture of a duplicated display counts it.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use futures::executor::block_on;
use openrecord_application::ports::capture::{
    CaptureError, CaptureSourceId, PermissionKind, PermissionState, VideoCaptureConfig,
    VideoCaptureMetricsSnapshot, VideoCaptureOpenResult, VideoCapturePort, VideoCaptureSession,
    VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_application::ApplicationError;
use openrecord_gpu::TransferStats;

use super::transfer_log::{TransferLog, TransferSink};
use crate::recording::graphics::{AdapterPreference, Device};

/// A session that delivers nothing.
#[derive(Debug)]
struct Idle(VideoCaptureSourceDescriptor);

impl VideoCaptureSession for Idle {
    fn start(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.0
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot::default()
    }
}

/// Lists one display, whose sessions deliver nothing.
struct OneDisplay;

fn display() -> VideoCaptureSourceDescriptor {
    VideoCaptureSourceDescriptor {
        id: CaptureSourceId::new("display"),
        kind: VideoSourceKind::Display,
        display_name: "Display".into(),
        native_resolution: None,
        max_frame_rate: None,
        supports_hdr: false,
        has_audio: false,
    }
}

#[async_trait]
impl VideoCapturePort for OneDisplay {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![display()])
    }

    async fn permission_state(
        &self,
        _kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        Ok(PermissionState::Granted)
    }

    async fn open(
        &self,
        source: &VideoCaptureSourceDescriptor,
        _config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        let (_, frames) = crossbeam_channel::bounded(1);
        let (_, events) = crossbeam_channel::bounded(1);
        Ok(VideoCaptureOpenResult {
            session: Box::new(Idle(source.clone())),
            frames,
            events,
        })
    }
}

#[test]
fn a_stopped_session_reports_what_the_device_moved_while_it_ran() {
    let device = Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    let runs = Arc::new(Mutex::new(Vec::<TransferStats>::new()));
    let sink: TransferSink = {
        let runs = Arc::clone(&runs);
        Arc::new(move |run: &TransferStats| runs.lock().unwrap().push(*run))
    };
    let port = TransferLog::new(Box::new(OneDisplay), Arc::clone(&device), sink);
    let listed = block_on(port.enumerate()).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, display().id);

    // Moved before the run: not counted.
    let counters = device.transfer_counters();
    counters.record_upload(4_096, Duration::from_millis(3));
    let mut opened =
        block_on(port.open(&display(), VideoCaptureConfig::default())).expect("it opens");
    opened.session.start().unwrap();
    counters.record_upload(1_024, Duration::from_millis(1));
    counters.record_gpu_copy(2_048);
    assert!(runs.lock().unwrap().is_empty(), "nothing before the stop");
    opened.session.stop().unwrap();
    // Stopping again, and dropping, report nothing more.
    opened.session.stop().unwrap();
    drop(opened);

    let runs = runs.lock().unwrap();
    assert_eq!(runs.len(), 1);
    let run = runs[0];
    assert_eq!((run.uploads, run.upload_bytes), (1, 1_024));
    assert_eq!((run.gpu_copies, run.gpu_copy_bytes), (1, 2_048));
    assert_eq!(run.readbacks, 0);
    assert!(!run.is_zero_copy(), "an upload is a CPU transfer");
}

#[test]
fn a_session_dropped_while_running_still_reports() {
    let device = Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    let runs = Arc::new(Mutex::new(0_usize));
    let sink: TransferSink = {
        let runs = Arc::clone(&runs);
        Arc::new(move |_: &TransferStats| *runs.lock().unwrap() += 1)
    };
    let port = TransferLog::new(Box::new(OneDisplay), device, sink);
    let opened = block_on(port.open(&display(), VideoCaptureConfig::default())).unwrap();
    drop(opened);
    assert_eq!(*runs.lock().unwrap(), 0, "never started");
    let mut opened = block_on(port.open(&display(), VideoCaptureConfig::default())).unwrap();
    opened.session.start().unwrap();
    drop(opened);
    assert_eq!(*runs.lock().unwrap(), 1);
}

/// ADR-0475: the previews draw on the program's device. What they read back
/// while a recording runs is reported apart, and the run stays zero-copy.
#[test]
fn a_preview_reading_its_picture_back_leaves_the_run_zero_copy() {
    let device = Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    let runs = Arc::new(Mutex::new(Vec::<TransferStats>::new()));
    let sink: TransferSink = {
        let runs = Arc::clone(&runs);
        Arc::new(move |run: &TransferStats| runs.lock().unwrap().push(*run))
    };
    let port = TransferLog::new(Box::new(OneDisplay), Arc::clone(&device), sink);
    let counters = device.transfer_counters();
    let mut opened =
        block_on(port.open(&display(), VideoCaptureConfig::default())).expect("it opens");
    opened.session.start().unwrap();
    counters.record_gpu_copy(2_048);
    counters.record_shown_readback(288_000, Duration::from_millis(1));
    counters.record_shown_readback(288_000, Duration::from_millis(1));
    opened.session.stop().unwrap();

    let runs = runs.lock().unwrap();
    let run = runs[0];
    assert_eq!(
        (run.shown_readbacks, run.shown_readback_bytes),
        (2, 576_000)
    );
    assert_eq!((run.readbacks, run.uploads), (0, 0));
    assert!(run.is_zero_copy(), "{run:?}");
}
