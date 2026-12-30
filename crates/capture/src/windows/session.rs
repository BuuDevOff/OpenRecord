//! A Windows.Graphics.Capture session for one display or window.

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use openrecord_application::ports::capture::{
    CaptureError, CaptureEvent, CaptureRegion, CapturedVideoFrame, VideoCaptureMetricsSnapshot,
    VideoCaptureSession, VideoCaptureSourceDescriptor,
};
use openrecord_gpu::{is_device_lost_code, GpuError, TransferCounters, TransferStats};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};
use tracing::{debug, info, warn};
use windows::core::Interface;
use windows::Graphics::Capture::{
    Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::System::WinRT::Direct3D11::IDirect3DDxgiInterfaceAccess;

use super::backend_error;
use super::d3d::GpuContext;
use super::displays::DisplayWatch;
use super::gpu_delivery::{Copied, GpuDelivery};
use super::window_watch::WindowWatch;
use crate::region::RegionTracker;
use crate::shared::{DropNewestProducer, Lifecycle};

/// Buffers in the WGC frame pool. Two lets the compositor render one frame
/// while the next one is captured.
pub(super) const FRAME_BUFFERS: i32 = 2;
/// The format of the pool's surfaces: 8-bit BGRA, which an SDR desktop is
/// composed in, or half floats for an HDR one, whose light 8 bits would cut
/// off (ADR-0303).
pub(super) const fn pixel_format(hdr: bool) -> DirectXPixelFormat {
    if hdr {
        DirectXPixelFormat::R16G16B16A16Float
    } else {
        DirectXPixelFormat::B8G8R8A8UIntNormalized
    }
}

/// Samples kept per timing series; later samples are counted in the mean
/// and maximum but not in the percentiles.
const MAX_SAMPLES: usize = 1 << 16;

/// Mean, percentiles and maximum of a timing series.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimingSummary {
    /// Samples measured.
    pub count: u64,
    /// Arithmetic mean.
    pub mean: Duration,
    /// Median of the kept samples.
    pub p50: Duration,
    /// 95th percentile of the kept samples (nearest rank).
    pub p95: Duration,
    /// Slowest sample.
    pub max: Duration,
}

impl fmt::Display for TimingSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} samples, mean {:?}, p50 {:?}, p95 {:?}, max {:?}",
            self.count, self.mean, self.p50, self.p95, self.max
        )
    }
}

/// A bounded series of durations.
#[derive(Debug, Default)]
struct Samples {
    inner: Mutex<SampleState>,
}

#[derive(Debug, Default)]
struct SampleState {
    kept: Vec<u64>,
    count: u64,
    total: u128,
    max: u64,
}

impl Samples {
    fn record(&self, elapsed: Duration) {
        let nanos = u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX);
        let mut state = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        state.count += 1;
        state.total += u128::from(nanos);
        state.max = state.max.max(nanos);
        if state.kept.len() < MAX_SAMPLES {
            state.kept.push(nanos);
        }
    }

    fn summary(&self) -> Option<TimingSummary> {
        let state = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if state.count == 0 {
            return None;
        }
        let mut sorted = state.kept.clone();
        sorted.sort_unstable();
        let rank = |percent: usize| {
            // Nearest rank: the smallest sample with at least `percent` % of
            // the samples at or below it.
            let index = (sorted.len() * percent).div_ceil(100).max(1) - 1;
            Duration::from_nanos(sorted[index])
        };
        Some(TimingSummary {
            count: state.count,
            mean: Duration::from_nanos(
                u64::try_from(state.total / u128::from(state.count)).unwrap_or(u64::MAX),
            ),
            p50: rank(50),
            p95: rank(95),
            max: Duration::from_nanos(state.max),
        })
    }
}

