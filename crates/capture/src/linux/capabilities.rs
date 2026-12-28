//! The graphics and display capture facts of the capability report
//! (ADR-0167) on Linux.
//!
//! The adapters are those of the kernel (`/sys/class/drm`), with the names
//! of its PCI list where the system has it. Adapter names are returned for
//! the Advanced page and never logged.

use std::fs;
use std::path::{Path, PathBuf};

use openrecord_application::ports::system_capabilities::{
    Availability, CaptureCapabilities, Direct3d11Facts, GpuAdapter, ScreenCaptureFacts,
};

use super::desktop::{portal_problem, DesktopSession};
use super::pipewire;
use super::portal::PortalProblem;
use super::x11::{X11CapturePort, X11Problem};

const CARDS: &str = "/sys/class/drm";

/// The names of PCI devices, where distributions put them.
const PCI_NAMES: [&str; 2] = ["/usr/share/hwdata/pci.ids", "/usr/share/misc/pci.ids"];

/// The Linux graphics and display capture probe.
#[derive(Debug, Clone, Copy, Default)]
pub struct LinuxCaptureCapabilities;

/// What this computer has to capture its desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinuxCaptureFacts {
    /// The kind of desktop.
    pub session: DesktopSession,
    /// The portal's screen capture.
    pub portal: Availability,
    /// The PipeWire library.
    pub pipewire: Availability,
    /// An X server whose desktop can be read. The one of a Wayland desktop
    /// does not count.
    pub x11: Availability,
}

impl LinuxCaptureCapabilities {
    /// The ways to capture this desktop. May wait up to five seconds for
    /// the portal. The application's `ScreenCaptureFacts` only names those
    /// of Windows.
    #[must_use]
    pub fn facts(&self) -> LinuxCaptureFacts {
        let session = DesktopSession::current();
        LinuxCaptureFacts {
            session,
            portal: match portal_problem() {
                None | Some(PortalProblem::NoPipeWire) => Availability::Available,
                Some(PortalProblem::NoPortal) => Availability::Unavailable,
            },
            pipewire: Availability::from_found(pipewire::is_installed()),
            x11: match X11CapturePort::check() {
                Ok(()) => Availability::Available,
                Err(X11Problem::NoServer | X11Problem::Xwayland | X11Problem::Colours) => {
                    Availability::Unavailable
                }
            },
        }
    }
}

impl CaptureCapabilities for LinuxCaptureCapabilities {
    fn adapters(&self) -> Vec<GpuAdapter> {
        let names = PCI_NAMES
            .iter()
            .find_map(|path| fs::read(path).ok())
            .map_or_default(|bytes| String::from_utf8_lossy(&bytes).into_owned());
        adapters(Path::new(CARDS), &names)
    }

    fn direct3d11(&self) -> Option<Direct3d11Facts> {
        None
    }

    fn screen_capture(&self) -> ScreenCaptureFacts {
        ScreenCaptureFacts {
            windows_graphics_capture: Availability::Unknown,
            desktop_duplication: Availability::Unknown,
        }
    }
}

/// The adapters under `cards`, the one the computer started with first.
fn adapters(cards: &Path, names: &str) -> Vec<GpuAdapter> {
    let Ok(entries) = fs::read_dir(cards) else {
        return Vec::new();
    };
    let mut found: Vec<(bool, u32, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            // `card0`, and not its connectors, `card0-HDMI-A-1`.
            let name = entry.file_name().into_string().ok()?;
            let number = name.strip_prefix("card")?.parse().ok()?;
            let device = entry.path().join("device");
            let first = number_in(&device.join("boot_vga")) == Some(1);
            Some((!first, number, device))
        })
        .collect();
    found.sort_unstable();
    found
        .iter()
        .map(|(_, _, device)| {
            let vendor = id_in(&device.join("vendor"));
            let model = id_in(&device.join("device"));
            GpuAdapter {
                name: name_of(vendor, model, names),
                vendor_id: vendor.unwrap_or(0),
                // Only AMD's driver tells here; 0 is not known.
                dedicated_video_memory: number_in(&device.join("mem_info_vram_total")).unwrap_or(0),
                software: false,
            }
        })
        .collect()
}

