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

use crate::views::settings::page::{section_title, settings_panel};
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
use crate::components::{button, ButtonKind};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// Focus name of the Check again button.
pub(super) const CHECK_FOCUS: &str = "system-check-again";

/// The name of the Direct3D 11 line: the interface's name, the same in
/// every language.
const DIRECT3D11: &str = "Direct3D 11";
/// The name of the capture by Windows.Graphics.Capture, the same in
/// every language.
const GRAPHICS_CAPTURE: &str = "Windows.Graphics.Capture";
/// The name of the capture by Desktop Duplication, the same in every
/// language.
const DESKTOP_DUPLICATION: &str = "Desktop Duplication";
/// The name of the NVIDIA encoder, the same in every language.
const NVENC: &str = "NVIDIA NVENC";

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

/// What the probe found about a feature, in `language`.
fn availability(found: Availability, language: Language) -> &'static str {
    let key = match found {
        Availability::Available => Key::SystemAvailable,
        Availability::Unavailable => Key::SystemUnavailable,
        Availability::Unknown => Key::SystemNotChecked,
    };
    text(key, language)
}

/// An adapter's line: its name, its video memory, and whether it is a
/// software one.
fn adapter_value(adapter: &GpuAdapter, language: Language) -> String {
    const MIB: u64 = 1 << 20;
    const GIB: u64 = 1 << 30;
    let memory = adapter.dedicated_video_memory;
    let memory = if memory >= GIB {
        let count = ((memory + GIB / 2) / GIB).to_string();
        Some(fill(Key::SystemAdapterGb, language, &[("count", &count)]))
    } else if memory >= MIB {
        let count = (memory / MIB).to_string();
        Some(fill(Key::SystemAdapterMb, language, &[("count", &count)]))
    } else {
        None
    };
    let mut value = adapter.name.clone();
    if let Some(memory) = memory {
        value.push_str(", ");
        value.push_str(&memory);
    }
    if adapter.software {
        value.push_str(" (");
        value.push_str(text(Key::SystemAdapterSoftware, language));
        value.push(')');
    }
    value
}

/// The Direct3D 11 line.
fn direct3d_value(direct3d11: Option<Direct3d11Facts>, language: Language) -> String {
    let Some(facts) = direct3d11 else {
        return text(Key::SystemNotUsed, language).to_owned();
    };
    let warp = text(
        match facts.warp {
            Availability::Available => Key::SystemWarpAvailable,
            Availability::Unavailable => Key::SystemWarpUnavailable,
            Availability::Unknown => Key::SystemWarpUnknown,
        },
        language,
    );
    match facts.hardware {
        Some(level) => fill(
            Key::SystemDirect3dHardware,
            language,
            &[("level", &level.to_string()), ("warp", warp)],
        ),
        None => fill(Key::SystemDirect3dNoHardware, language, &[("warp", warp)]),
    }
}

/// The NVENC line.
fn nvenc_value(nvenc: NvencPresence, language: Language) -> String {
    let api = |key, (major, minor): (u32, u32)| {
        fill(
            key,
            language,
            &[("major", &major.to_string()), ("minor", &minor.to_string())],
        )
    };
    match nvenc {
        NvencPresence::Present { api: version } => api(Key::SystemNvencPresent, version),
        NvencPresence::DriverTooOld { api: version } => api(Key::SystemNvencTooOld, version),
        NvencPresence::Absent => text(Key::SystemNvencAbsent, language).to_owned(),
        NvencPresence::Unknown => text(Key::SystemNotChecked, language).to_owned(),
    }
}

/// What the probes found, one line each, one per adapter, in
/// `language`.
pub(super) fn fact_lines(facts: &CapabilityFacts, language: Language) -> Vec<Line> {
    let say = |key| text(key, language);
    let mut lines = vec![Line::new(
        say(Key::SystemLabelOs),
        facts
            .os
            .map_or_else(|| say(Key::SystemOsUnread).to_owned(), |os| os.to_string()),
    )];
    if facts.adapters.is_empty() {
        let value = if facts.direct3d11.is_some() {
            say(Key::SystemAdaptersNone)
        } else {
            say(Key::SystemAdaptersUnlisted)
        };
        lines.push(Line::new(say(Key::SystemLabelAdapter), value));
    }
    for adapter in &facts.adapters {
        lines.push(Line::new(
            say(Key::SystemLabelAdapter),
            adapter_value(adapter, language),
        ));
    }
    // What only Windows has is not listed elsewhere.
    if facts.direct3d11.is_some() {
        lines.push(Line::new(
            DIRECT3D11,
            direct3d_value(facts.direct3d11, language),
        ));
        lines.push(Line::new(
            GRAPHICS_CAPTURE,
            availability(facts.screen_capture.windows_graphics_capture, language),
        ));
        lines.push(Line::new(
            DESKTOP_DUPLICATION,
            availability(facts.screen_capture.desktop_duplication, language),
        ));
    }
    if facts.nvenc != NvencPresence::Unknown {
        lines.push(Line::new(
            say(Key::SystemLabelNvenc),
            nvenc_value(facts.nvenc, language),
        ));
    }
    lines.push(Line::new(
        say(Key::SystemLabelTransparency),
        availability(facts.transparency, language),
    ));
    lines
}

