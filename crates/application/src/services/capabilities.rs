//! The capability report and the fallbacks it implies (`TASK.md` 3.2,
//! ADR-0167).
//!
//! [`CapabilityFacts::gather`] asks the three probes of
//! [`crate::ports::system_capabilities`]; [`plan`] turns the facts into the
//! path each part of the pipeline takes when what it prefers is missing,
//! and [`notices`] into what the user is told. Both are pure: the same
//! facts always give the same plan.
//!
//! The fallbacks, from the preferred path down:
//!
//! - Display capture: Windows.Graphics.Capture, then DXGI Desktop
//!   Duplication (displays only, no window capture), then nothing.
//! - Drawing: a Direct3D 11 device on the default hardware adapter, then
//!   one on WARP (slow, with a warning), then nothing.
//! - Video encoding: NVENC when its driver is installed and a hardware
//!   NVIDIA adapter is there, the software encoder otherwise.
//! - Window surfaces: translucent when the system composes them, opaque
//!   when it does not. Reported only: the window's backdrop keeps its own
//!   settings.
//!
//! A probe that could not run ("unknown") never triggers a fallback by
//! itself: on platforms without a probe the plan says so instead of
//! guessing.

use std::sync::Arc;

use tracing::info;

use crate::ports::system_capabilities::{
    Availability, CaptureCapabilities, Direct3d11Facts, EncoderCapabilities, FeatureLevel,
    GpuAdapter, NvencPresence, OsFamily, OsVersion, PlatformCapabilities, ScreenCaptureFacts,
    WINDOWS_11_BUILD,
};

/// Everything the probes found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CapabilityFacts {
    /// The running operating system, `None` when it could not be read.
    pub os: Option<OsVersion>,
    /// Every graphics adapter, the default one first.
    pub adapters: Vec<GpuAdapter>,
    /// What Direct3D 11 offers, `None` on a platform without it.
    pub direct3d11: Option<Direct3d11Facts>,
    /// The ways to capture a display.
    pub screen_capture: ScreenCaptureFacts,
    /// Whether the NVIDIA encoder's driver is installed.
    pub nvenc: NvencPresence,
    /// Whether windows can be translucent.
    pub transparency: Availability,
}

impl CapabilityFacts {
    /// Ask each probe once. Blocks while drivers load: call it off the UI
    /// thread.
    #[must_use]
    pub fn gather(
        platform: &dyn PlatformCapabilities,
        capture: &dyn CaptureCapabilities,
        encoders: &dyn EncoderCapabilities,
    ) -> Self {
        Self {
            os: platform.os_version(),
            adapters: capture.adapters(),
            direct3d11: capture.direct3d11(),
            screen_capture: capture.screen_capture(),
            nvenc: encoders.nvenc(),
            transparency: platform.window_transparency(),
        }
    }

    /// The default adapter: the first one listed.
    #[must_use]
    pub fn default_adapter(&self) -> Option<&GpuAdapter> {
        self.adapters.first()
    }
}

/// How displays are captured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapturePath {
    /// Windows.Graphics.Capture: displays and windows.
    WindowsGraphicsCapture,
    /// DXGI Desktop Duplication: displays only.
    DesktopDuplication,
    /// Neither way was probed on this platform.
    NotProbed,
    /// No way to capture a display was found.
    Unavailable,
}

/// Where the compositor and the previews draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RenderPath {
    /// A Direct3D 11 device on the default hardware adapter.
    Hardware(FeatureLevel),
    /// A Direct3D 11 device on WARP, the software rasterizer.
    Warp,
    /// Not a Direct3D platform: no probe answers here yet.
    NotProbed,
    /// No Direct3D 11 device can be created.
    Unavailable,
}

/// Which video encoder recordings and streams use by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EncoderPath {
    /// NVIDIA NVENC.
    Nvenc,
    /// The H.264 encoder Windows lists first that passes a trial: the
    /// graphics driver's, or Windows' software one (ADR-0324). Which of
    /// the two is known only once an output or the Output page asked.
    Windows,
    /// The software encoder, which runs everywhere.
    Software,
    /// Off Windows, where only the outputs look for VA-API or VideoToolbox.
    NotProbed,
}

/// How the window's surfaces are drawn, as the facts suggest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SurfacePath {
    /// Glass: the system composes translucent windows.
    Translucent,
    /// Opaque surfaces: the system cannot compose translucent windows.
    Opaque,
}

/// The path each part takes on this machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FallbackPlan {
    /// How displays are captured.
    pub capture: CapturePath,
    /// Where drawing happens.
    pub render: RenderPath,
    /// The default video encoder.
    pub encoder: EncoderPath,
    /// How the window's surfaces are drawn.
    pub surfaces: SurfacePath,
}