/// Per-frame costs of one session, for diagnostics and the live tests.
#[derive(Debug, Default)]
pub struct WgcStats {
    frames_read: AtomicU64,
    readback_nanos_total: AtomicU64,
    readback_nanos_max: AtomicU64,
    /// The timing series, kept only for a session opened with its
    /// statistics: they grow with every frame.
    series: Option<Series>,
    gpu_copies_untimed: AtomicU64,
    pool_exhausted: AtomicU64,
    transfers: TransferCounters,
}

/// The times of a session's frames.
#[derive(Debug, Default)]
struct Series {
    callback: Samples,
    gpu_copy: Samples,
}

impl WgcStats {
    /// Statistics that also keep the time of every frame.
    pub(super) fn timed() -> Self {
        Self {
            series: Some(Series::default()),
            ..Self::default()
        }
    }

    /// Frames copied to the CPU so far (readback path).
    pub fn frames_read(&self) -> u64 {
        self.frames_read.load(Ordering::Relaxed)
    }

    /// Mean time to copy one frame to the CPU, if any frame was read
    /// (readback path).
    pub fn mean_readback(&self) -> Option<Duration> {
        let frames = self.frames_read();
        (frames > 0).then(|| {
            Duration::from_nanos(self.readback_nanos_total.load(Ordering::Relaxed) / frames)
        })
    }

    /// Slowest single readback (readback path).
    pub fn max_readback(&self) -> Duration {
        Duration::from_nanos(self.readback_nanos_max.load(Ordering::Relaxed))
    }

    /// Wall-clock time the frame callback spent on each captured frame,
    /// from taking the frame to enqueuing it, on either path. `None` for a
    /// session opened without its statistics.
    pub fn callback_times(&self) -> Option<TimingSummary> {
        self.series.as_ref()?.callback.summary()
    }

    /// GPU time of each capture copy, from timestamp queries (zero-copy
    /// path). Copies that could not be timed are not included. `None` for
    /// a session opened without its statistics.
    pub fn gpu_copy_times(&self) -> Option<TimingSummary> {
        self.series.as_ref()?.gpu_copy.summary()
    }

    /// Copies the GPU could not time: every query set was still pending, or
    /// the GPU clock changed frequency during the copy (zero-copy path).
    pub fn gpu_copies_untimed(&self) -> u64 {
        self.gpu_copies_untimed.load(Ordering::Relaxed)
    }

    /// Frames dropped because every pooled texture was still held
    /// downstream (zero-copy path). Also counted in the session's
    /// `frames_dropped`.
    pub fn pool_exhausted(&self) -> u64 {
        self.pool_exhausted.load(Ordering::Relaxed)
    }

    /// What this session moved per frame (ADR-0128): on the zero-copy path
    /// one GPU copy of the delivered pixels per frame and nothing else; on
    /// the readback path one readback per frame, with its bytes (row
    /// padding included) and the time the frame callback spent on it,
    /// which is the cost of the bounded CPU fallback.
    pub fn transfers(&self) -> TransferStats {
        self.transfers.snapshot()
    }

    fn record_readback(&self, elapsed: Duration, bytes: u64) {
        self.transfers.record_readback(bytes, elapsed);
        let nanos = u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX);
        self.frames_read.fetch_add(1, Ordering::Relaxed);
        self.readback_nanos_total
            .fetch_add(nanos, Ordering::Relaxed);
        self.readback_nanos_max.fetch_max(nanos, Ordering::Relaxed);
    }

    pub(super) fn record_gpu_copy(&self, interval: Option<Duration>) {
        match (interval, &self.series) {
            (Some(elapsed), Some(series)) => series.gpu_copy.record(elapsed),
            (Some(_), None) => {}
            (None, _) => self.record_untimed_gpu_copy(),
        }
    }

    /// The time the frame callback spent on one frame.
    fn record_callback(&self, elapsed: Duration) {
        if let Some(series) = &self.series {
            series.callback.record(elapsed);
        }
    }

    /// One frame copied on the GPU into a pooled texture, `bytes` long.
    pub(super) fn record_delivered_copy(&self, bytes: u64) {
        self.transfers.record_gpu_copy(bytes);
    }

    pub(super) fn record_untimed_gpu_copy(&self) {
        self.gpu_copies_untimed.fetch_add(1, Ordering::Relaxed);
    }
}

