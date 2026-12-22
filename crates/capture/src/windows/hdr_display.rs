//! Which displays show an HDR desktop, and where SDR white sits on them
//! (ADR-0303).
//!
//! With HDR on, Windows composes a display's desktop in scRGB and places
//! what SDR applications draw at the level of the "SDR content brightness"
//! slider. Captured in 8 bits, that desktop is cut off at 80 cd/m², so it
//! comes out burnt; it is captured in half floats instead and brought down
//! to SDR with this level as white.
//!
//! DXGI says whether an output is in HDR (its color space is PQ), without
//! any device being created. The white level comes from the display
//! configuration calls of user32, declared here as Win32 documents them:
//! the `windows` crate keeps them behind a feature nothing else needs.
//! Read when a capture opens; a display switched to or from HDR during a
//! capture keeps its way until the source is opened again.

use openrecord_media_core::hdr::{HDR_REFERENCE_WHITE_NITS, SCRGB_UNIT_NITS};
use windows::core::Interface;
use windows::Win32::Foundation::{ERROR_SUCCESS, LUID, WIN32_ERROR};
use windows::Win32::Graphics::Dxgi::Common::DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput6};
use windows::Win32::Graphics::Gdi::HMONITOR;

use super::monitors::{self, Monitor};

/// SDR white, in cd/m², of the HDR desktop `monitor` shows, or `None` when
/// it shows an SDR one.
pub(super) fn sdr_white_nits(monitor: HMONITOR) -> Option<f32> {
    if !is_hdr(monitor) {
        return None;
    }
    let name = monitors::enumerate()
        .into_iter()
        .find(|known| known.handle == monitor)
        .map(|Monitor { device_name, .. }| device_name);
    let level = name.and_then(|name| {
        white_levels()
            .into_iter()
            .find(|(device, _)| *device == name)
            .map(|(_, nits)| nits)
    });
    #[allow(clippy::cast_possible_truncation)] // 203
    Some(level.unwrap_or(HDR_REFERENCE_WHITE_NITS as f32))
}

/// Whether the desktop on `monitor` is HDR.
fn is_hdr(monitor: HMONITOR) -> bool {
    // SAFETY: CreateDXGIFactory1 has no preconditions.
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return false;
    };
    // SAFETY: enumeration by index; past the end it returns an error.
    let adapters = (0..).map_while(|index| unsafe { factory.EnumAdapters1(index) }.ok());
    adapters
        .flat_map(|adapter| {
            // SAFETY: as above.
            (0..).map_while(move |index| unsafe { adapter.EnumOutputs(index) }.ok())
        })
        // SAFETY: a live output.
        .filter(|output| unsafe { output.GetDesc() }.is_ok_and(|desc| desc.Monitor == monitor))
        .filter_map(|output| output.cast::<IDXGIOutput6>().ok())
        // SAFETY: a live output.
        .filter_map(|output| unsafe { output.GetDesc1() }.ok())
        .any(|desc| desc.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020)
}

/// `QDC_ONLY_ACTIVE_PATHS`.
const ONLY_ACTIVE_PATHS: u32 = 2;
/// `DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME`.
const GET_SOURCE_NAME: i32 = 1;
/// `DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL`.
const GET_SDR_WHITE_LEVEL: i32 = 11;

/// `DISPLAYCONFIG_PATH_INFO`, with the fields read here.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct PathInfo {
    source_adapter: LUID,
    source_id: u32,
    source_mode: u32,
    source_status: u32,
    target_adapter: LUID,
    target_id: u32,
    /// Mode, technology, rotation, scaling, refresh rate, scan order,
    /// availability and status of the target, then the path's flags.
    rest: [u32; 10],
}

/// `DISPLAYCONFIG_MODE_INFO`, not read.
#[repr(C, align(8))]
#[derive(Clone, Copy)]
struct ModeInfo([u8; 64]);

/// `DISPLAYCONFIG_DEVICE_INFO_HEADER`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Header {
    kind: i32,
    size: u32,
    adapter: LUID,
    id: u32,
}

/// `DISPLAYCONFIG_SOURCE_DEVICE_NAME`.
#[repr(C)]
struct SourceName {
    header: Header,
    device: [u16; 32],
}

/// `DISPLAYCONFIG_SDR_WHITE_LEVEL`: thousandths of 80 cd/m².
#[repr(C)]
struct WhiteLevel {
    header: Header,
    level: u32,
}

// The sizes user32 expects.
const _: () = {
    assert!(size_of::<PathInfo>() == 72);
    assert!(size_of::<ModeInfo>() == 64);
    assert!(size_of::<Header>() == 20);
    assert!(size_of::<SourceName>() == 84);
    assert!(size_of::<WhiteLevel>() == 24);
};

