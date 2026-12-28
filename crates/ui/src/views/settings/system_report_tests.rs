//! Tests of the System section: what it says for each report, and the
//! Advanced page probing once on the background executor in a headless
//! GPUI window, with fakes for every probe.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use gpui::{px, size, Entity, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::ports::system_capabilities::{
    CaptureCapabilities, Direct3d11Facts, EncoderCapabilities, FeatureLevel, FixedCapabilities,
    OsFamily, OsVersion, PlatformCapabilities, ScreenCaptureFacts, NVIDIA_VENDOR,
};

use super::*;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::settings::SettingsCategory;

/// The language most tests read the section in.
const EN: Language = Language::English;

fn healthy() -> FixedCapabilities {
    FixedCapabilities {
        os: Some(OsVersion {
            family: OsFamily::Windows,
            major: 10,
            minor: 0,
            build: 26_100,
        }),
        transparency: Availability::Available,
        adapters: vec![
            GpuAdapter {
                name: "Graphics Card".to_owned(),
                vendor_id: NVIDIA_VENDOR,
                dedicated_video_memory: 24 << 30,
                software: false,
            },
            GpuAdapter {
                name: "Basic Render".to_owned(),
                vendor_id: 0x1414,
                dedicated_video_memory: 0,
                software: true,
            },
        ],
        direct3d11: Some(Direct3d11Facts {
            hardware: Some(FeatureLevel::new(11, 1)),
            warp: Availability::Available,
        }),
        screen_capture: ScreenCaptureFacts {
            windows_graphics_capture: Availability::Available,
            desktop_duplication: Availability::Available,
        },
        nvenc: NvencPresence::Present { api: (13, 0) },
    }
}

fn report(fixed: FixedCapabilities) -> CapabilityReport {
    let fixed = Arc::new(fixed);
    CapabilityService::new(fixed.clone(), fixed.clone(), fixed).report()
}

fn value<'a>(lines: &'a [Line], label: &str) -> &'a str {
    &lines
        .iter()
        .find(|line| line.label == label)
        .unwrap_or_else(|| panic!("no {label} line"))
        .value
}

#[test]
fn the_facts_of_a_healthy_machine_read_plainly() {
    let report = report(healthy());
    let lines = fact_lines(&report.facts, EN);
    assert_eq!(
        value(&lines, "Operating system"),
        "Windows 11 (build 26100)"
    );
    let adapters: Vec<&str> = lines
        .iter()
        .filter(|line| line.label == "Graphics adapter")
        .map(|line| line.value.as_str())
        .collect();
    assert_eq!(
        adapters,
        [
            "Graphics Card, 24 GB of video memory",
            "Basic Render (software)"
        ]
    );
    assert_eq!(
        value(&lines, "Direct3D 11"),
        "Hardware device, feature level 11_1; software rasterizer (WARP) available"
    );
    assert_eq!(value(&lines, "Windows.Graphics.Capture"), "Available");
    assert_eq!(value(&lines, "Desktop Duplication"), "Available");
    assert_eq!(
        value(&lines, "NVIDIA encoder"),
        "Driver installed, NVENC API 13.0"
    );
    assert_eq!(value(&lines, "Window transparency"), "Available");
    let plan = plan_lines(report.plan, EN);
    assert_eq!(value(&plan, "Display capture"), "Windows.Graphics.Capture");
    assert_eq!(
        value(&plan, "Drawing"),
        "Graphics adapter, Direct3D 11 at 11_1"
    );
    assert_eq!(value(&plan, "Video encoder"), "NVIDIA NVENC");
    assert_eq!(
        value(&plan, "Window surfaces"),
        "Glass, as set in Appearance"
    );
}