/// How a session turns WGC surfaces into frames.
pub(super) enum FrameSink {
    /// Copy to the CPU through a staging texture (ADR-0008).
    Readback(Mutex<GpuContext>),
    /// Copy into a pooled texture of the shared device (ADR-0017).
    Gpu(GpuDelivery),
}

/// Why a frame could not be delivered.
#[derive(Debug)]
pub(super) enum FrameError {
    Windows(windows::core::Error),
    Gpu(GpuError),
}

impl From<windows::core::Error> for FrameError {
    fn from(error: windows::core::Error) -> Self {
        Self::Windows(error)
    }
}

impl From<GpuError> for FrameError {
    fn from(error: GpuError) -> Self {
        Self::Gpu(error)
    }
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Windows(error) => error.fmt(f),
            Self::Gpu(error) => error.fmt(f),
        }
    }
}

impl FrameError {
    fn is_device_lost(&self) -> bool {
        match self {
            Self::Windows(error) => is_device_lost_code(error.code().0),
            Self::Gpu(error) => error.is_device_lost(),
        }
    }
}

/// State shared between the session and its frame callback, which WGC
/// runs on a system thread-pool thread.
pub(super) struct Shared {
    pub descriptor: VideoCaptureSourceDescriptor,
    pub lifecycle: Lifecycle,
    pub frames: DropNewestProducer<CapturedVideoFrame>,
    pub events: Sender<CaptureEvent>,
    pub sink: FrameSink,
    pub pixel_format: DirectXPixelFormat,
    /// How many buffers the frame pool has.
    pub buffers: i32,
    /// Size of the frame pool's buffers: the content's or larger.
    pub pool_size: Mutex<SizeInt32>,
    /// Media-clock nanoseconds minus QPC nanoseconds, sampled at open.
    /// WGC stamps frames with QPC time, so adding this offset puts them on
    /// the media clock (ADR-0007).
    pub qpc_offset_nanos: i64,
    pub stats: Arc<WgcStats>,
    pub device_lost_reported: AtomicBool,
    pub source_closed_reported: AtomicBool,
    /// The region a region capture keeps, clamped to the content size
    /// (ADR-0107); `None` captures the whole content.
    pub region: Option<Mutex<RegionTracker>>,
    /// Times the region left the source entirely (`SignalLost`).
    pub signal_losses: AtomicU64,
}

impl Shared {
    /// Lifecycle events are best effort, as in every capture backend.
    pub(super) fn emit(&self, event: CaptureEvent) {
        let _ = self.events.try_send(event);
    }

    /// Emit `SourceClosed` once, whoever notices first: WGC's `Closed`
    /// event or the window watch.
    pub(super) fn report_source_closed(&self) {
        if !self.source_closed_reported.swap(true, Ordering::AcqRel) {
            info!(source = %self.descriptor.id, "captured source closed");
            self.emit(CaptureEvent::SourceClosed);
        }
    }

    /// Frame callback: copy the frame (to the CPU or into a pooled
    /// texture), give the WGC buffer back, then enqueue the copy.
    pub(super) fn on_frame_arrived(&self, pool: &Direct3D11CaptureFramePool) {
        let frame = match pool.TryGetNextFrame() {
            Ok(frame) => frame,
            Err(error) => {
                self.check_device_lost(&FrameError::Windows(error));
                return;
            }
        };
        if self.lifecycle.gate().is_some() {
            let _ = frame.Close();
            return;
        }
        let started = Instant::now();
        let mut lent = false;
        let result = self.process(pool, &frame, &mut lent);
        if !lent {
            // Give the buffer back to WGC whether or not it was used: the
            // copy is already submitted, and the surface must not be kept.
            let _ = frame.Close();
        }
        match result {
            Ok(Some(captured)) => {
                let source = self.descriptor.id.clone();
                let pts = captured.pts();
                self.frames.submit(|dropped_since_last| CapturedVideoFrame {
                    frame: captured,
                    source,
                    capture_pts: pts,
                    dropped_since_last,
                });
                self.stats.record_callback(started.elapsed());
            }
            Ok(None) => {}
            Err(error) => {
                self.check_device_lost(&error);
                warn!(source = %self.descriptor.id, %error, "captured frame dropped");
            }
        }
    }

