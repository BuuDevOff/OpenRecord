//! Finds on this computer the displays, windows and cameras that the scene
//! files of other programs name (ADR-0425). Names and identifiers are never
//! logged.

use openrecord_application::ports::capture::GAME_SOURCE_ID;
use openrecord_application::ports::scene_import::OtherProgramDevices;
use openrecord_application::ports::video_devices::VideoDeviceCatalog;
use openrecord_application::services::window_keys::{self, WindowIdentity};
use openrecord_domain::source::CaptureTarget;
use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW};

use super::video_devices::MediaFoundationVideoDevices;
use super::{monitors, WindowsCapturePort, WINDOW_ID_PREFIX};

/// `EDD_GET_DEVICE_INTERFACE_NAME` from WinUser.h.
const GET_DEVICE_INTERFACE_NAME: u32 = 1;
/// Most screens looked at behind one display.
const MOST_SCREENS: u32 = 16;

/// The displays, windows and cameras of this computer, by the names other
/// programs keep.
#[derive(Debug, Clone, Copy, Default)]
pub struct WindowsOtherProgramDevices;

impl OtherProgramDevices for WindowsOtherProgramDevices {
    fn display(&self, interface: &str) -> Option<CaptureTarget> {
        let monitor = monitors::enumerate().into_iter().find(|monitor| {
            screens(&monitor.device_name).any(|screen| screen.eq_ignore_ascii_case(interface))
        })?;
        let id = WindowsCapturePort::display_id(&monitor.device_name);
        WindowsCapturePort::display_descriptors()
            .into_iter()
            .find(|display| display.id == id)
            .map(|display| CaptureTarget {
                key: display.id.as_str().to_owned(),
                label: display.display_name,
            })
    }

    fn camera(&self, interface: &str) -> Option<CaptureTarget> {
        let wanted = device_part(interface)?;
        MediaFoundationVideoDevices::new()
            .devices()
            .ok()?
            .into_iter()
            .find(|device| device_part(&device.id.0).is_some_and(|part| part == wanted))
            .map(|device| CaptureTarget {
                key: device.id.0,
                label: device.name,
            })
    }

    fn window(&self, title: &str, class: &str, image: &str) -> Option<CaptureTarget> {
        // No handle: the window is looked for by its identity.
        Some(CaptureTarget {
            key: window_keys::window_key(
                &format!("{WINDOW_ID_PREFIX}0:0"),
                &WindowIdentity::new(image, class),
            ),
            label: title.to_owned(),
        })
    }

    fn game(&self) -> Option<CaptureTarget> {
        Some(CaptureTarget {
            key: GAME_SOURCE_ID.to_owned(),
            label: "Full-screen game".to_owned(),
        })
    }
}

/// The part of a device interface that names the device, in lower case: the
/// class after it differs between the two ways of listing cameras.
fn device_part(interface: &str) -> Option<String> {
    let (device, _class) = interface.rsplit_once("#{")?;
    Some(device.to_lowercase())
}

/// The interface names of the screens behind the display `device`.
fn screens(device: &str) -> impl Iterator<Item = String> {
    let device: Vec<u16> = device.encode_utf16().chain([0]).collect();
    (0..MOST_SCREENS).map_while(move |index| {
        let mut screen = DISPLAY_DEVICEW {
            cb: u32::try_from(std::mem::size_of::<DISPLAY_DEVICEW>()).ok()?,
            ..Default::default()
        };
        // SAFETY: `device` ends with a NUL and outlives the call, and
        // `screen` says its size as the call requires.
        let found = unsafe {
            EnumDisplayDevicesW(
                PCWSTR(device.as_ptr()),
                index,
                &raw mut screen,
                GET_DEVICE_INTERFACE_NAME,
            )
        };
        found.as_bool().then(|| {
            let id = screen.DeviceID;
            let end = id.iter().position(|&unit| unit == 0).unwrap_or(id.len());
            String::from_utf16_lossy(&id[..end])
        })
    })
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::capture::{
        CaptureSourceId, VideoCaptureSourceDescriptor, VideoSourceKind,
    };

    use super::*;

    #[test]
    fn a_camera_is_the_same_whatever_its_interface_class() {
        let one = r"\\?\USB#VID_0001&PID_0002&MI_00#7&1a2b&0&0000#{65e8773d-0000}\global";
        let other = r"\\?\usb#vid_0001&pid_0002&mi_00#7&1a2b&0&0000#{e5323777-0000}\global";
        assert_eq!(device_part(one), device_part(other));
        assert_ne!(device_part(one), device_part(&one.replace("0002", "0003")));
        assert_eq!(device_part("a name"), None);
    }

    #[test]
    fn a_window_is_found_by_its_program_and_its_class() {
        let target = WindowsOtherProgramDevices
            .window("Notes: monday", "Notepad", "notepad.exe")
            .unwrap();
        let open = |handle: &str, image: &str, title: &str| VideoCaptureSourceDescriptor {
            id: CaptureSourceId::new(window_keys::window_key(
                &format!("{WINDOW_ID_PREFIX}{handle}:77"),
                &WindowIdentity::new(image, "Notepad"),
            )),
            kind: VideoSourceKind::Window,
            display_name: title.to_owned(),
            native_resolution: None,
            max_frame_rate: None,
            supports_hdr: false,
            has_audio: false,
        };
        let windows = [
            open("1a", "other.exe", "Notes: monday"),
            open("2b", "Notepad.exe", "Notes: tuesday"),
        ];
        let found = window_keys::find_window_source(&windows, &target.key, &target.label).unwrap();
        assert_eq!(found.id, windows[1].id);
        // Closed, it is not another window.
        assert!(
            window_keys::find_window_source(&windows[..1], &target.key, &target.label).is_none()
        );
    }

    #[test]
    fn each_display_of_this_computer_is_found_by_the_name_of_its_screen() {
        for monitor in monitors::enumerate() {
            for screen in screens(&monitor.device_name) {
                let found = WindowsOtherProgramDevices.display(&screen).unwrap();
                assert!(found.key.ends_with(&monitor.device_name));
                assert_ne!(found.label, "");
            }
        }
        assert_eq!(WindowsOtherProgramDevices.display("no such screen"), None);
    }
}
