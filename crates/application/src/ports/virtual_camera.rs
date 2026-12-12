//! Virtual camera port: exposes the program output as a webcam other
//! applications can open.
//!
//! The platform mechanisms differ (Media Foundation virtual cameras on
//! Windows 11, Camera Extensions on macOS, v4l2loopback on Linux) and some
//! need a component installed with administrator rights. The port reports
//! that honestly through [`VirtualCameraStatus`] instead of failing late.

use openrecord_media_core::VideoFrame;

use crate::errors::ApplicationError;

/// Whether the virtual camera can run here, and whether it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VirtualCameraStatus {
    /// This platform or OS version has no supported mechanism.
    Unsupported {
        /// Why, in one sentence for the user.
        reason: String,
    },
    /// Supported, but a component must be installed first.
    NotInstalled {
        /// What to install and how, in one sentence for the user.
        reason: String,
    },
    /// Ready to start.
    Ready,
    /// Running: other applications can open the camera.
    Running,
}

/// The virtual camera.
pub trait VirtualCameraPort: Send + Sync {
    /// Current status.
    fn status(&self) -> VirtualCameraStatus;

    /// Start publishing frames under the camera's name.
    fn start(&self) -> Result<(), ApplicationError>;

    /// Stop publishing. Stopping a stopped camera is not an error.
    fn stop(&self) -> Result<(), ApplicationError>;

    /// Publish one program frame. Frames sent while stopped are dropped.
    fn push_frame(&self, frame: &VideoFrame) -> Result<(), ApplicationError>;
}
