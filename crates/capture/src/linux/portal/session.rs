//! One capture of a source the portal granted.

use std::sync::Arc;

use openrecord_application::ports::capture::{
    CaptureError, CaptureEvent, VideoCaptureMetricsSnapshot, VideoCaptureSession,
    VideoCaptureSourceDescriptor,
};

use super::cast::Cast;
use crate::linux::output::Output;
use crate::linux::pacing::Pacer;
use crate::linux::pipewire::Subscription;

pub(super) struct PortalSession {
    output: Arc<Output>,
    pacer: Pacer,
    draws_pointer: bool,
    /// Before `cast`, which it is a part of.
    subscription: Option<Subscription>,
    /// Given up as the session stops: the last one ends the capture on the
    /// desktop, and the sign it shows for it.
    cast: Option<Arc<Cast>>,
}

impl std::fmt::Debug for PortalSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PortalSession")
            .field("running", &self.subscription.is_some())
            .finish_non_exhaustive()
    }
}

impl PortalSession {
    pub(super) fn new(
        cast: Arc<Cast>,
        output: Arc<Output>,
        pacer: Pacer,
        wants_pointer: bool,
    ) -> Self {
        Self {
            output,
            pacer,
            draws_pointer: cast.draws_pointer(wants_pointer),
            subscription: None,
            cast: Some(cast),
        }
    }
}

impl VideoCaptureSession for PortalSession {
    fn start(&mut self) -> Result<(), CaptureError> {
        if !self.output.lifecycle.start()? {
            return Ok(());
        }
        let Some(cast) = &self.cast else {
            return Err(CaptureError::SourceClosed);
        };
        self.output.emit(CaptureEvent::Started);
        self.subscription = Some(cast.stream.subscribe(
            Arc::clone(&self.output),
            self.pacer,
            self.draws_pointer,
        ));
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        if self.output.lifecycle.stop() {
            self.subscription = None;
            self.cast = None;
            self.output.close();
            self.output.emit(CaptureEvent::Stopped);
        }
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.output.descriptor
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        self.output.metrics()
    }
}

impl Drop for PortalSession {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