    /// Emit `DeviceLost` once when `error`, or the shared device itself,
    /// says the device is gone.
    fn check_device_lost(&self, error: &FrameError) {
        let removed = match &self.sink {
            FrameSink::Gpu(delivery) => delivery.device().removed_reason().is_err(),
            FrameSink::Readback(_) => false,
        };
        if (error.is_device_lost() || removed)
            && !self.device_lost_reported.swap(true, Ordering::AcqRel)
        {
            warn!(source = %self.descriptor.id, %error, "capture device lost");
            self.emit(CaptureEvent::DeviceLost);
        }
    }

    /// The frame to enqueue, or `None` when there is none this time (the
    /// pool was re-created, or no GPU texture was free). `lent` is set when
    /// what is delivered is `frame` itself, which then closes it.
    fn process(
        &self,
        pool: &Direct3D11CaptureFramePool,
        frame: &Direct3D11CaptureFrame,
        lent: &mut bool,
    ) -> Result<Option<VideoFrame>, FrameError> {
        let content = frame.ContentSize()?;
        let surface_size = {
            let mut size = lock(&self.pool_size);
            if let Some(grown) = outgrown(*size, content) {
                // The source outgrew the buffers: re-create them; the next
                // frame arrives in the new ones.
                match &self.sink {
                    FrameSink::Readback(gpu) => {
                        pool.Recreate(lock(gpu).winrt(), self.pixel_format, self.buffers, grown)?;
                    }
                    FrameSink::Gpu(delivery) => {
                        pool.Recreate(&delivery.winrt()?, self.pixel_format, self.buffers, grown)?;
                    }
                }
                *size = grown;
                return Ok(None);
            }
            pixel_size(*size)
        };

        let Some(region) = self.region_of(pixel_size(content)) else {
            return Ok(None);
        };

        let relative_100ns = frame.SystemRelativeTime()?.duration;
        let pts = Timestamp::from_nanos(
            relative_100ns
                .saturating_mul(100)
                .saturating_add(self.qpc_offset_nanos),
        );
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        // SAFETY: WGC surfaces wrap a D3D11 texture created on the device the
        // frame pool was made from.
        let texture: ID3D11Texture2D = unsafe { access.GetInterface()? };

        match &self.sink {
            FrameSink::Readback(gpu) => {
                let started = Instant::now();
                let image = if region.covers(surface_size) {
                    lock(gpu).copy(&texture)?
                } else {
                    lock(gpu).copy_region(&texture, region)?
                };
                self.stats
                    .record_readback(started.elapsed(), image.data.len() as u64);
                Ok(Some(VideoFrame::Cpu {
                    format: PixelFormat::Bgra8,
                    width: image.width,
                    height: image.height,
                    stride: image.stride,
                    data: image.data,
                    color_space: ColorSpace::SRGB,
                    pts,
                }))
            }
            FrameSink::Gpu(delivery) => {
                let whole = region.covers(surface_size);
                let as_it_is = if whole {
                    delivery.lend(frame, &texture)?
                } else {
                    None
                };
                *lent = as_it_is.is_some();
                let pooled = match as_it_is {
                    Some(texture) => texture,
                    None => match delivery.copy(&texture, region, &self.stats)? {
                        Copied::Texture(pooled) => pooled,
                        Copied::PoolExhausted => {
                            self.stats.pool_exhausted.fetch_add(1, Ordering::Relaxed);
                            self.frames.record_drop();
                            debug!(
                                source = %self.descriptor.id,
                                "every capture texture is held downstream; frame dropped"
                            );
                            return Ok(None);
                        }
                    },
                };
                Ok(Some(VideoFrame::Gpu {
                    format: PixelFormat::Bgra8,
                    width: region.width,
                    height: region.height,
                    handle: pooled.into_handle(),
                    color_space: ColorSpace::SRGB,
                    pts,
                }))
            }
        }
    }
}

