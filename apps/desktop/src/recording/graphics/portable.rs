//! Linux and macOS: scenes are composed in CPU memory by the reference
//! compositor, and no encoder of the system is offered yet.

use std::future::{ready, Future};
use std::num::NonZeroU8;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use openrecord_application::ports::compositor::{
    CanvasFormat, CompositorError, FrameConverter, LayerFilter, ProgramTransition, Scene,
    SceneComposer, SceneFilterer, TransitionComposer,
};
use openrecord_application::ports::encoding::{
    AudioEncoder, AudioEncoderConfig, BackendDescriptor, BackendId, EncoderError, EncodingPort,
    RateControlMode, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::services::encoder_settings::encoder_choice::PassedOver;
use openrecord_application::services::encoder_settings::output::EncoderControls;
use openrecord_application::ApplicationError;
use openrecord_compositor::{CpuConverter, CpuSceneCompositor, CpuSceneFilterer};
use openrecord_gpu::{GpuError, TransferStats};
use openrecord_media_core::{Timestamp, VideoFrame};

/// The PCI vendor id of NVIDIA.
pub(in crate::recording) const NVIDIA_VENDOR_ID: u32 = 0x10DE;

/// The storage of frames kept on a device; none is here.
pub(in crate::recording) const BACKEND: &str = "none";

/// The encoder of a graphics card, reached through the system.
pub(in crate::recording) const HARDWARE_ENCODER_ID: &str = "system.hardware";

/// The encoder of the system that runs on the processor.
pub(in crate::recording) const SOFTWARE_ENCODER_ID: &str = "system.software";

/// No encoder of these systems reads composed textures yet: each takes
/// CPU frames.
pub(in crate::recording) const ENCODER_READS_TEXTURES: bool = false;

/// Identifies one device of the process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::recording) struct DeviceId(u64);

/// What a scene is composed on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::recording) struct AdapterInfo {
    /// Its name.
    pub description: String,
    /// PCI vendor id, 0 for the processor.
    pub vendor_id: u32,
    /// PCI device id, 0 for the processor.
    pub device_id: u32,
    /// Its identifier on this computer.
    pub luid: i64,
    /// Memory of its own, in bytes.
    pub dedicated_video_memory: u64,
    /// Whether it draws on the processor.
    pub software: bool,
}

/// Which adapter a device is made on. The processor stands for all but an
/// NVIDIA card asked for by its vendor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::recording) enum AdapterPreference {
    /// The system's first.
    Default,
    /// The first of this vendor.
    Vendor(u32),
    /// This one, for its video encoder.
    Video(i64),
    /// This one.
    Adapter(i64),
    /// The processor.
    Warp,
}

/// No graphics card is listed on these systems yet.
#[allow(clippy::unnecessary_wraps)] // As on Windows, where listing fails.
pub(in crate::recording) fn enumerate_adapters() -> Result<Vec<AdapterInfo>, GpuError> {
    Ok(Vec::new())
}

/// The processor, standing for the device a scene is composed on. It is
/// never lost.
#[derive(Debug)]
pub(in crate::recording) struct Device {
    id: DeviceId,
    adapter: AdapterInfo,
}

impl Device {
    /// The device `preference` picks.
    ///
    /// # Errors
    ///
    /// [`GpuError::NoAdapter`] for a card of a given vendor.
    pub(in crate::recording) fn create(
        preference: AdapterPreference,
    ) -> Result<Arc<Self>, GpuError> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        if let AdapterPreference::Vendor(vendor) = preference {
            return Err(GpuError::NoAdapter(format!("vendor {vendor:#06x}")));
        }
        Ok(Arc::new(Self {
            id: DeviceId(NEXT.fetch_add(1, Ordering::Relaxed)),
            adapter: AdapterInfo {
                description: "Processor".to_owned(),
                vendor_id: 0,
                device_id: 0,
                luid: 0,
                dedicated_video_memory: 0,
                software: true,
            },
        }))
    }

    pub(in crate::recording) const fn id(&self) -> DeviceId {
        self.id
    }

    pub(in crate::recording) const fn adapter(&self) -> &AdapterInfo {
        &self.adapter
    }

    #[allow(clippy::unnecessary_wraps, clippy::unused_self)] // As on Windows.
    pub(in crate::recording) const fn removed_reason(&self) -> Result<(), GpuError> {
        Ok(())
    }

    /// Nothing is kept between two pipelines.
    #[allow(clippy::unused_self)] // As on Windows.
    pub(in crate::recording) const fn trim(&self) {}

    /// Nothing leaves CPU memory.
    #[allow(clippy::unused_self)] // As on Windows.
    pub(in crate::recording) fn transfers(&self) -> TransferStats {
        TransferStats::default()
    }
}

/// `frame`, in CPU memory as it was composed there.
#[allow(clippy::unnecessary_wraps)] // As on Windows, where reading fails.
pub(in crate::recording) fn read_back(
    _device: &Device,
    frame: &VideoFrame,
) -> Result<VideoFrame, CompositorError> {
    Ok(frame.clone())
}

/// The compositor of a canvas on a [`Device`].
#[derive(Debug)]
pub(in crate::recording) struct Compositor {
    device: Arc<Device>,
    canvas: CanvasFormat,
    scenes: CpuSceneCompositor,
    frames: CpuConverter,
    filters: CpuSceneFilterer,
}