/// The path each part takes, one line each, in `language`.
pub(super) fn plan_lines(plan: FallbackPlan, language: Language) -> Vec<Line> {
    let say = |key| text(key, language);
    let capture = match plan.capture {
        CapturePath::WindowsGraphicsCapture => GRAPHICS_CAPTURE,
        CapturePath::DesktopDuplication => say(Key::SystemCaptureDuplication),
        CapturePath::NotProbed => say(Key::SystemNotChecked),
        CapturePath::Unavailable => say(Key::SystemNone),
    };
    let render = match plan.render {
        RenderPath::Hardware(level) => fill(
            Key::SystemRenderHardware,
            language,
            &[("level", &level.to_string())],
        ),
        RenderPath::Warp => say(Key::SystemRenderWarp).to_owned(),
        RenderPath::NotProbed => say(Key::SystemNotChecked).to_owned(),
        RenderPath::Unavailable => say(Key::SystemNone).to_owned(),
    };
    let encoder = match plan.encoder {
        EncoderPath::Nvenc => NVENC,
        EncoderPath::Windows => say(Key::SystemEncoderWindows),
        EncoderPath::Software => say(Key::SystemEncoderSoftware),
        EncoderPath::NotProbed => say(Key::SystemEncoderOnOutput),
    };
    let surfaces = match plan.surfaces {
        SurfacePath::Translucent => say(Key::SystemSurfacesGlass),
        SurfacePath::Opaque => say(Key::SystemSurfacesOpaque),
    };
    let mut lines = Vec::new();
    if plan.capture != CapturePath::NotProbed {
        lines.push(Line::new(say(Key::SystemLabelCapture), capture));
    }
    if plan.render != RenderPath::NotProbed {
        lines.push(Line::new(say(Key::SystemLabelDrawing), render));
    }
    lines.push(Line::new(say(Key::SystemLabelEncoder), encoder));
    lines.push(Line::new(say(Key::SystemLabelSurfaces), surfaces));
    lines
}

/// What a notice tells the user, in `language`.
pub(super) fn notice_text(notice: Notice, language: Language) -> &'static str {
    let key = match notice {
        Notice::UnsupportedWindows => Key::SystemNoticeUnsupportedWindows,
        Notice::UnknownOs => Key::SystemNoticeUnknownOs,
        Notice::NoVirtualCamera => Key::SystemNoticeNoVirtualCamera,
        Notice::CaptureByDuplication => Key::SystemNoticeCaptureByDuplication,
        Notice::NoScreenCapture => Key::SystemNoticeNoScreenCapture,
        Notice::SoftwareRendering => Key::SystemNoticeSoftwareRendering,
        Notice::SoftwareAdapter => Key::SystemNoticeSoftwareAdapter,
        Notice::NoDirect3d11 => Key::SystemNoticeNoDirect3d11,
        Notice::NvencDriverTooOld => Key::SystemNoticeNvencDriverTooOld,
        Notice::SoftwareEncoding => Key::SystemNoticeSoftwareEncoding,
        Notice::OpaqueWindows => Key::SystemNoticeOpaqueWindows,
    };
    text(key, language)
}

/// The word before a notice, so its weight is read as well as seen.
pub(super) fn severity_word(severity: Severity, language: Language) -> &'static str {
    let key = match severity {
        Severity::Error => Key::SystemSeverityError,
        Severity::Warning => Key::SystemSeverityWarning,
        Severity::Info => Key::SystemSeverityNote,
    };
    text(key, language)
}

/// A notice after the word of its weight, in `language`.
pub(super) fn notice_line(notice: Notice, language: Language) -> String {
    fill(
        Key::SystemNoticeLine,
        language,
        &[
            ("severity", severity_word(notice.severity(), language)),
            ("notice", notice_text(notice, language)),
        ],
    )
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
        let language = locale::language(cx);
        let say = |key| text(key, language);
        let mut panel = settings_panel(palette)
            .child(section_title(say(Key::SystemTitle), None, palette))
            .child(div().child(say(Key::SystemIntro)));
        match (&self.system, wired) {
            (_, false) => {
                return panel
                    .child(note(say(Key::SystemNotWired), palette))
                    .into_any_element()
            }
            (SystemSection::Unasked | SystemSection::Checking, true) => {
                panel = panel.child(
                    div()
                        .id("system-checking")
                        .role(Role::Status)
                        .child(note(say(Key::SystemChecking), palette)),
                );
            }
            (SystemSection::Ready(report), true) => {
                let report = report.clone();
                panel = panel
                    .child(notices(&report, language, palette))
                    .child(lines(
                        say(Key::SystemFound),
                        &fact_lines(&report.facts, language),
                        palette,
                    ))
                    .child(lines(
                        say(Key::SystemUsed),
                        &plan_lines(report.plan, language),
                        palette,
                    ));
            }
        }
        let checking = self.system == SystemSection::Checking;
        let label = say(if checking {
            Key::SystemCheckingButton
        } else {
            Key::SystemCheckAgain
        });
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
fn notices(report: &CapabilityReport, language: Language, palette: &Palette) -> AnyElement {
    if report.notices.is_empty() {
        return div()
            .id("system-notices")
            .role(Role::Status)
            .child(text(Key::SystemAllPreferred, language))
            .into_any_element();
    }
    let mut list = div()
        .id("system-notices")
        .flex()
        .flex_col()
        .gap(px(spacing::S));
    for (index, notice) in report.notices.iter().enumerate() {
        let line = notice_line(*notice, language);
        list = list.child(match notice.severity() {
            Severity::Error => {
                error_note(format!("system-notice-{index}"), line, palette).into_any_element()
            }
            Severity::Warning | Severity::Info => div().child(line).into_any_element(),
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
