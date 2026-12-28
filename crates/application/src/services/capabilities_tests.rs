use std::sync::Arc;

use super::*;
use crate::ports::system_capabilities::{FixedCapabilities, NVIDIA_VENDOR};

fn windows(build: u32) -> OsVersion {
    OsVersion {
        family: OsFamily::Windows,
        major: 10,
        minor: 0,
        build,
    }
}

fn adapter(vendor_id: u32, software: bool) -> GpuAdapter {
    GpuAdapter {
        name: "Adapter".to_owned(),
        vendor_id,
        dedicated_video_memory: if software { 0 } else { 8 << 30 },
        software,
    }
}

fn capture(wgc: Availability, duplication: Availability) -> ScreenCaptureFacts {
    ScreenCaptureFacts {
        windows_graphics_capture: wgc,
        desktop_duplication: duplication,
    }
}

const L11_1: FeatureLevel = FeatureLevel::new(11, 1);

/// A Windows 11 machine with an NVIDIA card where everything works.
fn healthy() -> FixedCapabilities {
    FixedCapabilities {
        os: Some(windows(26_100)),
        transparency: Availability::Available,
        adapters: vec![adapter(NVIDIA_VENDOR, false), adapter(0x1414, true)],
        direct3d11: Some(Direct3d11Facts {
            hardware: Some(L11_1),
            warp: Availability::Available,
        }),
        screen_capture: capture(Availability::Available, Availability::Available),
        nvenc: NvencPresence::Present { api: (13, 0) },
    }
}

fn report_of(fixed: &FixedCapabilities) -> CapabilityReport {
    let service = CapabilityService::new(
        Arc::new(fixed.clone()),
        Arc::new(fixed.clone()),
        Arc::new(fixed.clone()),
    );
    service.report()
}

#[test]
fn gathering_asks_every_probe() {
    let fixed = healthy();
    let facts = CapabilityFacts::gather(&fixed, &fixed, &fixed);
    assert_eq!(facts.os, fixed.os);
    assert_eq!(facts.adapters, fixed.adapters);
    assert_eq!(facts.direct3d11, fixed.direct3d11);
    assert_eq!(facts.screen_capture, fixed.screen_capture);
    assert_eq!(facts.nvenc, fixed.nvenc);
    assert_eq!(facts.transparency, fixed.transparency);
    assert!(facts.default_adapter().is_some_and(|a| !a.software));
}

#[test]
fn a_healthy_machine_takes_every_preferred_path_without_a_notice() {
    let report = report_of(&healthy());
    assert_eq!(
        report.plan,
        FallbackPlan {
            capture: CapturePath::WindowsGraphicsCapture,
            render: RenderPath::Hardware(L11_1),
            encoder: EncoderPath::Nvenc,
            surfaces: SurfacePath::Translucent,
        }
    );
    assert_eq!(report.notices, Vec::<Notice>::new());
    assert_eq!(report.worst(), None);
}

#[test]
fn no_wgc_means_duplication_with_a_warning() {
    let mut fixed = healthy();
    fixed.screen_capture = capture(Availability::Unavailable, Availability::Available);
    let report = report_of(&fixed);
    assert_eq!(report.plan.capture, CapturePath::DesktopDuplication);
    assert_eq!(report.notices, vec![Notice::CaptureByDuplication]);
    assert_eq!(report.worst(), Some(Severity::Warning));
}

#[test]
fn capture_paths_cover_every_answer() {
    use Availability::{Available as A, Unavailable as U, Unknown as K};
    let cases = [
        ((A, A), CapturePath::WindowsGraphicsCapture),
        ((A, U), CapturePath::WindowsGraphicsCapture),
        ((A, K), CapturePath::WindowsGraphicsCapture),
        ((U, A), CapturePath::DesktopDuplication),
        ((K, A), CapturePath::DesktopDuplication),
        ((U, U), CapturePath::Unavailable),
        ((U, K), CapturePath::NotProbed),
        ((K, U), CapturePath::NotProbed),
        ((K, K), CapturePath::NotProbed),
    ];
    for ((wgc, duplication), expected) in cases {
        assert_eq!(
            choose_capture(&capture(wgc, duplication)),
            expected,
            "WGC {wgc:?}, duplication {duplication:?}"
        );
    }
}