impl Shared {
    /// The part of the content of `content_size` to deliver: all of it, or
    /// for a region capture the region clamped to it. `None` while no pixel
    /// of the region is inside the content; `SignalLost` and
    /// `SignalRestored` are emitted as the region leaves and comes back.
    fn region_of(&self, content_size: (u32, u32)) -> Option<CaptureRegion> {
        let Some(tracker) = &self.region else {
            return Some(CaptureRegion::whole(content_size.0, content_size.1));
        };
        let mut tracker = lock(tracker);
        if let Some(event) = tracker.resize(content_size) {
            if event == CaptureEvent::SignalLost {
                self.signal_losses.fetch_add(1, Ordering::Relaxed);
            }
            info!(source = %self.descriptor.id, ?event, "capture region changed visibility");
            self.emit(event);
        }
        tracker.effective()
    }
}

/// The size the frame pool needs once the content is `content`: `None`
/// while the content fits the buffers of `size`, where WGC draws it at its
/// own size from the top-left corner. A side never shrinks, so a window
/// resized back and forth settles.
fn outgrown(size: SizeInt32, content: SizeInt32) -> Option<SizeInt32> {
    let fits = content.Width <= size.Width && content.Height <= size.Height;
    (!fits).then(|| SizeInt32 {
        Width: content.Width.max(size.Width),
        Height: content.Height.max(size.Height),
    })
}

/// The frame pool size a window of `content` is opened with: room for the
/// window on any of the displays, given as `(width, height)`. A window
/// that draws nothing more after a resize gives WGC one frame at its new
/// size, and that frame is only whole when the buffers already had room
/// for it.
pub(super) fn window_pool_size(content: SizeInt32, displays: &[(u32, u32)]) -> SizeInt32 {
    let side = |value: u32| i32::try_from(value).unwrap_or(0);
    displays
        .iter()
        .fold(content, |size, &(width, height)| SizeInt32 {
            Width: size.Width.max(side(width)),
            Height: size.Height.max(side(height)),
        })
}

/// `size` in whole pixels, 0 for a negative side.
fn pixel_size(size: SizeInt32) -> (u32, u32) {
    (
        u32::try_from(size.Width).unwrap_or(0),
        u32::try_from(size.Height).unwrap_or(0),
    )
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A live WGC capture of one display or window.
pub struct WgcCaptureSession {
    pub(super) shared: Arc<Shared>,
    pub(super) item: GraphicsCaptureItem,
    pub(super) pool: Direct3D11CaptureFramePool,
    pub(super) session: GraphicsCaptureSession,
    pub(super) frame_token: i64,
    pub(super) closed_token: i64,
    /// Watches a captured window for closing (windows only).
    pub(super) window_watch: Option<WindowWatch>,
    /// Watches a captured display for being detached (displays only).
    pub(super) display_watch: Option<DisplayWatch>,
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
        if let Some(mut watch) = self.window_watch.take() {
            watch.stop();
        }
        if let Some(mut watch) = self.display_watch.take() {
            watch.stop();
        }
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
            signal_losses: self.shared.signal_losses.load(Ordering::Relaxed),
        }
    }

    fn is_device_lost(&self) -> bool {
        match &self.shared.sink {
            FrameSink::Gpu(delivery) => delivery.device().removed_reason().is_err(),
            FrameSink::Readback(_) => false,
        }
    }
}

