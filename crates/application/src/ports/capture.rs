//! Capture port.
//!
//! Adapters implement this trait on top of WGC/DXGI (Windows), PipeWire or
//! X11 (Linux), and ScreenCaptureKit (macOS). The application layer only
//! sees the abstract interface: enumerate sources, open and close capture
//! handles.

use async_trait::async_trait;

use crate::errors::ApplicationError;

/// A descriptor returned by [`CapturePort::enumerate`].
#[derive(Debug, Clone)]
pub struct CaptureSourceDescriptor {
    /// Backend-specific opaque identifier (e.g. HMONITOR, output name).
    pub backend_id: String,
    /// Human-readable name.
    pub display_name: String,
    /// Reported native resolution, if known.
    pub native_resolution: Option<(u32, u32)>,
}

/// Capture adapter port.
#[async_trait]
pub trait CapturePort: Send + Sync {
    /// Enumerate all capturable sources (monitors, windows, cameras, cards).
    async fn enumerate(&self) -> Result<Vec<CaptureSourceDescriptor>, ApplicationError>;
}
