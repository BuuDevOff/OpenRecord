//! Record and Go Live take the paths the capability report shows in
//! Settings > Advanced (TASK.md 3.2, ADR-0167): the report plans from what
//! the probes found, the launchers choose from the same facts when they
//! first start, and the two agree on every combination of them. Facts
//! only: no driver, adapter or capture is asked here.

use openrecord_application::ports::system_capabilities::{
    Availability, Direct3d11Facts, FeatureLevel, GpuAdapter, NvencPresence, ScreenCaptureFacts,
};
use openrecord_application::services::capabilities::{
    plan, CapabilityFacts, CapturePath, EncoderPath, RenderPath,
};
use openrecord_gpu::d3d11::NVIDIA_VENDOR_ID;

use super::DisplayBackend;
use crate::recording::plan::VideoPath;

fn found(there: bool) -> Availability {
    if there {
        Availability::Available
    } else {
        Availability::Unavailable
    }
}

/// What the probes find on a Windows computer with or without each part;
/// duplication and WARP come with every supported Windows.
fn facts([wgc, nvidia, device, driver]: [bool; 4]) -> CapabilityFacts {
    CapabilityFacts {
        adapters: vec![GpuAdapter {
            name: "Adapter".to_owned(),
            vendor_id: if nvidia { NVIDIA_VENDOR_ID } else { 0x8086 },
            dedicated_video_memory: 0,
            software: false,
        }],
        direct3d11: Some(Direct3d11Facts {
            hardware: device.then_some(FeatureLevel::new(11, 1)),
            warp: Availability::Available,
        }),
        screen_capture: ScreenCaptureFacts {
            windows_graphics_capture: found(wgc),
            desktop_duplication: Availability::Available,
        },
        nvenc: if driver {
            NvencPresence::Present { api: (13, 0) }
        } else {
            NvencPresence::Absent
        },
        ..CapabilityFacts::default()
    }
}

#[test]
fn the_launchers_take_the_paths_the_report_plans() {
    for case in 0..16_u8 {
        let there = [1, 2, 4, 8].map(|bit| case & bit != 0);
        let [wgc, nvidia, device, driver] = there;
        let planned = plan(&facts(there));

        let capture = match DisplayBackend::choose(wgc) {
            DisplayBackend::Wgc => CapturePath::WindowsGraphicsCapture,
            DisplayBackend::Duplication => CapturePath::DesktopDuplication,
        };
        assert_eq!(planned.capture, capture, "wgc {wgc}");

        // `nvenc_h264_device`: a Direct3D 11 device on an NVIDIA adapter,
        // then the driver's answer on it. `media_foundation::h264_device`
        // without it: any Direct3D 11 device, WARP's included.
        let path = if nvidia && device && driver {
            VideoPath::NvencH264
        } else {
            VideoPath::MediaFoundationH264 { hardware: device }
        };
        let encoder = match path {
            VideoPath::NvencH264 => EncoderPath::Nvenc,
            VideoPath::MediaFoundationH264 { .. } => EncoderPath::Windows,
            VideoPath::SoftwareAv1 => EncoderPath::Software,
        };
        assert_eq!(
            planned.encoder, encoder,
            "nvidia {nvidia}, device {device}, driver {driver}"
        );

        // Nothing is ever left without a way to draw, capture or encode.
        assert_eq!(planned.render == RenderPath::Warp, !device);
    }
}