impl Drop for WgcCaptureSession {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use crossbeam_channel::{bounded, Receiver};
    use openrecord_application::ports::capture::{CaptureSourceId, VideoSourceKind};
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;

    use super::super::d3d::create_device_of;
    use super::*;

    /// The shared state of a session on a WARP device, with `region`, and
    /// the receiver of its events.
    fn shared_with(region: Option<RegionTracker>) -> (Shared, Receiver<CaptureEvent>) {
        let (frame_tx, _frame_rx) = bounded(1);
        let (event_tx, event_rx) = bounded(16);
        let shared = Shared {
            descriptor: VideoCaptureSourceDescriptor {
                id: CaptureSourceId::new(r"windows.display:\\.\DISPLAY9"),
                kind: VideoSourceKind::Display,
                display_name: "test".into(),
                native_resolution: Some((64, 48)),
                max_frame_rate: None,
                supports_hdr: false,
                has_audio: false,
            },
            lifecycle: Lifecycle::default(),
            frames: DropNewestProducer::new(frame_tx),
            events: event_tx,
            sink: FrameSink::Readback(Mutex::new(GpuContext::new(
                create_device_of(D3D_DRIVER_TYPE_WARP).unwrap(),
            ))),
            pixel_format: pixel_format(false),
            buffers: FRAME_BUFFERS,
            pool_size: Mutex::new(SizeInt32 {
                Width: 64,
                Height: 48,
            }),
            qpc_offset_nanos: 0,
            stats: Arc::default(),
            device_lost_reported: AtomicBool::new(false),
            source_closed_reported: AtomicBool::new(false),
            region: region.map(Mutex::new),
            signal_losses: AtomicU64::new(0),
        };
        (shared, event_rx)
    }

    fn sized(width: i32, height: i32) -> SizeInt32 {
        SizeInt32 {
            Width: width,
            Height: height,
        }
    }

    #[test]
    fn buffers_are_made_again_only_when_the_content_outgrows_them() {
        let buffers = sized(1920, 1080);
        assert_eq!(outgrown(buffers, sized(1920, 1080)), None);
        assert_eq!(outgrown(buffers, sized(320, 240)), None);
        assert_eq!(outgrown(buffers, sized(2000, 700)), Some(sized(2000, 1080)));
        assert_eq!(outgrown(buffers, sized(800, 1200)), Some(sized(1920, 1200)));
    }

    #[test]
    fn a_window_opens_with_room_for_every_display() {
        let window = sized(640, 480);
        assert_eq!(window_pool_size(window, &[]), window);
        // The widest display is not the tallest one.
        assert_eq!(
            window_pool_size(window, &[(2560, 1440), (1080, 1920)]),
            sized(2560, 1920)
        );
        // A window larger than the displays keeps its own size.
        assert_eq!(
            window_pool_size(sized(3000, 400), &[(1920, 1080)]),
            sized(3000, 1080)
        );
    }

    #[test]
    fn a_session_without_region_delivers_its_whole_content() {
        let (shared, events) = shared_with(None);
        assert_eq!(
            shared.region_of((64, 48)),
            Some(CaptureRegion::whole(64, 48))
        );
        assert_eq!(
            shared.region_of((32, 16)),
            Some(CaptureRegion::whole(32, 16))
        );
        assert!(events.try_recv().is_err());
    }

