//! A Windows.Graphics.Capture session for one display.

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use openrecord_application::ports::capture::{
    CaptureError, CaptureEvent, CapturedVideoFrame, VideoCaptureMetricsSnapshot,
    VideoCaptureSession, VideoCaptureSourceDescriptor,
};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};
use tracing::{info, warn};
use windows::core::Interface;
use windows::Graphics::Capture::{
    Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::Dxgi::{DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET};
use windows::Win32::System::WinRT::Direct3D11::IDirect3DDxgiInterfaceAccess;

use super::backend_error;
use super::d3d::GpuContext;
use crate::shared::{DropNewestProducer, Lifecycle};

/// Buffers in the WGC frame pool. Two lets the compositor render one frame
/// while the next one is captured.
pub(super) const FRAME_BUFFERS: i32 = 2;
/// WGC delivers 8-bit BGRA, the format desktop composition uses.
pub(super) const PIXEL_FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;

/// GPU-to-CPU readback timings of one session, for diagnostics and the
/// live capture test.
#[derive(Debug, Default)]
pub struct WgcStats {
    frames_read: AtomicU64,
    readback_nanos_total: AtomicU64,
    readback_nanos_max: AtomicU64,
}

impl WgcStats {
    /// Frames copied from the GPU so far.
    pub fn frames_read(&self) -> u64 {
        self.frames_read.load(Ordering::Relaxed)
    }

    /// Mean time to copy one frame to the CPU, if any frame was read.
    pub fn mean_readback(&self) -> Option<Duration> {
        let frames = self.frames_read();
        (frames > 0).then(|| {
            Duration::from_nanos(self.readback_nanos_total.load(Ordering::Relaxed) / frames)
        })
    }

    /// Slowest single readback.
    pub fn max_readback(&self) -> Duration {
        Duration::from_nanos(self.readback_nanos_max.load(Ordering::Relaxed))
    }

    fn record(&self, elapsed: Duration) {
        let nanos = u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX);
        self.frames_read.fetch_add(1, Ordering::Relaxed);
        self.readback_nanos_total
            .fetch_add(nanos, Ordering::Relaxed);
        self.readback_nanos_max.fetch_max(nanos, Ordering::Relaxed);
    }
}

/// State shared between the session and its frame callback, which WGC
/// runs on a system thread-pool thread.
pub(super) struct Shared {
    pub descriptor: VideoCaptureSourceDescriptor,
    pub lifecycle: Lifecycle,
    pub frames: DropNewestProducer<CapturedVideoFrame>,
    pub events: Sender<CaptureEvent>,
    pub gpu: Mutex<GpuContext>,
    pub pool_size: Mutex<SizeInt32>,
    /// Media-clock nanoseconds minus QPC nanoseconds, sampled at open.
    /// WGC stamps frames with QPC time, so adding this offset puts them on
    /// the media clock (ADR-0007).
    pub qpc_offset_nanos: i64,
    pub stats: Arc<WgcStats>,
}

impl Shared {
    /// Lifecycle events are best effort, as in every capture backend.
    pub(super) fn emit(&self, event: CaptureEvent) {
        let _ = self.events.try_send(event);
    }

    /// Frame callback: copy the frame to the CPU and enqueue it.
    pub(super) fn on_frame_arrived(&self, pool: &Direct3D11CaptureFramePool) {
        let Ok(frame) = pool.TryGetNextFrame() else {
            return;
        };
        if self.lifecycle.gate().is_none() {
            if let Err(error) = self.process(pool, &frame) {
                if is_device_lost(&error) {
                    self.emit(CaptureEvent::DeviceLost);
                }
                warn!(source = %self.descriptor.id, %error, "captured frame dropped");
            }
        }
        // Return the buffer to the pool whether or not it was used.
        let _ = frame.Close();
    }

    fn process(
        &self,
        pool: &Direct3D11CaptureFramePool,
        frame: &Direct3D11CaptureFrame,
    ) -> windows::core::Result<()> {
        let content = frame.ContentSize()?;
        {
            let mut size = lock(&self.pool_size);
            if content.Width != size.Width || content.Height != size.Height {
                // The source was resized: re-create the buffers at the new
                // size; the next frame arrives with it.
                pool.Recreate(
                    lock(&self.gpu).winrt(),
                    PIXEL_FORMAT,
                    FRAME_BUFFERS,
                    content,
                )?;
                *size = content;
                return Ok(());
            }
        }

        let relative_100ns = frame.SystemRelativeTime()?.duration;
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        // SAFETY: WGC surfaces wrap a D3D11 texture created on our device.
        let texture: ID3D11Texture2D = unsafe { access.GetInterface()? };

        let started = Instant::now();
        let image = lock(&self.gpu).copy(&texture)?;
        self.stats.record(started.elapsed());

        let pts = Timestamp::from_nanos(
            relative_100ns
                .saturating_mul(100)
                .saturating_add(self.qpc_offset_nanos),
        );
        let source = self.descriptor.id.clone();
        self.frames.submit(|dropped_since_last| CapturedVideoFrame {
            frame: VideoFrame::Cpu {
                format: PixelFormat::Bgra8,
                width: image.width,
                height: image.height,
                stride: image.stride,
                data: image.data,
                color_space: ColorSpace::SRGB,
                pts,
            },
            source,
            capture_pts: pts,
            dropped_since_last,
        });
        Ok(())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn is_device_lost(error: &windows::core::Error) -> bool {
    let code = error.code();
    code == DXGI_ERROR_DEVICE_REMOVED || code == DXGI_ERROR_DEVICE_RESET
}

/// A live WGC capture of one display.
pub struct WgcCaptureSession {
    pub(super) shared: Arc<Shared>,
    pub(super) item: GraphicsCaptureItem,
    pub(super) pool: Direct3D11CaptureFramePool,
    pub(super) session: GraphicsCaptureSession,
    pub(super) frame_token: i64,
    pub(super) closed_token: i64,
}

impl fmt::Debug for WgcCaptureSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WgcCaptureSession")
            .field("source", &self.shared.descriptor.id)
            .finish_non_exhaustive()
    }
}

impl WgcCaptureSession {
    /// Unregister the callbacks and close the WGC objects, once.
    fn shutdown(&mut self) {
        if !self.shared.lifecycle.stop() {
            return;
        }
        // Errors here mean the objects are already gone; nothing to undo.
        let _ = self.pool.RemoveFrameArrived(self.frame_token);
        let _ = self.item.RemoveClosed(self.closed_token);
        let _ = self.session.Close();
        let _ = self.pool.Close();
        // The callbacks may still hold `shared` until WinRT releases them;
        // closing the producer ends the frame stream now regardless.
        self.shared.frames.close();
        self.shared.emit(CaptureEvent::Stopped);
        info!(source = %self.shared.descriptor.id, "WGC capture stopped");
    }
}

impl VideoCaptureSession for WgcCaptureSession {
    fn start(&mut self) -> Result<(), CaptureError> {
        if self.shared.lifecycle.start()? {
            if let Err(error) = self.session.StartCapture() {
                self.shutdown();
                return Err(backend_error(&error));
            }
            self.shared.emit(CaptureEvent::Started);
            info!(source = %self.shared.descriptor.id, "WGC capture started");
        }
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        self.shutdown();
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.shared.descriptor
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot {
            frames_delivered: self.shared.frames.delivered(),
            frames_dropped: self.shared.frames.dropped(),
            signal_losses: 0,
        }
    }
}

impl Drop for WgcCaptureSession {
    fn drop(&mut self) {
        self.shutdown();
    }
}
