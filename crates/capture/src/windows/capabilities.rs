//! The graphics and display capture facts of the capability report
//! (ADR-0167), probed with the Direct3D 11 and DXGI calls this crate
//! already makes.
//!
//! - Adapters: DXGI's list, the default adapter first.
//! - Direct3D 11: the feature level a device on the default hardware
//!   adapter, then on WARP, would get, asked without creating either
//!   ([`openrecord_gpu::d3d11::probe_feature_level`]).
//! - Windows.Graphics.Capture: `GraphicsCaptureSession::IsSupported`.
//! - Desktop Duplication: a display output attached to the desktop that
//!   has `IDXGIOutput1`, the interface duplication starts from. No
//!   duplication is created.
//!
//! Adapter names are returned for the Advanced page and never logged.

use openrecord_application::ports::system_capabilities::{
    Availability, CaptureCapabilities, Direct3d11Facts, FeatureLevel, GpuAdapter,
    ScreenCaptureFacts,
};
use openrecord_gpu::d3d11::{
    enumerate_adapters, probe_feature_level, AdapterInfo, AdapterPreference,
};
use openrecord_gpu::GpuError;
use windows::core::Interface;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput1, DXGI_ERROR_NOT_FOUND,
};

use super::WindowsCapturePort;

/// The Windows graphics and display capture probe.
#[derive(Debug, Clone, Copy, Default)]
pub struct WindowsCaptureCapabilities;

impl CaptureCapabilities for WindowsCaptureCapabilities {
    fn adapters(&self) -> Vec<GpuAdapter> {
        enumerate_adapters()
            .map_or_default(|adapters| adapters.into_iter().map(gpu_adapter).collect())
    }

    fn direct3d11(&self) -> Option<Direct3d11Facts> {
        Some(direct3d11_facts(
            probe_feature_level(AdapterPreference::Default),
            probe_feature_level(AdapterPreference::Warp).is_ok(),
        ))
    }

    fn screen_capture(&self) -> ScreenCaptureFacts {
        ScreenCaptureFacts {
            windows_graphics_capture: Availability::from_found(WindowsCapturePort::is_supported()),
            desktop_duplication: duplication_outputs().map_or(Availability::Unknown, |count| {
                Availability::from_found(count > 0)
            }),
        }
    }
}

/// The port's view of a DXGI adapter.
fn gpu_adapter(info: AdapterInfo) -> GpuAdapter {
    GpuAdapter {
        name: info.description,
        vendor_id: info.vendor_id,
        dedicated_video_memory: info.dedicated_video_memory,
        software: info.software,
    }
}

/// A probed `(major, minor)` level as the port's type, `None` when it does
/// not fit.
fn feature_level((major, minor): (u32, u32)) -> Option<FeatureLevel> {
    Some(FeatureLevel::new(
        u8::try_from(major).ok()?,
        u8::try_from(minor).ok()?,
    ))
}

/// The facts of the two probes: the hardware level when a hardware device
/// can be created, and whether a WARP one can.
fn direct3d11_facts(hardware: Result<(u32, u32), GpuError>, warp: bool) -> Direct3d11Facts {
    Direct3d11Facts {
        hardware: hardware.ok().and_then(feature_level),
        warp: Availability::from_found(warp),
    }
}

/// How many display outputs attached to the desktop can be duplicated,
/// `None` when DXGI cannot be asked.
fn duplication_outputs() -> Option<usize> {
    // SAFETY: CreateDXGIFactory1 has no preconditions.
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
    let mut count = 0;
    for adapter_index in 0.. {
        // SAFETY: enumeration by index; past the end it returns NOT_FOUND.
        let adapter = match unsafe { factory.EnumAdapters1(adapter_index) } {
            Ok(adapter) => adapter,
            Err(error) if error.code() == DXGI_ERROR_NOT_FOUND => break,
            Err(_) => return None,
        };
        for output_index in 0.. {
            // SAFETY: enumeration by index; past the end it returns
            // NOT_FOUND.
            let Ok(output) = (unsafe { adapter.EnumOutputs(output_index) }) else {
                break;
            };
            // SAFETY: `output` is a valid output of `adapter`.
            let attached =
                unsafe { output.GetDesc() }.is_ok_and(|desc| desc.AttachedToDesktop.as_bool());
            if attached && output.cast::<IDXGIOutput1>().is_ok() {
                count += 1;
            }
        }
    }
    Some(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed() -> GpuError {
        GpuError::Invalid("no device".to_owned())
    }

    #[test]
    fn a_hardware_level_is_kept_and_warp_is_reported_beside_it() {
        let facts = direct3d11_facts(Ok((11, 1)), true);
        assert_eq!(facts.hardware, Some(FeatureLevel::new(11, 1)));
        assert_eq!(facts.warp, Availability::Available);
    }

    #[test]
    fn a_failed_hardware_probe_leaves_only_warp() {
        let facts = direct3d11_facts(Err(failed()), true);
        assert_eq!(facts.hardware, None);
        assert_eq!(facts.warp, Availability::Available);
        let none = direct3d11_facts(Err(failed()), false);
        assert_eq!(none.hardware, None);
        assert_eq!(none.warp, Availability::Unavailable);
    }

    #[test]
    fn levels_that_do_not_fit_are_dropped() {
        assert_eq!(feature_level((11, 0)), Some(FeatureLevel::new(11, 0)));
        assert_eq!(feature_level((300, 0)), None);
    }

    #[test]
    fn adapters_keep_what_the_report_shows() {
        let info = AdapterInfo {
            description: "Adapter".to_owned(),
            vendor_id: 0x10DE,
            device_id: 1,
            luid: 2,
            dedicated_video_memory: 3,
            software: false,
        };
        let adapter = gpu_adapter(info);
        assert_eq!(adapter.name, "Adapter");
        assert_eq!(adapter.vendor_id, 0x10DE);
        assert_eq!(adapter.dedicated_video_memory, 3);
        assert!(adapter.is_nvidia_hardware());
    }

    /// Lists outputs through DXGI without creating a device or a
    /// duplication.
    #[test]
    fn the_display_capture_probe_answers_without_opening_anything() {
        let facts = WindowsCaptureCapabilities.screen_capture();
        assert_eq!(
            facts.windows_graphics_capture,
            Availability::from_found(WindowsCapturePort::is_supported())
        );
        // Which outputs a runner has is not known; asking twice gives the
        // same answer.
        assert_eq!(
            facts.desktop_duplication,
            WindowsCaptureCapabilities
                .screen_capture()
                .desktop_duplication
        );
    }
}