fn number_in(path: &Path) -> Option<u64> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// A PCI number, written `0x10de`.
fn id_in(path: &Path) -> Option<u32> {
    let text = fs::read_to_string(path).ok()?;
    u32::from_str_radix(text.trim().strip_prefix("0x")?, 16).ok()
}

/// The name of an adapter in the PCI list `names`, or its maker's, or its
/// numbers.
fn name_of(vendor: Option<u32>, model: Option<u32>, names: &str) -> String {
    let (Some(vendor), Some(model)) = (vendor, model) else {
        // Not a PCI device: the graphics of a board, or a virtual one.
        return "Graphics adapter".into();
    };
    let maker = match vendor {
        0x10DE => "NVIDIA",
        0x1002 => "AMD",
        0x8086 => "Intel",
        _ => "",
    };
    // Makers start a line, their models follow after a tab.
    let mut lines = names
        .lines()
        .skip_while(|line| !line.starts_with(&format!("{vendor:04x}  ")));
    let listed = lines.next().map(|line| line[4..].trim());
    let mut models = lines.take_while(|line| line.starts_with('\t') || line.starts_with('#'));
    let start = format!("\t{model:04x}  ");
    let model_name = models
        .find_map(|line| line.strip_prefix(&start))
        .map(str::trim);
    let maker = if maker.is_empty() {
        listed.unwrap_or_default()
    } else {
        maker
    };
    match model_name {
        Some(name) => format!("{maker} {name}"),
        None => format!("{maker} {vendor:04x}:{model:04x}"),
    }
    .trim()
    .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: &str = "# A list\n\
        1002  Advanced Micro Devices, Inc. [AMD/ATI]\n\
        \t73df  Navi 22 [Radeon RX 6700 XT]\n\
        \t\t1002 0e36  RX 6700 XT\n\
        10de  NVIDIA Corporation\n\
        \t2684  AD102 [GeForce RTX 4090]\n\
        1af4  Red Hat, Inc.\n\
        \t1050  Virtio 1.0 GPU\n";

    #[test]
    fn an_adapter_is_named_from_the_list_or_by_its_numbers() {
        let of = |vendor, model| name_of(Some(vendor), Some(model), NAMES);
        assert_eq!(of(0x10DE, 0x2684), "NVIDIA AD102 [GeForce RTX 4090]");
        assert_eq!(of(0x1AF4, 0x1050), "Red Hat, Inc. Virtio 1.0 GPU");
        // Another maker's model of that number is not it.
        assert_eq!(of(0x1002, 0x2684), "AMD 1002:2684");
        assert_eq!(of(0x1234, 0x1111), "1234:1111");
        assert_eq!(name_of(None, None, NAMES), "Graphics adapter");
        assert_eq!(name_of(Some(0x8086), Some(1), ""), "Intel 8086:0001");
    }

    #[test]
    fn the_adapter_the_computer_started_with_comes_first() {
        let cards = std::env::temp_dir().join(format!("openrecord-cards-{}", std::process::id()));
        let write = |card: &str, file: &str, text: &str| {
            let device = cards.join(card).join("device");
            fs::create_dir_all(&device).unwrap();
            fs::write(device.join(file), text).unwrap();
        };
        write("card0", "vendor", "0x10de\n");
        write("card0", "device", "0x2684\n");
        write("card0", "boot_vga", "0\n");
        write("card1", "vendor", "0x1002\n");
        write("card1", "device", "0x73df\n");
        write("card1", "boot_vga", "1\n");
        write("card1", "mem_info_vram_total", "12868124672\n");
        write("card1-DP-1", "vendor", "0x1002\n");
        write("renderD128", "vendor", "0x1002\n");
        let found = adapters(&cards, NAMES);
        fs::remove_dir_all(&cards).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].name, "AMD Navi 22 [Radeon RX 6700 XT]");
        assert_eq!(found[0].dedicated_video_memory, 12_868_124_672);
        assert_eq!(found[1].vendor_id, 0x10DE);
        assert_eq!(adapters(Path::new("/nowhere"), NAMES).len(), 0);
    }
}
