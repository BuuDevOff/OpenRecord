//! The System section of the Advanced page (`TASK.md` 3.2, ADR-0167):
//! what this computer offers the capture and GPU pipeline, and the path
//! Open Record takes where something is missing.
//!
//! The report is made the first time the section is drawn, and again on
//! Check again, on the background executor: the probes may wait for
//! drivers to load. It lists the facts (system version, graphics adapters,
//! Direct3D 11, the two ways to capture a display, the NVIDIA encoder's
//! driver, window transparency), then the path each part takes, then what
//! the user should know, the most severe first. It changes nothing:
//! transparency in particular is a reported fact, and the window keeps
//! the glass settings of the Appearance page.

use gpui::{div, prelude::*, AnyElement, Context, Role};
use openrecord_application::ports::system_capabilities::{
    Availability, Direct3d11Facts, GpuAdapter, NvencPresence,
};
use openrecord_application::services::capabilities::{
    CapabilityFacts, CapabilityReport, CapabilityService, CapturePath, EncoderPath, FallbackPlan,
    Notice, RenderPath, Severity, SurfacePath,
};

use super::page::{error_note, note};
use super::SettingsView;
use crate::components::{button, glass_panel, section_header, ButtonKind};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// The section's title.
pub(super) const TITLE: &str = "System";

/// What the section says first.
pub(super) const INTRO: &str = "What this computer offers Open Record. Where something is \
                                missing, Open Record takes the next path listed here.";

/// Said while the probes run.
pub(super) const CHECKING: &str = "Checking this computer…";

/// Said where no probe is wired.
pub(super) const NOT_WIRED: &str = "This build does not check the computer.";

/// Focus name of the Check again button.
pub(super) const CHECK_FOCUS: &str = "system-check-again";

/// One line of a list: what it is about and what was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Line {
    /// What the line is about.
    pub label: &'static str,
    /// What was found or chosen.
    pub value: String,
}

impl Line {
    fn new(label: &'static str, value: impl Into<String>) -> Self {
        Self {
            label,
            value: value.into(),
        }
    }
}

/// The state of the section.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) enum SystemSection {
    /// Not probed yet.
    #[default]
    Unasked,
    /// The probes run.
    Checking,
    /// The last report.
    Ready(CapabilityReport),
}

/// What the probe found about a feature.
fn availability(found: Availability) -> &'static str {
    match found {
        Availability::Available => "Available",
        Availability::Unavailable => "Not available",
        Availability::Unknown => "Not checked on this system",
    }
}

/// An adapter's line: its name, its video memory, and whether it is a
/// software one.
fn adapter_value(adapter: &GpuAdapter) -> String {
    const MIB: u64 = 1 << 20;
    const GIB: u64 = 1 << 30;
    let memory = adapter.dedicated_video_memory;
    let memory = if memory >= GIB {
        format!(", {} GB of video memory", (memory + GIB / 2) / GIB)
    } else if memory >= MIB {
        format!(", {} MB of video memory", memory / MIB)
    } else {
        String::new()
    };
    let software = if adapter.software { " (software)" } else { "" };
    format!("{}{memory}{software}", adapter.name)
}

/// The Direct3D 11 line.
fn direct3d_value(direct3d11: Option<Direct3d11Facts>) -> String {
    let Some(facts) = direct3d11 else {
        return "Not used on this system".to_owned();
    };
    let warp = match facts.warp {
        Availability::Available => "software rasterizer (WARP) available",
        Availability::Unavailable => "no software rasterizer (WARP)",
        Availability::Unknown => "software rasterizer (WARP) not checked",
    };
    match facts.hardware {
        Some(level) => format!("Hardware device, feature level {level}; {warp}"),
        None => format!("No hardware device; {warp}"),
    }
}

/// The NVENC line.
fn nvenc_value(nvenc: NvencPresence) -> String {
    match nvenc {
        NvencPresence::Present {
            api: (major, minor),
        } => {
            format!("Driver installed, NVENC API {major}.{minor}")
        }
        NvencPresence::DriverTooOld {
            api: (major, minor),
        } => {
            format!("Driver too old, NVENC API {major}.{minor}")
        }
        NvencPresence::Absent => "No NVIDIA driver".to_owned(),
        NvencPresence::Unknown => "Not checked on this system".to_owned(),
    }
}