#[test]
fn the_fallbacks_are_named() {
    let mut fixed = healthy();
    fixed.screen_capture.windows_graphics_capture = Availability::Unavailable;
    fixed.direct3d11 = Some(Direct3d11Facts {
        hardware: None,
        warp: Availability::Available,
    });
    fixed.transparency = Availability::Unavailable;
    let report = report(fixed);
    let facts = fact_lines(&report.facts, EN);
    assert_eq!(
        value(&facts, "Direct3D 11"),
        "No hardware device; software rasterizer (WARP) available"
    );
    assert_eq!(value(&facts, "Windows.Graphics.Capture"), "Not available");
    let plan = plan_lines(report.plan, EN);
    assert_eq!(
        value(&plan, "Display capture"),
        "Desktop Duplication, displays only"
    );
    assert_eq!(
        value(&plan, "Drawing"),
        "Software rasterizer (WARP), slower"
    );
    assert_eq!(
        value(&plan, "Video encoder"),
        "Windows H.264 encoder, on the graphics card when it can"
    );
    assert!(value(&plan, "Window surfaces").starts_with("Opaque"));
    assert_eq!(
        report.notices,
        vec![
            Notice::CaptureByDuplication,
            Notice::SoftwareRendering,
            Notice::SoftwareEncoding,
            Notice::OpaqueWindows,
        ]
    );
}

#[test]
fn the_report_is_said_in_french() {
    let fr = Language::French;
    let unknown = report(FixedCapabilities::unknown());
    let report = report(healthy());
    let lines = fact_lines(&report.facts, fr);
    let adapters: Vec<&str> = lines
        .iter()
        .filter(|line| line.label == "Carte graphique")
        .map(|line| line.value.as_str())
        .collect();
    assert_eq!(
        adapters,
        [
            "Graphics Card, 24 Go de mémoire vidéo",
            "Basic Render (logicielle)"
        ]
    );
    assert_eq!(
        value(&lines, "Direct3D 11"),
        "Périphérique matériel, niveau de fonctionnalité 11_1\u{a0}; rastériseur logiciel \
         (WARP) disponible"
    );
    assert_eq!(value(&lines, "Desktop Duplication"), "Disponible");
    assert_eq!(
        value(&lines, "Encodeur NVIDIA"),
        "Pilote installé, API NVENC 13.0"
    );
    let plan = plan_lines(report.plan, fr);
    assert_eq!(value(&plan, "Capture d’écran"), "Windows.Graphics.Capture");
    assert_eq!(
        value(&plan, "Dessin"),
        "Carte graphique, Direct3D 11 au niveau 11_1"
    );
    assert_eq!(value(&plan, "Encodeur vidéo"), "NVIDIA NVENC");
    assert_eq!(
        value(&fact_lines(&unknown.facts, fr), "Système d’exploitation"),
        "Illisible"
    );
}

#[test]
fn a_system_without_probes_lists_only_what_it_knows() {
    let report = report(FixedCapabilities::unknown());
    let facts = fact_lines(&report.facts, EN);
    assert_eq!(value(&facts, "Operating system"), "Could not be read");
    assert_eq!(
        value(&facts, "Graphics adapter"),
        "Not listed on this system"
    );
    // What was not looked for is not listed.
    let named: Vec<_> = facts.iter().map(|line| line.label).collect();
    assert_eq!(
        named,
        [
            "Operating system",
            "Graphics adapter",
            "Window transparency"
        ]
    );
    let plan = plan_lines(report.plan, EN);
    let named: Vec<_> = plan.iter().map(|line| line.label).collect();
    assert_eq!(named, ["Video encoder", "Window surfaces"]);
    assert_eq!(value(&plan, "Video encoder"), "Named on the Output page");
}

#[test]
fn an_old_driver_and_small_video_memory_read_plainly() {
    assert_eq!(
        nvenc_value(NvencPresence::DriverTooOld { api: (12, 2) }, EN),
        "Driver too old, NVENC API 12.2"
    );
    assert_eq!(nvenc_value(NvencPresence::Absent, EN), "No NVIDIA driver");
    let small = GpuAdapter {
        name: "Card".to_owned(),
        vendor_id: 0x8086,
        dedicated_video_memory: 128 << 20,
        software: false,
    };
    assert_eq!(adapter_value(&small, EN), "Card, 128 MB of video memory");
}

