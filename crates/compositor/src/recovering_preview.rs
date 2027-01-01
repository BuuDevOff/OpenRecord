//! A GPU preview renderer that survives the loss of its device
//! (ADR-0060 section 4, ADR-0106).
//!
//! [`RecoveringPreviewRenderer`] draws with a renderer made by a
//! [`DeviceFactory`] (on Windows, `D3d11PreviewFactory`: a Direct3D 11
//! device and a `D3d11PreviewRenderer` on it; elsewhere,
//! `WgpuPreviewFactory`) and with a fallback, the CPU
//! renderer, whenever that renderer cannot:
//!
//! - its device is made on the first frame, so neither the device nor the
//!   shaders delay start-up;
//! - a frame the GPU renderer fails is drawn by the fallback, so the
//!   preview never shows an error for it;
//! - when the failure comes from a lost device (removed, hung or reset, or
//!   the removed reason set), the loss is logged once, the renderer and
//!   everything it holds on the device are dropped, and the fallback draws
//!   until a new device is made, after the [`RecoveryPolicy`]'s delay;
//! - when no device can be made, the attempts back off and then stop: the
//!   fallback draws from then on.
//!
//! The preview writes nothing durable, so switching devices costs at most
//! a few frames drawn on the CPU (ADR-0060).

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use openrecord_application::ports::compositor::{
    CompositorError, PreviewTransition, PreviewTransitionRenderer, Scene,
};
use openrecord_application::ports::program::{PreviewRenderer, Rendered};
use openrecord_gpu::{
    DeviceEvent, DeviceFactory, DeviceLossStats, DeviceSupervisor, RecoveryPolicy,
};
use openrecord_media_core::{MediaClock, VideoFrame};
use tracing::{debug, info, warn};

/// Counters of a [`RecoveringPreviewRenderer`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RecoveryStats {
    /// The supervisor's: devices made, losses, restorations, failed
    /// attempts.
    pub device: DeviceLossStats,
    /// Frames the GPU renderer drew.
    pub gpu_frames: u64,
    /// Frames the fallback drew.
    pub fallback_frames: u64,
}

/// What draws while there is no device: scenes, and the fades and wipes
/// between them.
pub trait PreviewFallback: PreviewRenderer + PreviewTransitionRenderer {}

impl<T: PreviewRenderer + PreviewTransitionRenderer> PreviewFallback for T {}

/// A preview renderer on a supervised device, with a fallback (see the
/// module documentation).
pub struct RecoveringPreviewRenderer<F>
where
    F: DeviceFactory,
{
    supervisor: Mutex<DeviceSupervisor<F>>,
    fallback: Box<dyn PreviewFallback>,
    clock: Arc<dyn MediaClock>,
    gpu_frames: AtomicU64,
    fallback_frames: AtomicU64,
}

impl<F: DeviceFactory> fmt::Debug for RecoveringPreviewRenderer<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RecoveringPreviewRenderer")
            .field("stats", &self.stats())
            .finish_non_exhaustive()
    }
}

impl<F: DeviceFactory> RecoveringPreviewRenderer<F> {
    /// Draw with what `factory` makes, recovered as `policy` says, and
    /// with `fallback` meanwhile. Retry delays are measured on `clock`.
    #[must_use]
    pub fn new(
        factory: F,
        policy: RecoveryPolicy,
        fallback: Box<dyn PreviewFallback>,
        clock: Arc<dyn MediaClock>,
    ) -> Self {
        Self {
            supervisor: Mutex::new(DeviceSupervisor::new(factory, policy)),
            fallback,
            clock,
            gpu_frames: AtomicU64::new(0),
            fallback_frames: AtomicU64::new(0),
        }
    }

    /// Counters so far.
    #[must_use]
    pub fn stats(&self) -> RecoveryStats {
        RecoveryStats {
            device: self.supervisor().stats(),
            gpu_frames: self.gpu_frames.load(Ordering::Relaxed),
            fallback_frames: self.fallback_frames.load(Ordering::Relaxed),
        }
    }

    /// Whether the GPU renderer is in use now.
    #[must_use]
    pub fn on_gpu(&self) -> bool {
        self.supervisor().is_ready()
    }

    /// Try again at once on the next frame, after a give-up or during a
    /// retry delay (for a preview shown again, ADR-0060).
    pub fn retry_now(&self) {
        self.supervisor().reset();
    }

    fn now(&self) -> Duration {
        let nanos = self.clock.now().as_nanos().unwrap_or(0);
        Duration::from_nanos(u64::try_from(nanos).unwrap_or(0))
    }
}