    #[test]
    fn a_region_session_reports_its_region_leaving_and_coming_back() {
        let region = CaptureRegion::new(16, 8, 32, 24);
        let (shared, events) = shared_with(Some(RegionTracker::new(region, (64, 48)).unwrap()));
        assert_eq!(shared.region_of((64, 48)), Some(region));
        // The window shrinks across the region, then past its origin.
        assert_eq!(
            shared.region_of((40, 48)),
            Some(CaptureRegion::new(16, 8, 24, 24))
        );
        assert_eq!(shared.region_of((10, 10)), None);
        assert_eq!(shared.region_of((12, 12)), None);
        assert_eq!(shared.region_of((64, 48)), Some(region));
        assert_eq!(
            events.try_iter().collect::<Vec<_>>(),
            vec![CaptureEvent::SignalLost, CaptureEvent::SignalRestored]
        );
        assert_eq!(shared.signal_losses.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn a_closed_source_is_reported_once_whoever_notices_first() {
        let (shared, events) = shared_with(None);
        // WGC's Closed event and the display watch may both fire.
        shared.report_source_closed();
        shared.report_source_closed();
        assert_eq!(
            events.try_iter().collect::<Vec<_>>(),
            vec![CaptureEvent::SourceClosed]
        );
    }

    #[test]
    fn readbacks_count_their_bytes_and_time_as_the_cpu_fallback_cost() {
        let stats = WgcStats::default();
        assert!(stats.transfers().is_zero_copy());
        stats.record_readback(Duration::from_millis(5), 3440 * 4 * 1440);
        stats.record_readback(Duration::from_millis(7), 3440 * 4 * 1440);
        let transfers = stats.transfers();
        assert_eq!(transfers.readbacks, 2);
        assert_eq!(transfers.readback_bytes, 2 * 3440 * 4 * 1440);
        assert_eq!(transfers.readback_time, Duration::from_millis(12));
        assert_eq!(transfers.gpu_copies, 0);
        let per_frame = transfers.per_frame(stats.frames_read()).unwrap();
        assert_eq!(per_frame.cpu_time, Duration::from_millis(6));
        assert_eq!(stats.mean_readback(), Some(Duration::from_millis(6)));
        assert_eq!(stats.max_readback(), Duration::from_millis(7));
    }

    #[test]
    fn timing_summaries_use_nearest_rank_percentiles() {
        let samples = Samples::default();
        assert_eq!(samples.summary(), None);
        for millis in 1..=100 {
            samples.record(Duration::from_millis(millis));
        }
        let summary = samples.summary().unwrap();
        assert_eq!(summary.count, 100);
        assert_eq!(summary.mean, Duration::from_micros(50_500));
        assert_eq!(summary.p50, Duration::from_millis(50));
        assert_eq!(summary.p95, Duration::from_millis(95));
        assert_eq!(summary.max, Duration::from_millis(100));

        let one = Samples::default();
        one.record(Duration::from_micros(7));
        let summary = one.summary().unwrap();
        assert_eq!(
            (summary.p50, summary.p95, summary.max),
            (
                Duration::from_micros(7),
                Duration::from_micros(7),
                Duration::from_micros(7)
            )
        );
    }

    #[test]
    fn device_loss_is_recognised_from_dxgi_codes_and_gpu_errors() {
        let removed = windows::core::Error::from_hresult(windows::core::HRESULT(
            openrecord_gpu::DXGI_ERROR_DEVICE_REMOVED,
        ));
        assert!(FrameError::Windows(removed).is_device_lost());
        let hung = windows::core::Error::from_hresult(windows::core::HRESULT(
            openrecord_gpu::DXGI_ERROR_DEVICE_HUNG,
        ));
        assert!(FrameError::Windows(hung).is_device_lost());
        let other = windows::core::Error::from_hresult(windows::core::HRESULT(
            0x8007_000E_u32.cast_signed(),
        ));
        assert!(!FrameError::Windows(other).is_device_lost());
        assert!(FrameError::Gpu(GpuError::DeviceRemoved {
            call: "CreateTexture2D",
            hresult: openrecord_gpu::DXGI_ERROR_DEVICE_RESET,
        })
        .is_device_lost());
        assert!(!FrameError::Gpu(GpuError::PoolExhausted { in_use: 4, max: 4 }).is_device_lost());
    }
}