#[test]
fn no_way_to_capture_is_an_error() {
    let mut fixed = healthy();
    fixed.screen_capture = capture(Availability::Unavailable, Availability::Unavailable);
    let report = report_of(&fixed);
    assert_eq!(report.plan.capture, CapturePath::Unavailable);
    assert_eq!(report.notices, vec![Notice::NoScreenCapture]);
    assert_eq!(report.worst(), Some(Severity::Error));
}

#[test]
fn no_hardware_direct3d_means_warp_with_a_warning_and_software_encoding() {
    let mut fixed = healthy();
    fixed.direct3d11 = Some(Direct3d11Facts {
        hardware: None,
        warp: Availability::Available,
    });
    let report = report_of(&fixed);
    assert_eq!(report.plan.render, RenderPath::Warp);
    // NVENC cannot take textures from WARP.
    assert_eq!(report.plan.encoder, EncoderPath::Windows);
    assert_eq!(
        report.notices,
        vec![Notice::SoftwareRendering, Notice::SoftwareEncoding]
    );
}

#[test]
fn no_direct3d_at_all_is_an_error() {
    let unavailable = Direct3d11Facts {
        hardware: None,
        warp: Availability::Unavailable,
    };
    assert_eq!(choose_render(Some(unavailable)), RenderPath::Unavailable);
    let unknown = Direct3d11Facts {
        hardware: None,
        warp: Availability::Unknown,
    };
    assert_eq!(choose_render(Some(unknown)), RenderPath::Unavailable);
    let mut fixed = healthy();
    fixed.direct3d11 = Some(unavailable);
    let report = report_of(&fixed);
    assert_eq!(report.notices[0], Notice::NoDirect3d11);
    assert_eq!(report.worst(), Some(Severity::Error));
}

#[test]
fn a_hardware_device_on_a_software_adapter_is_a_warning() {
    let mut fixed = healthy();
    fixed.adapters = vec![adapter(0x1414, true)];
    let report = report_of(&fixed);
    assert_eq!(report.plan.render, RenderPath::Hardware(L11_1));
    assert_eq!(
        report.notices,
        vec![Notice::SoftwareAdapter, Notice::SoftwareEncoding]
    );
}

#[test]
fn nvenc_needs_its_driver_an_nvidia_card_and_a_hardware_device() {
    let nvidia = [adapter(NVIDIA_VENDOR, false)];
    let other = [adapter(0x1002, false)];
    let hardware = RenderPath::Hardware(L11_1);
    let present = NvencPresence::Present { api: (13, 0) };
    assert_eq!(
        choose_encoder(present, &nvidia, hardware),
        EncoderPath::Nvenc
    );
    assert_eq!(
        choose_encoder(present, &other, hardware),
        EncoderPath::Windows
    );
    assert_eq!(
        choose_encoder(present, &nvidia, RenderPath::Warp),
        EncoderPath::Windows
    );
    for missing in [
        NvencPresence::Absent,
        NvencPresence::Unknown,
        NvencPresence::DriverTooOld { api: (11, 1) },
    ] {
        assert_eq!(
            choose_encoder(missing, &nvidia, hardware),
            EncoderPath::Windows
        );
    }
}

#[test]
fn an_old_nvidia_driver_says_so_and_leaves_the_encoder_to_windows() {
    let mut fixed = healthy();
    fixed.nvenc = NvencPresence::DriverTooOld { api: (11, 1) };
    let report = report_of(&fixed);
    assert_eq!(report.plan.encoder, EncoderPath::Windows);
    // The driver's encoder through Windows may still work: only the old
    // driver is worth a notice.
    assert_eq!(report.notices, vec![Notice::NvencDriverTooOld]);
}