windows::core::link!("user32.dll" "system" fn GetDisplayConfigBufferSizes(flags: u32, paths: *mut u32, modes: *mut u32) -> WIN32_ERROR);
windows::core::link!("user32.dll" "system" fn QueryDisplayConfig(flags: u32, path_count: *mut u32, paths: *mut PathInfo, mode_count: *mut u32, modes: *mut ModeInfo, topology: *mut i32) -> WIN32_ERROR);
windows::core::link!("user32.dll" "system" fn DisplayConfigGetDeviceInfo(packet: *mut Header) -> i32);

/// The GDI device name and SDR white level, in cd/m², of every active
/// display that has one.
fn white_levels() -> Vec<(String, f32)> {
    active_paths()
        .iter()
        .filter_map(|path| Some((source_name(path)?, white_level(path)?)))
        .collect()
}

/// The active display paths; none when they cannot be read.
fn active_paths() -> Vec<PathInfo> {
    let (mut path_count, mut mode_count) = (0_u32, 0_u32);
    // SAFETY: both out-pointers are valid for one write.
    let sized = unsafe {
        GetDisplayConfigBufferSizes(ONLY_ACTIVE_PATHS, &raw mut path_count, &raw mut mode_count)
    };
    if sized != ERROR_SUCCESS {
        return Vec::new();
    }
    let mut paths = vec![PathInfo::default(); path_count as usize];
    let mut modes = vec![ModeInfo([0; 64]); mode_count as usize];
    // SAFETY: the buffers hold as many entries as the counts say, of the
    // sizes checked above; the topology is only asked for with
    // QDC_DATABASE_CURRENT and must be null otherwise.
    let read = unsafe {
        QueryDisplayConfig(
            ONLY_ACTIVE_PATHS,
            &raw mut path_count,
            paths.as_mut_ptr(),
            &raw mut mode_count,
            modes.as_mut_ptr(),
            std::ptr::null_mut(),
        )
    };
    if read != ERROR_SUCCESS {
        return Vec::new();
    }
    paths.truncate(path_count as usize);
    paths
}

/// The size a packet announces in its header.
fn packet_size<T>() -> u32 {
    u32::try_from(size_of::<T>()).unwrap_or(0)
}

/// The GDI device name of the path's source, as `\\.\DISPLAY1`.
fn source_name(path: &PathInfo) -> Option<String> {
    let mut packet = SourceName {
        header: Header {
            kind: GET_SOURCE_NAME,
            size: packet_size::<SourceName>(),
            adapter: path.source_adapter,
            id: path.source_id,
        },
        device: [0; 32],
    };
    // SAFETY: the header starts a packet of the kind and size it announces.
    let read = unsafe { DisplayConfigGetDeviceInfo((&raw mut packet).cast()) };
    (read == 0).then(|| {
        let length = packet.device.iter().position(|&unit| unit == 0);
        String::from_utf16_lossy(&packet.device[..length.unwrap_or(packet.device.len())])
    })
}

/// The SDR white level of the path's display, in cd/m².
fn white_level(path: &PathInfo) -> Option<f32> {
    let mut packet = WhiteLevel {
        header: Header {
            kind: GET_SDR_WHITE_LEVEL,
            size: packet_size::<WhiteLevel>(),
            adapter: path.target_adapter,
            id: path.target_id,
        },
        level: 0,
    };
    // SAFETY: as above.
    let read = unsafe { DisplayConfigGetDeviceInfo((&raw mut packet).cast()) };
    (read == 0).then(|| level_nits(packet.level)).flatten()
}

/// A white level of `thousandths` of 80 cd/m²; `None` for a zero.
fn level_nits(thousandths: u32) -> Option<f32> {
    #[allow(clippy::cast_precision_loss)] // a few thousand
    (thousandths > 0).then(|| thousandths as f32 / 1000.0 * SCRGB_UNIT_NITS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_levels_are_thousandths_of_80_nits() {
        assert_eq!(level_nits(1000), Some(80.0));
        assert_eq!(level_nits(2500), Some(200.0));
        assert_eq!(level_nits(0), None);
    }

    /// Reads the display configuration of the machine; it may have no
    /// display at all.
    #[test]
    fn the_displays_of_this_machine_answer_with_their_names_and_levels() {
        let known: Vec<String> = monitors::enumerate()
            .into_iter()
            .map(|monitor| monitor.device_name)
            .collect();
        for path in active_paths() {
            let name = source_name(&path).expect("an active path has a source");
            assert!(name.starts_with(r"\\.\DISPLAY"), "not a GDI device name");
        }
        for (name, nits) in white_levels() {
            assert!(
                known.contains(&name),
                "a level for a display GDI does not list"
            );
            assert!((80.0..=1000.0).contains(&nits), "{nits}");
        }
    }

    #[test]
    fn no_monitor_is_not_hdr() {
        assert_eq!(sdr_white_nits(HMONITOR::default()), None);
    }
}