impl Compositor {
    /// The compositor of `canvas`.
    ///
    /// # Errors
    ///
    /// Why the canvas cannot be composed.
    pub(in crate::recording) fn new(
        device: Arc<Device>,
        canvas: CanvasFormat,
    ) -> Result<Self, CompositorError> {
        Ok(Self {
            device,
            canvas,
            scenes: CpuSceneCompositor::new(canvas)?,
            frames: CpuConverter::new(canvas)?,
            filters: CpuSceneFilterer::new(),
        })
    }

    pub(in crate::recording) const fn device(&self) -> &Arc<Device> {
        &self.device
    }

    /// `scene` with its layers passed through `filters`.
    ///
    /// # Errors
    ///
    /// Why a layer cannot be filtered.
    pub(in crate::recording) fn filter_scene(
        &mut self,
        scene: &Scene,
        filters: &[Vec<LayerFilter>],
        sources: &[VideoFrame],
    ) -> Result<(Scene, Vec<VideoFrame>), CompositorError> {
        self.filters.filter_scene(scene, filters, sources)
    }
}

impl FrameConverter for Compositor {
    fn canvas(&self) -> CanvasFormat {
        self.canvas
    }

    fn convert(&mut self, frame: &VideoFrame) -> Result<VideoFrame, CompositorError> {
        self.frames.convert(frame)
    }
}

impl SceneComposer for Compositor {
    fn canvas(&self) -> CanvasFormat {
        self.canvas
    }

    fn compose(
        &mut self,
        scene: &Scene,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        self.scenes.compose(scene, sources, pts)
    }
}

impl TransitionComposer for Compositor {
    fn compose_transition(
        &mut self,
        frame: &ProgramTransition<'_>,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        TransitionComposer::compose_transition(&mut self.scenes, frame, sources, pts)
    }
}

/// The H.264 encoder of the system. None is offered yet.
#[derive(Debug, Clone, Copy, Default)]
pub(in crate::recording) struct SystemEncoder;

impl SystemEncoder {
    pub(in crate::recording) const fn new() -> Self {
        Self
    }

    /// The encoders of the adapter with this identifier.
    pub(in crate::recording) const fn on_adapter(_adapter: i64) -> Self {
        Self
    }

    /// Run the system's software encoder on this many threads.
    #[must_use]
    pub(in crate::recording) const fn with_software_threads(
        self,
        _threads: Option<NonZeroU8>,
    ) -> Self {
        self
    }

    /// Whether `backend` encodes `config` here and can switch to `then`.
    ///
    /// # Errors
    ///
    /// Always, as no encoder is offered.
    #[allow(
        clippy::unused_self,
        clippy::needless_pass_by_value,
        clippy::trivially_copy_pass_by_ref
    )] // As on Windows.
    pub(in crate::recording) fn trial(
        &self,
        backend: &BackendId,
        _config: VideoEncoderConfig,
        _then: RateControlMode,
    ) -> Result<(), EncoderError> {
        Err(not_offered(backend))
    }
}

fn not_offered(backend: &BackendId) -> EncoderError {
    EncoderError::UnsupportedConfig(format!("{backend} is not offered on this system"))
}

/// The encoders `backend` lists.
#[allow(clippy::trivially_copy_pass_by_ref)] // As on Windows.
pub(in crate::recording) const fn listed(_backend: &SystemEncoder) -> Vec<BackendDescriptor> {
    Vec::new()
}

/// What an async method of the port returns.
type Reply<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

// `async_trait` written out: the app does not depend on the macro.
impl EncodingPort for SystemEncoder {
    fn describe_backends<'port, 'reply>(
        &'port self,
    ) -> Reply<'reply, Result<Vec<BackendDescriptor>, ApplicationError>>
    where
        'port: 'reply,
        Self: 'reply,
    {
        Box::pin(ready(Ok(listed(self))))
    }

    fn open_video_encoder<'port, 'id, 'reply>(
        &'port self,
        backend: &'id BackendId,
        _config: VideoEncoderConfig,
    ) -> Reply<'reply, Result<Box<dyn VideoEncoder + Send>, EncoderError>>
    where
        'port: 'reply,
        'id: 'reply,
        Self: 'reply,
    {
        Box::pin(ready(Err(not_offered(backend))))
    }

    fn open_audio_encoder<'port, 'id, 'reply>(
        &'port self,
        backend: &'id BackendId,
        _config: AudioEncoderConfig,
    ) -> Reply<'reply, Result<Box<dyn AudioEncoder + Send>, EncoderError>>
    where
        'port: 'reply,
        'id: 'reply,
        Self: 'reply,
    {
        Box::pin(ready(Err(not_offered(backend))))
    }
}

/// No path here asks for NVENC, which needs a device this module never
/// makes ([`nvenc_h264_device`]); the port of the system's encoder stands
/// in.
pub(in crate::recording) fn nvenc(_device: &Arc<Device>) -> Box<dyn EncodingPort> {
    Box::new(SystemEncoder::new())
}

/// NVENC is not reached on these systems yet.
///
/// # Errors
///
/// Always [`PassedOver::NoNvidia`].
pub(in crate::recording) const fn nvenc_h264_device(
    _adapter: AdapterPreference,
) -> Result<(Arc<Device>, EncoderControls), PassedOver> {
    Err(PassedOver::NoNvidia)
}