/// How a display is captured: WGC first, duplication when WGC is missing,
/// and nothing only when both probes found nothing.
#[must_use]
pub fn choose_capture(facts: &ScreenCaptureFacts) -> CapturePath {
    use Availability::{Available, Unavailable, Unknown};
    match (facts.windows_graphics_capture, facts.desktop_duplication) {
        (Available, _) => CapturePath::WindowsGraphicsCapture,
        (_, Available) => CapturePath::DesktopDuplication,
        (Unavailable, Unavailable) => CapturePath::Unavailable,
        (Unknown, _) | (_, Unknown) => CapturePath::NotProbed,
    }
}

/// Where drawing happens: the hardware device first, WARP when no hardware
/// device can be created.
#[must_use]
pub fn choose_render(direct3d11: Option<Direct3d11Facts>) -> RenderPath {
    let Some(facts) = direct3d11 else {
        return RenderPath::NotProbed;
    };
    match (facts.hardware, facts.warp) {
        (Some(level), _) => RenderPath::Hardware(level),
        (None, Availability::Available) => RenderPath::Warp,
        (None, _) => RenderPath::Unavailable,
    }
}

/// The default encoder: NVENC needs its driver library, a hardware NVIDIA
/// adapter and a hardware Direct3D 11 device to hand it textures; without
/// them, Windows' encoder takes the frames of any Direct3D 11 device. Off
/// Windows NVENC needs its driver only.
#[must_use]
pub fn choose_encoder(
    nvenc: NvencPresence,
    adapters: &[GpuAdapter],
    render: RenderPath,
) -> EncoderPath {
    let driver = matches!(nvenc, NvencPresence::Present { .. });
    let adapter = adapters.iter().any(GpuAdapter::is_nvidia_hardware);
    let device = matches!(render, RenderPath::Hardware(_));
    if render == RenderPath::NotProbed {
        if driver {
            EncoderPath::Nvenc
        } else {
            EncoderPath::NotProbed
        }
    } else if driver && adapter && device {
        EncoderPath::Nvenc
    } else if device || render == RenderPath::Warp {
        EncoderPath::Windows
    } else {
        EncoderPath::Software
    }
}

/// Glass when the system composes translucent windows or cannot say,
/// opaque surfaces only when it surely cannot.
#[must_use]
pub fn choose_surfaces(transparency: Availability) -> SurfacePath {
    match transparency {
        Availability::Unavailable => SurfacePath::Opaque,
        Availability::Available | Availability::Unknown => SurfacePath::Translucent,
    }
}

/// The plan for `facts`.
#[must_use]
pub fn plan(facts: &CapabilityFacts) -> FallbackPlan {
    let render = choose_render(facts.direct3d11);
    FallbackPlan {
        capture: choose_capture(&facts.screen_capture),
        render,
        encoder: choose_encoder(facts.nvenc, &facts.adapters, render),
        surfaces: choose_surfaces(facts.transparency),
    }
}

/// How much a notice matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Severity {
    /// Worth knowing; everything works.
    Info,
    /// Something works less well than it could.
    Warning,
    /// Something cannot work.
    Error,
}

/// What the user is told about the facts and the plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Notice {
    /// Windows older than Windows 10, which Open Record does not support.
    UnsupportedWindows,
    /// The system's version could not be read.
    UnknownOs,
    /// Windows 10: the virtual camera needs Windows 11.
    NoVirtualCamera,
    /// Displays are captured by duplication: windows cannot be captured.
    CaptureByDuplication,
    /// No way to capture a display was found.
    NoScreenCapture,
    /// Drawing runs on WARP, slowly.
    SoftwareRendering,
    /// The default adapter is a software one (no graphics driver).
    SoftwareAdapter,
    /// No Direct3D 11 device can be created.
    NoDirect3d11,
    /// The NVIDIA driver is too old for NVENC.
    NvencDriverTooOld,
    /// Videos are encoded in software.
    SoftwareEncoding,
    /// The system cannot compose translucent windows.
    OpaqueWindows,
}

impl Notice {
    /// How much it matters.
    #[must_use]
    pub const fn severity(self) -> Severity {
        match self {
            Self::UnsupportedWindows | Self::NoScreenCapture | Self::NoDirect3d11 => {
                Severity::Error
            }
            Self::CaptureByDuplication
            | Self::SoftwareRendering
            | Self::SoftwareAdapter
            | Self::NvencDriverTooOld
            | Self::UnknownOs => Severity::Warning,
            Self::NoVirtualCamera | Self::SoftwareEncoding | Self::OpaqueWindows => Severity::Info,
        }
    }
}

