//! Linux and macOS: scenes are composed on the graphics card through Vulkan
//! or Metal (ADR-0393), or by the reference compositor on the processor
//! where there is no card. The encoder of the system is VA-API's on Linux
//! ([`vaapi`], ADR-0388); macOS has none yet ([`none`]).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use openrecord_application::ports::compositor::{
    CanvasFormat, CompositorError, FrameConverter, LayerFilter, ProgramTransition, Scene,
    SceneComposer, SceneFilterer, TransitionComposer,
};
use openrecord_application::ports::encoding::EncodingPort;
use openrecord_application::services::encoder_settings::encoder_choice::PassedOver;
use openrecord_application::services::encoder_settings::output::EncoderControls;
use openrecord_compositor::{CpuConverter, CpuSceneCompositor, CpuSceneFilterer, WgpuCompositor};
use openrecord_gpu::{portable as card, GpuError, TransferStats};
use openrecord_media_core::{Timestamp, VideoFrame};
use tracing::{info, warn};

#[cfg(not(target_os = "linux"))]
mod none;
#[cfg(target_os = "linux")]
mod vaapi;

#[cfg(not(target_os = "linux"))]
use none as encoder;
#[cfg(target_os = "linux")]
use vaapi as encoder;

pub(in crate::recording) use encoder::{controls, listed, SystemEncoder, HARDWARE_ENCODER_ID};

/// The PCI vendor id of NVIDIA.
pub(in crate::recording) const NVIDIA_VENDOR_ID: u32 = 0x10DE;

/// The storage of frames kept on a device; none is here.
pub(in crate::recording) const BACKEND: &str = "none";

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
    /// PCI vendor id, 0 for the processor and where the system does not
    /// tell it.
    pub vendor_id: u32,
    /// PCI device id, 0 as the vendor's.
    pub device_id: u32,
    /// Its identifier on this computer.
    pub luid: i64,
    /// Memory of its own, in bytes; 0, as Vulkan and Metal do not tell it.
    pub dedicated_video_memory: u64,
    /// Whether it draws on the processor.
    pub software: bool,
}

impl AdapterInfo {
    fn processor() -> Self {
        Self {
            description: "Processor".to_owned(),
            vendor_id: 0,
            device_id: 0,
            luid: 0,
            dedicated_video_memory: 0,
            software: true,
        }
    }
}

impl From<&card::AdapterInfo> for AdapterInfo {
    fn from(card: &card::AdapterInfo) -> Self {
        Self {
            description: card.description.clone(),
            vendor_id: card.vendor_id,
            device_id: card.device_id,
            luid: card.id,
            dedicated_video_memory: 0,
            software: card.software,
        }
    }
}

/// Which adapter a device is made on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::recording) enum AdapterPreference {
    /// The system's first graphics card, or the processor without one.
    Default,
    /// The first of this vendor, for an encoder of its own. None is reached
    /// on these systems.
    Vendor(u32),
    /// This one, for its video encoder.
    Video(i64),
    /// This one.
    Adapter(i64),
    /// The processor.
    Warp,
}

/// The graphics cards of this computer: those that draw, then those that
/// only encode here, too old for the graphics API or without its driver.
#[allow(clippy::unnecessary_wraps)] // As on Windows, where listing fails.
pub(in crate::recording) fn enumerate_adapters() -> Result<Vec<AdapterInfo>, GpuError> {
    let mut cards: Vec<AdapterInfo> = card::enumerate_adapters()
        .iter()
        .map(AdapterInfo::from)
        .collect();
    let unseen = encoder::cards_unseen(&cards);
    cards.extend(unseen);
    Ok(cards)
}

/// What a scene is composed on: a graphics card through Vulkan or Metal
/// (ADR-0393), or the processor, which is never lost.
#[derive(Debug)]
pub(in crate::recording) struct Device {
    id: DeviceId,
    adapter: AdapterInfo,
    card: Option<Arc<card::WgpuDevice>>,
}

