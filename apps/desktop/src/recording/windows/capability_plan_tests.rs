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

use openrecord_application::services::encoder_settings::encoder_choice::PassedOver;

use super::{first_path, DisplayBackend, EncoderChoice};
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

        // The order is the launchers' own. What each finder answers here:
        // `nvenc_h264_device` needs a Direct3D 11 device on an NVIDIA
        // adapter and the driver on it; `media_foundation::h264_device`
        // takes any device, WARP's without a graphics card
        // (`without_a_graphics_card_microsofts_encoder_runs_on_warp`).
        let mut passed = Vec::new();
        let found = first_path(
            EncoderChoice::Auto,
            || {
                (nvidia && device && driver)
                    .then_some(((), ()))
                    .ok_or(PassedOver::NoNvidia)
            },
            |_| Some((VideoPath::MediaFoundationH264 { hardware: device }, (), ())),
            &mut passed,
        );
        let encoder = match found.map(|(path, (), ())| path) {
            Some(VideoPath::NvencH264) => EncoderPath::Nvenc,
            Some(VideoPath::MediaFoundationH264 { .. }) => EncoderPath::Windows,
            Some(VideoPath::SoftwareAv1) | None => EncoderPath::Software,
        };
        // Settings > Output says why NVENC is not used, when it is not.
        assert_eq!(passed.is_empty(), encoder == EncoderPath::Nvenc);
        assert_eq!(
            planned.encoder, encoder,
            "nvidia {nvidia}, device {device}, driver {driver}"
        );

        // Nothing is ever left without a way to draw, capture or encode.
        assert_eq!(planned.render == RenderPath::Warp, !device);
    }
}