impl<F: DeviceFactory> RecoveringPreviewRenderer<F> {
    fn supervisor(&self) -> MutexGuard<'_, DeviceSupervisor<F>> {
        // The supervisor's state stays consistent between calls: a panic
        // in a render leaves it usable.
        self.supervisor
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

fn report(events: Vec<DeviceEvent>) {
    for event in events {
        match event {
            DeviceEvent::Created => debug!("the program preview's GPU device was made"),
            DeviceEvent::Lost { reason } => warn!(
                %reason,
                "the GPU was lost: the program preview draws on the CPU until a new device is made"
            ),
            DeviceEvent::CreateFailed { error, attempt } => {
                if attempt == 1 {
                    warn!(%error, "no GPU device: the program preview draws on the CPU");
                } else {
                    debug!(%error, attempt, "no GPU device yet for the program preview");
                }
            }
            DeviceEvent::Restored { failed_attempts } => info!(
                failed_attempts,
                "the program preview draws on a new GPU device"
            ),
            DeviceEvent::GaveUp { attempts } => warn!(
                attempts,
                "no GPU device could be made: the program preview draws on the CPU from now on"
            ),
        }
    }
}

impl<F: DeviceFactory> RecoveringPreviewRenderer<F> {
    /// What `draw` draws on the device; `None` when there is none or it
    /// fails, and the fallback draws.
    fn on_the_device<R>(
        &self,
        draw: impl FnOnce(&F::Device) -> Result<R, CompositorError>,
    ) -> Option<R> {
        let now = self.now();
        let mut supervisor = self.supervisor();
        let drawn = match supervisor.device(now) {
            None => None,
            Some(gpu) => match draw(gpu) {
                Ok(rows) => Some(rows),
                Err(error) => {
                    if !supervisor.observe_failure(None, now) {
                        debug!(%error, "this preview frame is drawn on the CPU");
                    }
                    None
                }
            },
        };
        report(supervisor.take_events());
        drop(supervisor);
        let drawn_by = match &drawn {
            Some(_) => &self.gpu_frames,
            None => &self.fallback_frames,
        };
        drawn_by.fetch_add(1, Ordering::Relaxed);
        drawn
    }
}

impl<F> PreviewRenderer for RecoveringPreviewRenderer<F>
where
    F: DeviceFactory + Send,
    F::Device: PreviewRenderer + Send,
{
    fn render(
        &self,
        scene: &Scene,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CompositorError> {
        match self.on_the_device(|gpu| gpu.render(scene, sources, width, height)) {
            Some(rows) => Ok(rows),
            None => self.fallback.render(scene, sources, width, height),
        }
    }

    fn render_kept(
        &self,
        scene: &Scene,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Rendered, CompositorError> {
        match self.on_the_device(|gpu| gpu.render_kept(scene, sources, width, height)) {
            Some(drawn) => Ok(drawn),
            None => self
                .fallback
                .render(scene, sources, width, height)
                .map(Rendered::Rows),
        }
    }

    fn rest(&self) {
        self.supervisor().release();
    }
}

impl<F> PreviewTransitionRenderer for RecoveringPreviewRenderer<F>
where
    F: DeviceFactory + Send,
    F::Device: PreviewTransitionRenderer + Send,
{
    fn render_transition(
        &self,
        frame: &PreviewTransition<'_>,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CompositorError> {
        match self.on_the_device(|gpu| gpu.render_transition(frame, sources, width, height)) {
            Some(rows) => Ok(rows),
            None => self
                .fallback
                .render_transition(frame, sources, width, height),
        }
    }

    fn rest(&self) {
        self.supervisor().release();
    }
}

#[cfg(windows)]
pub use self::windows::D3d11PreviewFactory;

#[cfg(not(windows))]
pub use self::portable::WgpuPreviewFactory;

#[cfg(not(windows))]
mod portable {
    use std::time::Instant;

    use openrecord_gpu::portable::{AdapterPreference, WgpuDevice};
    use openrecord_gpu::{DeviceFactory, DeviceHealth, GpuError};
    use tracing::info;

    use crate::WgpuPreviewRenderer;

    /// Why the renderer's device was lost.
    impl DeviceHealth for WgpuPreviewRenderer {
        fn check_health(&self) -> Result<(), GpuError> {
            self.device().removed_reason()
        }
    }

    /// Makes a [`WgpuPreviewRenderer`] on the device the process shares on
    /// the adapter a preference picks (ADR-0355).
    #[derive(Debug, Clone, Copy)]
    pub struct WgpuPreviewFactory {
        /// Which adapter.
        pub preference: AdapterPreference,
    }

    impl DeviceFactory for WgpuPreviewFactory {
        type Device = WgpuPreviewRenderer;

        fn create(&mut self) -> Result<WgpuPreviewRenderer, GpuError> {
            let started = Instant::now();
            let device = WgpuDevice::shared(self.preference)?;
            let renderer = WgpuPreviewRenderer::new(device)
                .map_err(|error| GpuError::Invalid(error.to_string()))?;
            info!(
                adapter = %renderer.device().adapter().description,
                elapsed = ?started.elapsed(),
                "the program preview draws on the GPU"
            );
            Ok(renderer)
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::time::Instant;

    use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device};
    use openrecord_gpu::{DeviceFactory, DeviceHealth, GpuError};
    use tracing::info;

    use crate::D3d11PreviewRenderer;

    /// The removed reason of the renderer's device.
    impl DeviceHealth for D3d11PreviewRenderer {
        fn check_health(&self) -> Result<(), GpuError> {
            self.device().removed_reason()
        }
    }

    /// Makes a [`D3d11PreviewRenderer`] on the device the process shares on
    /// the adapter a preference picks (ADR-0355): every preview and the
    /// captures it draws are on that one.
    #[derive(Debug, Clone, Copy)]
    pub struct D3d11PreviewFactory {
        /// Which adapter.
        pub preference: AdapterPreference,
    }

    impl DeviceFactory for D3d11PreviewFactory {
        type Device = D3d11PreviewRenderer;

        fn create(&mut self) -> Result<D3d11PreviewRenderer, GpuError> {
            let started = Instant::now();
            let device = D3d11Device::shared(self.preference)?;
            // Each picture is read before the next is drawn: `on_the_device`
            // holds the supervisor through both. One place is enough.
            let renderer = D3d11PreviewRenderer::with_ring_depth(device, 1)
                .map_err(|error| GpuError::Invalid(error.to_string()))?;
            info!(
                adapter = %renderer.device().adapter().description,
                setup_ms = started.elapsed().as_millis(),
                "the program preview draws on the GPU"
            );
            Ok(renderer)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use openrecord_application::ports::compositor::{Layer, Rect};
    use openrecord_gpu::{DeviceHealth, GpuError, DXGI_ERROR_DEVICE_REMOVED};
    use openrecord_media_core::ManualMediaClock;

    use super::*;

    /// What the test does to the device in use.
    #[derive(Debug, Default)]
    struct Switches {
        /// Its device was removed.
        removed: AtomicBool,
        /// Its next render fails without the device being removed.
        fail_once: AtomicBool,
        /// Creations still to fail.
        creations_to_fail: AtomicU64,
        /// Devices made.
        made: AtomicU64,
    }

    /// Draws frames whose bytes are its device number.
    #[derive(Debug)]
    struct FakeGpu {
        number: u8,
        switches: Arc<Switches>,
    }

    impl DeviceHealth for FakeGpu {
        fn check_health(&self) -> Result<(), GpuError> {
            if self.switches.removed.load(Ordering::Relaxed) {
                Err(GpuError::DeviceRemoved {
                    call: "GetDeviceRemovedReason",
                    hresult: DXGI_ERROR_DEVICE_REMOVED,
                })
            } else {
                Ok(())
            }
        }
    }

    impl PreviewRenderer for FakeGpu {
        fn render(
            &self,
            _scene: &Scene,
            _sources: &[VideoFrame],
            width: u32,
            height: u32,
        ) -> Result<Vec<u8>, CompositorError> {
            if self.switches.removed.load(Ordering::Relaxed)
                || self.switches.fail_once.swap(false, Ordering::Relaxed)
            {
                return Err(CompositorError::Unsupported("Map failed".into()));
            }
            Ok(vec![
                self.number;
                usize::try_from(width * height * 4).unwrap()
            ])
        }
    }

    #[derive(Debug)]
    struct FakeFactory(Arc<Switches>);

    impl DeviceFactory for FakeFactory {
        type Device = FakeGpu;

        fn create(&mut self) -> Result<FakeGpu, GpuError> {
            let to_fail = &self.0.creations_to_fail;
            if to_fail.load(Ordering::Relaxed) > 0 {
                to_fail.fetch_sub(1, Ordering::Relaxed);
                return Err(GpuError::NoAdapter("fake".into()));
            }
            self.0.removed.store(false, Ordering::Relaxed);
            let number = self.0.made.fetch_add(1, Ordering::Relaxed) + 1;
            Ok(FakeGpu {
                number: u8::try_from(number).unwrap(),
                switches: Arc::clone(&self.0),
            })
        }
    }

    /// The CPU stand-in: frames of 0xCC.
    #[derive(Debug)]
    struct FakeCpu;

    impl PreviewTransitionRenderer for FakeCpu {
        fn render_transition(
            &self,
            frame: &PreviewTransition<'_>,
            sources: &[VideoFrame],
            width: u32,
            height: u32,
        ) -> Result<Vec<u8>, CompositorError> {
            self.render(frame.to, sources, width, height)
        }
    }

    impl PreviewRenderer for FakeCpu {
        fn render(
            &self,
            _scene: &Scene,
            _sources: &[VideoFrame],
            width: u32,
            height: u32,
        ) -> Result<Vec<u8>, CompositorError> {
            Ok(vec![0xCC; usize::try_from(width * height * 4).unwrap()])
        }
    }

    const CPU: u8 = 0xCC;

    const POLICY: RecoveryPolicy = RecoveryPolicy {
        first_retry: Duration::from_millis(100),
        max_retry: Duration::from_millis(400),
        max_attempts: Some(3),
    };

    struct Rig {
        clock: Arc<ManualMediaClock>,
        switches: Arc<Switches>,
        renderer: RecoveringPreviewRenderer<FakeFactory>,
        scene: Scene,
    }

    fn rig() -> Rig {
        let clock = Arc::new(ManualMediaClock::new());
        let switches = Arc::new(Switches::default());
        let renderer = RecoveringPreviewRenderer::new(
            FakeFactory(Arc::clone(&switches)),
            POLICY,
            Box::new(FakeCpu),
            Arc::clone(&clock) as Arc<dyn MediaClock>,
        );
        Rig {
            clock,
            switches,
            renderer,
            scene: Scene {
                background: [0, 0, 0],
                layers: vec![Layer::new(0, Rect::new(0.0, 0.0, 2.0, 2.0))],
            },
        }
    }

    impl Rig {
        /// Draw one frame 10 ms after the last; who drew it.
        fn frame(&self) -> u8 {
            self.clock.advance(Duration::from_millis(10));
            let rows = self.renderer.render(&self.scene, &[], 2, 2).unwrap();
            assert_eq!(rows.len(), 16);
            rows[0]
        }
    }

    #[test]
    fn a_lost_device_is_replaced_and_the_cpu_draws_meanwhile() {
        let rig = rig();
        assert_eq!(rig.frame(), 1);
        assert_eq!(rig.frame(), 1);
        assert!(rig.renderer.on_gpu());
        // The device is removed: that frame, and those of the next 100 ms,
        // are drawn on the CPU; then a new device draws.
        rig.switches.removed.store(true, Ordering::Relaxed);
        let frames: Vec<u8> = (0..14).map(|_| rig.frame()).collect();
        assert_eq!(frames[..10], [CPU; 10]);
        assert_eq!(frames[10..], [2; 4]);
        let stats = rig.renderer.stats();
        assert_eq!(stats.device.losses, 1);
        assert_eq!(stats.device.restored, 1);
        assert_eq!(stats.device.created, 2);
        assert_eq!((stats.gpu_frames, stats.fallback_frames), (6, 10));
    }

    #[test]
    fn a_preview_at_rest_holds_no_device_and_draws_on_a_new_one_at_once() {
        let rig = rig();
        assert_eq!(rig.frame(), 1);
        rig.renderer.rest();
        assert!(!rig.renderer.on_gpu());
        // The next frame is the card's: the CPU draws none in between.
        assert_eq!(rig.frame(), 2);
        let stats = rig.renderer.stats();
        assert_eq!((stats.device.losses, stats.fallback_frames), (0, 0));
    }

    #[test]
    fn a_failed_frame_that_is_no_loss_keeps_the_device() {
        let rig = rig();
        assert_eq!(rig.frame(), 1);
        rig.switches.fail_once.store(true, Ordering::Relaxed);
        assert_eq!(rig.frame(), CPU);
        assert_eq!(rig.frame(), 1);
        let stats = rig.renderer.stats();
        assert_eq!(stats.device.losses, 0);
        assert_eq!(stats.device.created, 1);
    }

    #[test]
    fn no_device_means_the_cpu_draws_and_the_attempts_stop() {
        let rig = rig();
        rig.switches.creations_to_fail.store(100, Ordering::Relaxed);
        let frames: Vec<u8> = (0..200).map(|_| rig.frame()).collect();
        assert!(frames.iter().all(|byte| *byte == CPU));
        // Attempts at 10, 110 and 310 ms, then none.
        assert_eq!(rig.switches.creations_to_fail.load(Ordering::Relaxed), 97);
        assert_eq!(rig.renderer.stats().device.failed_attempts, 3);
        assert!(!rig.renderer.on_gpu());
        // A retry asked for (the preview shown again) tries at once.
        rig.switches.creations_to_fail.store(0, Ordering::Relaxed);
        rig.renderer.retry_now();
        assert_eq!(rig.frame(), 1);
    }

    #[test]
    fn a_device_made_late_takes_over() {
        let rig = rig();
        rig.switches.creations_to_fail.store(1, Ordering::Relaxed);
        assert_eq!(rig.frame(), CPU);
        let frames: Vec<u8> = (0..10).map(|_| rig.frame()).collect();
        assert_eq!(frames[..9], [CPU; 9]);
        assert_eq!(frames[9], 1);
        assert_eq!(rig.renderer.stats().device.restored, 1);
    }
}