impl Device {
    /// The device `preference` picks.
    ///
    /// # Errors
    ///
    /// [`GpuError::NoAdapter`] for a card of a given vendor, and why a card
    /// that was named cannot be used.
    pub(in crate::recording) fn create(
        preference: AdapterPreference,
    ) -> Result<Arc<Self>, GpuError> {
        let card = match preference {
            AdapterPreference::Vendor(vendor) => {
                return Err(GpuError::NoAdapter(format!("vendor {vendor:#06x}")));
            }
            AdapterPreference::Warp => None,
            AdapterPreference::Default => {
                card::WgpuDevice::create(card::AdapterPreference::Default)
                    .inspect_err(|error| info!(%error, "scenes are composed on the processor"))
                    .ok()
            }
            AdapterPreference::Video(id) | AdapterPreference::Adapter(id) => {
                if let Some(encoding) = encoder::card_unseen(id) {
                    // It encodes what another card, or the processor, draws.
                    let drawing = Self::create(AdapterPreference::Default)?;
                    return Ok(Arc::new(Self {
                        adapter: encoding,
                        ..Self::of(drawing.card.clone())
                    }));
                }
                Some(card::WgpuDevice::create(card::AdapterPreference::Adapter(
                    id,
                ))?)
            }
        };
        Ok(Arc::new(Self::of(card)))
    }

    fn of(card: Option<Arc<card::WgpuDevice>>) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            id: DeviceId(NEXT.fetch_add(1, Ordering::Relaxed)),
            adapter: card
                .as_ref()
                .map_or_else(AdapterInfo::processor, |card| card.adapter().into()),
            card,
        }
    }

    pub(in crate::recording) const fn id(&self) -> DeviceId {
        self.id
    }

    pub(in crate::recording) const fn adapter(&self) -> &AdapterInfo {
        &self.adapter
    }

    /// Why the card was lost, if it was.
    pub(in crate::recording) fn removed_reason(&self) -> Result<(), GpuError> {
        self.card
            .as_ref()
            .map_or(Ok(()), |card| card.removed_reason())
    }

    /// Give back the memory nothing uses between two pipelines.
    pub(in crate::recording) fn trim(&self) {
        if let Some(card) = &self.card {
            card.trim();
        }
    }

    /// What was copied to and from the card.
    pub(in crate::recording) fn transfers(&self) -> TransferStats {
        self.card
            .as_ref()
            .map_or_else(TransferStats::default, |card| card.transfers())
    }
}

/// `frame`, which both engines give in CPU memory.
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
    engine: Engine,
}

/// What draws the pictures.
#[derive(Debug)]
enum Engine {
    Card(Box<WgpuCompositor>),
    Processor {
        scenes: CpuSceneCompositor,
        frames: CpuConverter,
        filters: CpuSceneFilterer,
    },
}

impl Compositor {
    /// The compositor of `canvas`, on the processor where the card does not
    /// take that canvas.
    ///
    /// # Errors
    ///
    /// Why the canvas cannot be composed.
    pub(in crate::recording) fn new(
        device: Arc<Device>,
        canvas: CanvasFormat,
    ) -> Result<Self, CompositorError> {
        let card = device.card.as_ref().and_then(|card| {
            WgpuCompositor::new(Arc::clone(card), canvas)
                .inspect_err(|error| warn!(%error, "this canvas is composed on the processor"))
                .ok()
        });
        let engine = match card {
            Some(card) => Engine::Card(Box::new(card)),
            None => Engine::Processor {
                scenes: CpuSceneCompositor::new(canvas)?,
                frames: CpuConverter::new(canvas)?,
                filters: CpuSceneFilterer::new(),
            },
        };
        Ok(Self {
            device,
            canvas,
            engine,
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
        match &mut self.engine {
            Engine::Card(card) => card.filter_scene(scene, filters, sources),
            Engine::Processor { filters: cpu, .. } => cpu.filter_scene(scene, filters, sources),
        }
    }
}

impl FrameConverter for Compositor {
    fn canvas(&self) -> CanvasFormat {
        self.canvas
    }

    fn convert(&mut self, frame: &VideoFrame) -> Result<VideoFrame, CompositorError> {
        match &mut self.engine {
            Engine::Card(card) => card.convert(frame),
            Engine::Processor { frames, .. } => frames.convert(frame),
        }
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
        match &mut self.engine {
            Engine::Card(card) => card.compose(scene, sources, pts),
            Engine::Processor { scenes, .. } => scenes.compose(scene, sources, pts),
        }
    }
}

impl TransitionComposer for Compositor {
    fn compose_transition(
        &mut self,
        frame: &ProgramTransition<'_>,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        match &mut self.engine {
            Engine::Card(card) => {
                TransitionComposer::compose_transition(&mut **card, frame, sources, pts)
            }
            Engine::Processor { scenes, .. } => {
                TransitionComposer::compose_transition(scenes, frame, sources, pts)
            }
        }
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
