//! What the program's device moved while a pipeline ran, in the log
//! (TASK.md 4.6b, ADR-0128).
//!
//! The zero-copy path promises GPU copies only, and no CPU round trip
//! (ADR-0017). [`TransferLog`] wraps the capture a program pipeline reads:
//! when a session it opened starts it takes the device's transfer
//! counters, and when the session stops it reports what the device ran
//! since (GPU copies, uploads and readbacks, their bytes and time) once.
//! Each reading is a handful of atomic loads; nothing is read at launch.
//! Canvases composed beside the program share its device, so a run's
//! figures cover theirs too. The previews share it as well (ADR-0475):
//! the pictures they read back are counted apart, and do not make a
//! run that copied nothing to the CPU say it did.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use openrecord_application::ports::capture::{
    CaptureError, PermissionKind, PermissionState, VideoCaptureConfig, VideoCaptureMetricsSnapshot,
    VideoCaptureOpenResult, VideoCapturePort, VideoCaptureSession, VideoCaptureSourceDescriptor,
};
use openrecord_application::ApplicationError;
use openrecord_gpu::TransferStats;
use tracing::info;

use crate::recording::graphics::Device;

/// Where the transfers of a run go.
pub(super) type TransferSink = Arc<dyn Fn(&TransferStats) + Send + Sync>;

/// A future of the capture port, as `async_trait` shapes them.
type PortFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The run's transfers in the log, in MiB and milliseconds.
pub(super) fn to_log() -> TransferSink {
    Arc::new(|run: &TransferStats| {
        info!(
            zero_copy = run.is_zero_copy(),
            gpu_copies = run.gpu_copies,
            gpu_copy_mib = run.gpu_copy_bytes / (1 << 20),
            uploads = run.uploads,
            upload_mib = run.upload_bytes / (1 << 20),
            upload_ms = run.upload_time.as_millis(),
            readbacks = run.readbacks,
            readback_mib = run.readback_bytes / (1 << 20),
            readback_ms = run.readback_time.as_millis(),
            shown_readbacks = run.shown_readbacks,
            shown_readback_mib = run.shown_readback_bytes / (1 << 20),
            "what the program's device moved while the pipeline ran"
        );
    })
}

/// `inner`, whose sessions report what `device` ran between their start
/// and their stop to `sink`.
pub(super) struct TransferLog {
    inner: Box<dyn VideoCapturePort>,
    device: Arc<Device>,
    sink: TransferSink,
}

impl TransferLog {
    pub(super) fn new(
        inner: Box<dyn VideoCapturePort>,
        device: Arc<Device>,
        sink: TransferSink,
    ) -> Self {
        Self {
            inner,
            device,
            sink,
        }
    }
}

// `async_trait` is not a dependency of the app outside its tests: the
// methods are written as the macro writes them.
impl VideoCapturePort for TransferLog {
    fn enumerate<'life0, 'async_trait>(
        &'life0 self,
    ) -> PortFuture<'async_trait, Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        self.inner.enumerate()
    }

    fn permission_state<'life0, 'async_trait>(
        &'life0 self,
        kind: PermissionKind,
    ) -> PortFuture<'async_trait, Result<PermissionState, ApplicationError>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        self.inner.permission_state(kind)
    }

    fn open<'life0, 'life1, 'async_trait>(
        &'life0 self,
        source: &'life1 VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
    ) -> PortFuture<'async_trait, Result<VideoCaptureOpenResult, CaptureError>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            let opened = self.inner.open(source, config).await?;
            Ok(VideoCaptureOpenResult {
                session: Box::new(CountedSession {
                    inner: opened.session,
                    device: Arc::clone(&self.device),
                    sink: Arc::clone(&self.sink),
                    started: None,
                }),
                ..opened
            })
        })
    }
}

/// A session reporting the device's transfers between its start and its
/// stop.
struct CountedSession {
    inner: Box<dyn VideoCaptureSession>,
    device: Arc<Device>,
    sink: TransferSink,
    /// The device's counters at the start, until the stop reports.
    started: Option<TransferStats>,
}

impl fmt::Debug for CountedSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CountedSession")
            .field("inner", &self.inner)
            .field("started", &self.started.is_some())
            .finish_non_exhaustive()
    }
}

impl CountedSession {
    /// Report the run, once.
    fn report(&mut self) {
        if let Some(before) = self.started.take() {
            (self.sink)(&self.device.transfers().since(&before));
        }
    }
}

impl VideoCaptureSession for CountedSession {
    fn start(&mut self) -> Result<(), CaptureError> {
        self.inner.start()?;
        self.started = Some(self.device.transfers());
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        let stopped = self.inner.stop();
        self.report();
        stopped
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        self.inner.descriptor()
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        self.inner.metrics()
    }
}

impl Drop for CountedSession {
    /// A session dropped without a stop still reports its run.
    fn drop(&mut self) {
        self.report();
    }
}