/// What the probes found, one line each, one per adapter.
pub(super) fn fact_lines(facts: &CapabilityFacts) -> Vec<Line> {
    let mut lines = vec![Line::new(
        "Operating system",
        facts
            .os
            .map_or_else(|| "Could not be read".to_owned(), |os| os.to_string()),
    )];
    if facts.adapters.is_empty() {
        let value = if facts.direct3d11.is_some() {
            "None found"
        } else {
            "Not listed on this system"
        };
        lines.push(Line::new("Graphics adapter", value));
    }
    for adapter in &facts.adapters {
        lines.push(Line::new("Graphics adapter", adapter_value(adapter)));
    }
    lines.push(Line::new("Direct3D 11", direct3d_value(facts.direct3d11)));
    lines.push(Line::new(
        "Windows.Graphics.Capture",
        availability(facts.screen_capture.windows_graphics_capture),
    ));
    lines.push(Line::new(
        "Desktop Duplication",
        availability(facts.screen_capture.desktop_duplication),
    ));
    lines.push(Line::new("NVIDIA encoder", nvenc_value(facts.nvenc)));
    lines.push(Line::new(
        "Window transparency",
        availability(facts.transparency),
    ));
    lines
}

/// The path each part takes, one line each.
pub(super) fn plan_lines(plan: FallbackPlan) -> Vec<Line> {
    let capture = match plan.capture {
        CapturePath::WindowsGraphicsCapture => "Windows.Graphics.Capture",
        CapturePath::DesktopDuplication => "Desktop Duplication, displays only",
        CapturePath::NotProbed => "Not checked on this system",
        CapturePath::Unavailable => "None",
    };
    let render = match plan.render {
        RenderPath::Hardware(level) => format!("Graphics adapter, Direct3D 11 at {level}"),
        RenderPath::Warp => "Software rasterizer (WARP), slower".to_owned(),
        RenderPath::NotProbed => "Not checked on this system".to_owned(),
        RenderPath::Unavailable => "None".to_owned(),
    };
    let encoder = match plan.encoder {
        EncoderPath::Nvenc => "NVIDIA NVENC",
        EncoderPath::Software => "Software encoder",
    };
    let surfaces = match plan.surfaces {
        SurfacePath::Translucent => "Glass, as set in Appearance",
        SurfacePath::Opaque => "Opaque is advised: the system cannot show glass",
    };
    vec![
        Line::new("Display capture", capture),
        Line::new("Drawing", render),
        Line::new("Video encoder", encoder),
        Line::new("Window surfaces", surfaces),
    ]
}

/// What a notice tells the user.
pub(super) fn notice_text(notice: Notice) -> &'static str {
    match notice {
        Notice::UnsupportedWindows => {
            "This version of Windows is not supported. Open Record needs Windows 10 or later."
        }
        Notice::UnknownOs => "The version of the system could not be read.",
        Notice::NoVirtualCamera => "The virtual camera needs Windows 11.",
        Notice::CaptureByDuplication => {
            "Windows.Graphics.Capture is not available, so displays are captured with Desktop \
             Duplication and windows cannot be captured."
        }
        Notice::NoScreenCapture => "No way to capture a display was found.",
        Notice::SoftwareRendering => {
            "No graphics adapter can draw with Direct3D 11, so the software rasterizer draws \
             instead. Expect the previews and outputs to be slow."
        }
        Notice::SoftwareAdapter => {
            "The default graphics adapter is a software one. Installing the graphics driver \
             makes drawing faster."
        }
        Notice::NoDirect3d11 => "Direct3D 11 is not available, so nothing can be drawn.",
        Notice::NvencDriverTooOld => {
            "The NVIDIA driver is too old for the NVIDIA encoder. Updating it makes the \
             encoder available."
        }
        Notice::SoftwareEncoding => "Videos are encoded in software, which uses more CPU.",
        Notice::OpaqueWindows => {
            "The system cannot show translucent windows. Opaque surfaces, in Appearance, \
             look right here."
        }
    }
}