#[test]
fn every_notice_is_a_sentence_with_its_weight() {
    let all = [
        Notice::UnsupportedWindows,
        Notice::UnknownOs,
        Notice::NoVirtualCamera,
        Notice::CaptureByDuplication,
        Notice::NoScreenCapture,
        Notice::SoftwareRendering,
        Notice::SoftwareAdapter,
        Notice::NoDirect3d11,
        Notice::NvencDriverTooOld,
        Notice::SoftwareEncoding,
        Notice::OpaqueWindows,
    ];
    for language in Language::ALL {
        for notice in all {
            let text = notice_text(notice, language);
            assert!(text.ends_with('.'), "{text}");
            assert!(text.starts_with(char::is_uppercase), "{text}");
        }
    }
    assert_eq!(severity_word(Severity::Error, EN), "Error");
    assert_eq!(severity_word(Severity::Warning, EN), "Warning");
    assert_eq!(severity_word(Severity::Info, EN), "Note");
    assert_eq!(
        notice_line(Notice::NoScreenCapture, EN),
        "Error: No way to capture a display was found."
    );
    assert_eq!(
        notice_line(Notice::NoScreenCapture, Language::French),
        "Erreur\u{a0}: Aucun moyen de capturer un écran n’a été trouvé."
    );
}

/// Probes that count how often they were asked.
#[derive(Default)]
struct Counted {
    fixed: FixedCapabilities,
    asked: AtomicUsize,
}

impl PlatformCapabilities for Counted {
    fn os_version(&self) -> Option<OsVersion> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.fixed.os_version()
    }

    fn window_transparency(&self) -> Availability {
        self.fixed.window_transparency()
    }
}

impl CaptureCapabilities for Counted {
    fn adapters(&self) -> Vec<GpuAdapter> {
        self.fixed.adapters()
    }

    fn direct3d11(&self) -> Option<Direct3d11Facts> {
        self.fixed.direct3d11()
    }

    fn screen_capture(&self) -> ScreenCaptureFacts {
        self.fixed.screen_capture()
    }
}

impl EncoderCapabilities for Counted {
    fn nvenc(&self) -> NvencPresence {
        self.fixed.nvenc()
    }
}

/// The Advanced page in a headless window, with `services`.
fn advanced(services: UiServices) -> (Entity<SettingsView>, VisualTestContext) {
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(960.0), px(600.0)), |_, cx| {
        let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
        view.select(SettingsCategory::Advanced, cx);
        view
    });
    let view = window.root(&mut app).expect("the root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
    (view, cx)
}

#[test]
fn the_advanced_page_probes_once_and_shows_the_report() {
    let probes = Arc::new(Counted {
        fixed: healthy(),
        ..Counted::default()
    });
    let services = UiServices {
        capabilities: Some(CapabilityService::new(
            probes.clone(),
            probes.clone(),
            probes.clone(),
        )),
        ..UiServices::in_memory()
    };
    let (view, mut cx) = advanced(services);
    view.read_with(&cx, |view, _| match &view.system {
        SystemSection::Ready(report) => assert_eq!(report.plan.encoder, EncoderPath::Nvenc),
        other => panic!("not ready: {other:?}"),
    });
    // More frames do not probe again.
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
    assert_eq!(probes.asked.load(Ordering::SeqCst), 1);
    // Check again does.
    view.update(&mut cx, SettingsView::check_system);
    cx.run_until_parked();
    assert_eq!(probes.asked.load(Ordering::SeqCst), 2);
}

#[test]
fn without_a_probe_the_page_says_so_and_asks_nothing() {
    let (view, cx) = advanced(UiServices::in_memory());
    view.read_with(&cx, |view, _| {
        assert_eq!(view.system, SystemSection::Unasked);
    });
}