#[test]
fn windows_10_has_no_virtual_camera_and_older_windows_is_unsupported() {
    let mut fixed = healthy();
    fixed.os = Some(windows(19_045));
    assert_eq!(report_of(&fixed).notices, vec![Notice::NoVirtualCamera]);
    fixed.os = Some(OsVersion {
        family: OsFamily::Windows,
        major: 6,
        minor: 3,
        build: 9600,
    });
    let report = report_of(&fixed);
    assert_eq!(report.notices, vec![Notice::UnsupportedWindows]);
    assert_eq!(report.worst(), Some(Severity::Error));
    fixed.os = None;
    assert_eq!(report_of(&fixed).notices, vec![Notice::UnknownOs]);
}

#[test]
fn transparency_is_reported_and_only_a_sure_absence_suggests_opaque_surfaces() {
    assert_eq!(
        choose_surfaces(Availability::Available),
        SurfacePath::Translucent
    );
    assert_eq!(
        choose_surfaces(Availability::Unknown),
        SurfacePath::Translucent
    );
    assert_eq!(
        choose_surfaces(Availability::Unavailable),
        SurfacePath::Opaque
    );
    let mut fixed = healthy();
    fixed.transparency = Availability::Unavailable;
    let report = report_of(&fixed);
    assert_eq!(report.plan.surfaces, SurfacePath::Opaque);
    assert_eq!(report.notices, vec![Notice::OpaqueWindows]);
    assert_eq!(report.worst(), Some(Severity::Info));
}

#[test]
fn a_platform_without_probes_guesses_nothing() {
    let fixed = FixedCapabilities {
        os: Some(OsVersion {
            family: OsFamily::Linux,
            major: 6,
            minor: 8,
            build: 0,
        }),
        ..FixedCapabilities::unknown()
    };
    let report = report_of(&fixed);
    assert_eq!(
        report.plan,
        FallbackPlan {
            capture: CapturePath::NotProbed,
            render: RenderPath::NotProbed,
            encoder: EncoderPath::NotProbed,
            surfaces: SurfacePath::Translucent,
        }
    );
    assert!(report.notices.is_empty(), "{:?}", report.notices);

    // NVENC's driver is all it needs there.
    let fixed = FixedCapabilities {
        nvenc: NvencPresence::Present { api: (13, 0) },
        ..fixed
    };
    assert_eq!(report_of(&fixed).plan.encoder, EncoderPath::Nvenc);
}

#[test]
fn notices_come_most_severe_first() {
    let fixed = FixedCapabilities {
        os: Some(windows(19_045)),
        transparency: Availability::Unavailable,
        adapters: vec![adapter(0x1414, true)],
        direct3d11: Some(Direct3d11Facts {
            hardware: None,
            warp: Availability::Available,
        }),
        screen_capture: capture(Availability::Unavailable, Availability::Unavailable),
        nvenc: NvencPresence::Absent,
    };
    let report = report_of(&fixed);
    assert_eq!(
        report.notices,
        vec![
            Notice::NoScreenCapture,
            Notice::SoftwareRendering,
            Notice::NoVirtualCamera,
            Notice::SoftwareEncoding,
            Notice::OpaqueWindows,
        ]
    );
    let severities: Vec<Severity> = report.notices.iter().map(|n| n.severity()).collect();
    let mut sorted = severities.clone();
    sorted.sort_by(|a, b| b.cmp(a));
    assert_eq!(severities, sorted);
}

#[test]
fn the_same_facts_always_give_the_same_report() {
    let fixed = healthy();
    assert_eq!(report_of(&fixed), report_of(&fixed));
    let facts = CapabilityFacts::gather(&fixed, &fixed, &fixed);
    assert_eq!(
        CapabilityReport::from_facts(facts.clone()).plan,
        plan(&facts)
    );
}