/// The word before a notice, so its weight is read as well as seen.
pub(super) fn severity_word(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "Error",
        Severity::Warning => "Warning",
        Severity::Info => "Note",
    }
}

/// The capability service the composition root wired, if any.
fn service_of(cx: &Context<'_, SettingsView>) -> Option<CapabilityService> {
    cx.try_global::<UiServices>()
        .and_then(|services| services.capabilities.clone())
}

impl SettingsView {
    /// Probe on the background executor and show the report.
    fn check_system(&mut self, cx: &mut Context<'_, Self>) {
        if self.system == SystemSection::Checking {
            return;
        }
        let Some(service) = service_of(cx) else {
            return;
        };
        self.system = SystemSection::Checking;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let report = cx
                .background_executor()
                .spawn(async move { service.report() })
                .await;
            this.update(cx, |view, cx| {
                view.system = SystemSection::Ready(report);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The System panel of the Advanced page.
    pub(super) fn system_panel(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let wired = service_of(cx).is_some();
        if wired && self.system == SystemSection::Unasked {
            self.check_system(cx);
        }
        let mut panel = glass_panel(palette)
            .child(section_header(TITLE, None, palette))
            .child(div().child(INTRO));
        match (&self.system, wired) {
            (_, false) => return panel.child(note(NOT_WIRED, palette)).into_any_element(),
            (SystemSection::Unasked | SystemSection::Checking, true) => {
                panel = panel.child(
                    div()
                        .id("system-checking")
                        .role(Role::Status)
                        .child(note(CHECKING, palette)),
                );
            }
            (SystemSection::Ready(report), true) => {
                let report = report.clone();
                panel = panel
                    .child(notices(&report, palette))
                    .child(lines("Found", &fact_lines(&report.facts), palette))
                    .child(lines("Used", &plan_lines(report.plan), palette));
            }
        }
        let checking = self.system == SystemSection::Checking;
        let label = if checking {
            "Checking…"
        } else {
            "Check again"
        };
        let focus = self.focus.get(CHECK_FOCUS, 0, cx);
        let control = self.focusable(
            button(CHECK_FOCUS, label, ButtonKind::Secondary, checking, palette),
            &focus,
            radius::MD,
            palette,
        );
        let control = if checking {
            control.into_any_element()
        } else {
            control
                .on_click(cx.listener(|view, _, _, cx| view.check_system(cx)))
                .into_any_element()
        };
        panel.child(div().flex().child(control)).into_any_element()
    }
}

/// The notices, the most severe first; errors are announced.
fn notices(report: &CapabilityReport, palette: &Palette) -> AnyElement {
    if report.notices.is_empty() {
        return div()
            .id("system-notices")
            .role(Role::Status)
            .child("Everything Open Record prefers is available.")
            .into_any_element();
    }
    let mut list = div()
        .id("system-notices")
        .flex()
        .flex_col()
        .gap(px(spacing::S));
    for (index, notice) in report.notices.iter().enumerate() {
        let severity = notice.severity();
        let text = format!("{}: {}", severity_word(severity), notice_text(*notice));
        list = list.child(match severity {
            Severity::Error => {
                error_note(format!("system-notice-{index}"), text, palette).into_any_element()
            }
            Severity::Warning | Severity::Info => div().child(text).into_any_element(),
        });
    }
    list.into_any_element()
}

/// A titled list of lines, label and value side by side.
fn lines(title: &'static str, lines: &[Line], palette: &Palette) -> AnyElement {
    let mut list = div().flex().flex_col().gap(px(spacing::XS));
    for line in lines {
        list = list.child(
            div()
                .flex()
                .gap(px(spacing::M))
                .child(
                    div()
                        .w(px(200.0))
                        .flex_none()
                        .text_color(palette.text_muted)
                        .child(line.label),
                )
                .child(div().flex_1().min_w_0().child(line.value.clone())),
        );
    }
    div()
        .flex()
        .flex_col()
        .gap(px(spacing::S))
        .child(
            div()
                .text_size(px(font_size::CAPTION))
                .text_color(palette.text_muted)
                .child(title),
        )
        .child(list)
        .into_any_element()
}

#[cfg(test)]
#[path = "system_report_tests.rs"]
mod tests;