/// The notices for `facts` and their `plan`, the most severe first.
#[must_use]
pub fn notices(facts: &CapabilityFacts, plan: &FallbackPlan) -> Vec<Notice> {
    let mut found = Vec::new();
    match facts.os {
        None => found.push(Notice::UnknownOs),
        Some(os) if os.family == OsFamily::Windows && os.major < 10 => {
            found.push(Notice::UnsupportedWindows);
        }
        Some(os) if os.family == OsFamily::Windows && os.build < WINDOWS_11_BUILD => {
            found.push(Notice::NoVirtualCamera);
        }
        Some(_) => {}
    }
    match plan.capture {
        CapturePath::DesktopDuplication => found.push(Notice::CaptureByDuplication),
        CapturePath::Unavailable => found.push(Notice::NoScreenCapture),
        CapturePath::WindowsGraphicsCapture | CapturePath::NotProbed => {}
    }
    match plan.render {
        RenderPath::Warp => found.push(Notice::SoftwareRendering),
        RenderPath::Unavailable => found.push(Notice::NoDirect3d11),
        RenderPath::Hardware(_) if facts.default_adapter().is_some_and(|a| a.software) => {
            found.push(Notice::SoftwareAdapter);
        }
        RenderPath::Hardware(_) | RenderPath::NotProbed => {}
    }
    if matches!(facts.nvenc, NvencPresence::DriverTooOld { .. }) {
        found.push(Notice::NvencDriverTooOld);
    }
    // Windows' encoder is the graphics driver's, where there is one.
    let software_adapter =
        plan.render == RenderPath::Warp || facts.default_adapter().is_some_and(|a| a.software);
    let software = match plan.encoder {
        // Where nothing was probed, saying "software" would be a guess.
        EncoderPath::Nvenc | EncoderPath::NotProbed => false,
        EncoderPath::Windows => software_adapter,
        EncoderPath::Software => true,
    };
    if software {
        found.push(Notice::SoftwareEncoding);
    }
    if plan.surfaces == SurfacePath::Opaque {
        found.push(Notice::OpaqueWindows);
    }
    // Stable: equal severities keep the order above.
    found.sort_by_key(|notice| std::cmp::Reverse(notice.severity()));
    found
}

/// The facts, the plan and the notices, as the Advanced page shows them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityReport {
    /// What the probes found.
    pub facts: CapabilityFacts,
    /// The path each part takes.
    pub plan: FallbackPlan,
    /// What the user is told, the most severe first.
    pub notices: Vec<Notice>,
}

impl CapabilityReport {
    /// The report of `facts`.
    #[must_use]
    pub fn from_facts(facts: CapabilityFacts) -> Self {
        let plan = plan(&facts);
        let notices = notices(&facts, &plan);
        Self {
            facts,
            plan,
            notices,
        }
    }

    /// The severity of the worst notice, `None` when there is none.
    #[must_use]
    pub fn worst(&self) -> Option<Severity> {
        self.notices.iter().map(|notice| notice.severity()).max()
    }
}

/// The three probes, wired by the composition root.
#[derive(Clone)]
pub struct CapabilityService {
    platform: Arc<dyn PlatformCapabilities>,
    capture: Arc<dyn CaptureCapabilities>,
    encoders: Arc<dyn EncoderCapabilities>,
}

impl std::fmt::Debug for CapabilityService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CapabilityService").finish_non_exhaustive()
    }
}

impl CapabilityService {
    /// A service over these probes.
    #[must_use]
    pub fn new(
        platform: Arc<dyn PlatformCapabilities>,
        capture: Arc<dyn CaptureCapabilities>,
        encoders: Arc<dyn EncoderCapabilities>,
    ) -> Self {
        Self {
            platform,
            capture,
            encoders,
        }
    }

    /// Probe now and report. Blocks while drivers load: call it off the UI
    /// thread. Logs the plan and the notices, never an adapter's name.
    #[must_use]
    pub fn report(&self) -> CapabilityReport {
        let facts = CapabilityFacts::gather(
            self.platform.as_ref(),
            self.capture.as_ref(),
            self.encoders.as_ref(),
        );
        let report = CapabilityReport::from_facts(facts);
        info!(
            plan = ?report.plan,
            notices = ?report.notices,
            adapters = report.facts.adapters.len(),
            "capabilities probed"
        );
        report
    }
}

#[cfg(test)]
#[path = "capabilities_tests.rs"]
mod tests;
