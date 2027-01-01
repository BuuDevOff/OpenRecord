//! Open Record — compositor.
//!
//! Implements the port of [`openrecord_application::ports::compositor`]:
//!
//! - [`CpuConverter`] (ADR-0011): the bounded CPU fallback that scales and
//!   converts one captured frame onto a canvas.
//! - [`Scene`] and [`CpuSceneCompositor`]: layers with transform, crop,
//!   scale, rotation, opacity and blending, rendered on the CPU. It is the
//!   reference the GPU compositor is tested against. Layers carry the
//!   port's `BlendMode` (ADR-0103); `compose_blended` can override it per
//!   layer with a [`LayerBlend`], and `compose_filtered` passes each
//!   layer's source through its filter chain first (ADR-0127).
//! - `D3d11Compositor` (Windows, ADR-0017): the same fit conversion and
//!   scenes on the shared Direct3D 11 device, producing NV12 textures for
//!   the hardware encoder without leaving the GPU.
//! - `WgpuCompositor` and `WgpuPreviewRenderer` (Linux and macOS,
//!   ADR-0393): the same scenes on Vulkan and Metal, from CPU frames and
//!   back to them.
//! - [`CpuPreviewRenderer`] (ADR-0028): the program preview drawn on the
//!   CPU, and [`TimedPreviewRenderer`], which measures any preview
//!   renderer (ADR-0030).
//! - `D3d11PreviewRenderer` (Windows, ADR-0030): the program preview drawn
//!   on the Direct3D 11 device, read back at the preview's size only.
//! - [`Transition`]: cut, fade and wipe between two scenes, driven by
//!   media time, drawn by
//!   [`CpuSceneCompositor::compose_transition`] and its Direct3D 11
//!   mirror (ADR-0079); and the [`Stinger`], frames with alpha over the
//!   switch with a cut point, drawn by
//!   [`CpuSceneCompositor::compose_stinger`] and on Direct3D 11 as one
//!   more layer (ADR-0141), and made of a folder's frames by
//!   [`FolderStingerLoader`] (ADR-0194). Both compositors draw a studio
//!   fade or wipe through the port's `TransitionComposer`, for the program
//!   canvas (ADR-0260).
//!
//! - [`filters`]: color correction, chroma key and image mask on one
//!   source image, the CPU reference of `D3d11SourceFilters` (Windows),
//!   which runs them on the Direct3D 11 device, and
//!   [`filters::filter_scene`], which attaches chains of them to scene
//!   layers (ADR-0127).
//! - [`SystemFontText`]: text sources drawn into RGBA frames with the
//!   system fonts, which the compositors place like still images
//!   (ADR-0139).
//! - [`SystemFontChatWidget`]: chat widget sources drawn into RGBA frames
//!   the same way (ADR-0232).
//! - [`SystemFontAlertWidget`]: alert widget sources drawn into RGBA
//!   frames the same way, one alert at a time (ADR-0239).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod alert_widget;
mod blend;
mod chat_widget;
mod cpu;
mod cpu_scene;
#[cfg(windows)]
mod d3d11;
#[cfg(windows)]
mod d3d11_effects;
#[cfg(windows)]
mod d3d11_filters;
#[cfg(windows)]
mod d3d11_hdr;
#[cfg(windows)]
mod d3d11_preview;
#[cfg(windows)]
mod d3d11_uploads;
mod effect_room;
mod effects;
mod engine_params;
pub mod filters;
pub mod hdr;
mod kept_uploads;
mod on_the_card;
mod preview;
mod preview_effects;
mod preview_throttle;
mod preview_timing;
mod program_transition;
mod recovering_preview;
mod sampling;
mod scene;
mod stills;
mod stinger;
mod stinger_loader;
mod text;
mod transition;
#[cfg(not(windows))]
mod wgpu_compositor;
#[cfg(not(windows))]
mod wgpu_effects;
#[cfg(not(windows))]
mod wgpu_preview;
#[cfg(not(windows))]
mod wgpu_uploads;
mod wrap;

#[cfg(windows)]
pub use effects::D3d11EffectCompiler;
#[cfg(not(windows))]
pub use effects::WgpuEffectCompiler;

pub use alert_widget::SystemFontAlertWidget;
pub use blend::LayerBlend;
pub use chat_widget::SystemFontChatWidget;
pub use cpu::CpuConverter;
pub use cpu_scene::CpuSceneCompositor;
#[cfg(windows)]
pub use d3d11::{D3d11Compositor, DEFAULT_OUTPUT_TEXTURES, MAX_OUTPUT_TEXTURES};
#[cfg(windows)]
pub use d3d11_filters::{D3d11SourceFilters, FilterTextures, MAX_FILTER_OUTPUTS};
#[cfg(windows)]
pub use d3d11_hdr::{p010_params, D3d11HdrConverter};
#[cfg(windows)]
pub use d3d11_preview::{
    late_reads, presents_not_taken, D3d11PreviewRenderer, D3d11PreviewStats,
};
pub use on_the_card::{ReadBackPreviewRenderer, SharedDeviceFilterer};
#[cfg(windows)]
pub use openrecord_gpu::d3d11::{GpuPassTimes, PreviewStats, PreviewTicket, ReadWait};
pub use preview::CpuPreviewRenderer;
pub use preview_effects::CpuSceneFilterer;
pub use preview_throttle::{
    GaugeConfig, PressureGauge, PreviewPressure, PreviewPressureSignal, PreviewThrottle,
    ThrottleConfig, ThrottleStats, ThrottledPreviewRenderer,
};
pub use preview_timing::{CaptureAge, RenderTiming, Summary, TimedPreviewRenderer, SUMMARY_PERIOD};
#[cfg(windows)]
pub use recovering_preview::D3d11PreviewFactory;
#[cfg(not(windows))]
pub use recovering_preview::WgpuPreviewFactory;
pub use recovering_preview::{PreviewFallback, RecoveringPreviewRenderer, RecoveryStats};
pub use scene::{BlendMode, ClipEdge, Crop, Layer, LayerClip, Rect, Scene};
pub use stinger::{Stinger, StingerStep};
pub use stinger_loader::FolderStingerLoader;
pub use text::{SystemFontText, MAX_TEXT_PIXELS, MAX_TEXT_SIDE};
pub use transition::{Transition, TransitionKind, WipeDirection, STUDIO_WIPE_SOFTNESS};
#[cfg(not(windows))]
pub use wgpu_compositor::WgpuCompositor;
#[cfg(not(windows))]
pub use wgpu_preview::{WgpuPreviewRenderer, WgpuPreviewStats};
