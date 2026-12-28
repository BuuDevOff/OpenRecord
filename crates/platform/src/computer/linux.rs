//! How a Linux computer is set up (ADR-0398): files of `/sys` any user may
//! read, the X server's monitors and the session's variables.
//!
//! Sources:
//! <https://docs.kernel.org/admin-guide/cputopology.html>,
//! <https://docs.kernel.org/power/power_supply_class.html>.
//!
//! The readings take their folder, so they are tested on made-up ones.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// Read it now.
#[cfg(target_os = "linux")]
pub(super) fn read() -> super::Computer {
    let (displays, refresh_hz) = displays();
    super::Computer {
        cores: physical_cores(Path::new("/sys/devices/system/cpu")),
        on_mains: on_mains(Path::new("/sys/class/power_supply")),
        remote: is_remote(|name| std::env::var(name).ok()),
        displays,
        refresh_hz,
    }
}

/// The displays in use and their highest refresh rate. On Wayland the
/// kernel counts them, without their rate: the X server there is started
/// on demand, and is not started for a figure.
#[cfg(target_os = "linux")]
fn displays() -> (Option<u32>, Option<u32>) {
    if !crate::x11::wayland_session() {
        let monitors = crate::x11::connect().and_then(|(connection, screen)| {
            let root = crate::x11::root(&connection, screen)?;
            crate::x11::monitors(&connection, root).ok()
        });
        if let Some(monitors) = monitors.filter(|monitors| !monitors.is_empty()) {
            let highest = monitors
                .iter()
                .filter_map(|monitor| monitor.rate)
                // To the nearest hertz.
                .map(|rate| (rate.num + rate.den / 2) / rate.den)
                .max();
            return (u32::try_from(monitors.len()).ok(), highest);
        }
    }
    (connected(Path::new("/sys/class/drm")), None)
}

/// The text of a file, without its end of line.
fn text(path: &Path) -> Option<String> {
    Some(fs::read_to_string(path).ok()?.trim().to_owned())
}

/// The entries of `folder`; none when it cannot be read.
fn entries(folder: &Path) -> impl Iterator<Item = fs::DirEntry> {
    fs::read_dir(folder).into_iter().flatten().flatten()
}

/// Physical cores online: the distinct pairs of a package and a core.
fn physical_cores(cpus: &Path) -> Option<u32> {
    let cores: BTreeSet<(String, String)> = entries(cpus)
        .filter_map(|cpu| {
            let topology = cpu.path().join("topology");
            Some((
                text(&topology.join("physical_package_id"))?,
                text(&topology.join("core_id"))?,
            ))
        })
        .collect();
    u32::try_from(cores.len()).ok().filter(|count| *count > 0)
}

/// Whether the computer runs on the mains: a supply of that kind is
/// online, or it has no battery at all. The battery of a mouse or of a
/// headset does not count (`scope` is `Device`).
fn on_mains(supplies: &Path) -> Option<bool> {
    let mut battery = None;
    let mut mains = None;
    fs::read_dir(supplies).ok()?;
    for supply in entries(supplies) {
        let supply = supply.path();
        if text(&supply.join("scope")).is_some_and(|scope| scope == "Device") {
            continue;
        }
        match text(&supply.join("type")).as_deref() {
            Some("Battery") => {
                let discharging =
                    text(&supply.join("status")).is_some_and(|status| status == "Discharging");
                battery = Some(battery.unwrap_or(false) || discharging);
            }
            Some("Mains" | "USB" | "Wireless") => {
                let online = text(&supply.join("online")).is_some_and(|online| online != "0");
                mains = Some(mains.unwrap_or(false) || online);
            }
            _ => {}
        }
    }
    match (battery, mains) {
        (None, _) => Some(true),
        (Some(_), Some(online)) => Some(online),
        (Some(discharging), None) => Some(!discharging),
    }
}

/// Displays plugged in and in use, as the kernel's graphics drivers say.
fn connected(drm: &Path) -> Option<u32> {
    let count = entries(drm)
        .filter(|output| {
            let output = output.path();
            text(&output.join("status")).is_some_and(|status| status == "connected")
                && text(&output.join("enabled")).is_none_or(|enabled| enabled == "enabled")
        })
        .count();
    u32::try_from(count).ok().filter(|count| *count > 0)
}

/// Whether the session is shown on another computer: one of xrdp or SSH,
/// or an X server reached over the network. A session of a seat is shown
/// here. `None` when nothing says which.
fn is_remote(variable: impl Fn(&str) -> Option<String>) -> Option<bool> {
    let set = |name: &str| variable(name).filter(|value| !value.is_empty());
    let far_display = set("DISPLAY").is_some_and(|name| {
        let host = name.split(':').next().unwrap_or_default();
        !host.is_empty() && host != "unix" && !host.starts_with('/')
    });
    if far_display || set("XRDP_SESSION").is_some() || set("SSH_CONNECTION").is_some() {
        Some(true)
    } else {
        set("XDG_SEAT").map(|_| false)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// A folder of the test's own, removed at its end.
    struct Folder(PathBuf);

    impl Folder {
        fn new(test: &str, files: &[(&str, &str)]) -> Self {
            let root = std::env::temp_dir()
                .join(format!("openrecord-computer-{test}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).unwrap();
            for (name, text) in files {
                let path = root.join(name);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, format!("{text}\n")).unwrap();
            }
            Self(root)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn two_threads_of_a_core_count_once() {
        let mut files = Vec::new();
        for (cpu, package, core) in [(0, 0, 0), (1, 0, 0), (2, 0, 1), (3, 1, 0)] {
            files.push((
                format!("cpu{cpu}/topology/physical_package_id"),
                package.to_string(),
            ));
            files.push((format!("cpu{cpu}/topology/core_id"), core.to_string()));
        }
        files.push(("cpufreq/policy0/core_id".to_owned(), "9".to_owned()));
        let files: Vec<_> = files
            .iter()
            .map(|(name, text)| (name.as_str(), text.as_str()))
            .collect();
        let cpus = Folder::new("cores", &files);
        assert_eq!(physical_cores(&cpus.0), Some(3));
        assert_eq!(physical_cores(&cpus.0.join("gone")), None);
    }

    #[test]
    fn the_power_of_a_laptop_and_of_a_desktop() {
        let unplugged = Folder::new(
            "unplugged",
            &[
                ("AC/type", "Mains"),
                ("AC/online", "0"),
                ("BAT0/type", "Battery"),
                ("BAT0/status", "Discharging"),
            ],
        );
        assert_eq!(on_mains(&unplugged.0), Some(false));
        let plugged = Folder::new(
            "plugged",
            &[
                ("ucsi/type", "USB"),
                ("ucsi/online", "1"),
                ("BAT0/type", "Battery"),
                ("BAT0/status", "Charging"),
            ],
        );
        assert_eq!(on_mains(&plugged.0), Some(true));
        let desktop = Folder::new(
            "desktop",
            &[
                ("mouse/type", "Battery"),
                ("mouse/scope", "Device"),
                ("mouse/status", "Discharging"),
            ],
        );
        assert_eq!(on_mains(&desktop.0), Some(true));
        assert_eq!(on_mains(&desktop.0.join("gone")), None);
    }

    #[test]
    fn only_displays_in_use_count() {
        let drm = Folder::new(
            "drm",
            &[
                ("card1-DP-1/status", "connected"),
                ("card1-DP-1/enabled", "enabled"),
                ("card1-DP-2/status", "connected"),
                ("card1-DP-2/enabled", "disabled"),
                ("card1-HDMI-A-1/status", "disconnected"),
                ("version", "drm 1.1.0"),
            ],
        );
        assert_eq!(connected(&drm.0), Some(1));
        assert_eq!(connected(&drm.0.join("gone")), None);
    }

    #[test]
    fn a_session_shown_elsewhere_is_told() {
        let with = |vars: &'static [(&str, &str)]| {
            is_remote(|name| {
                vars.iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| (*value).to_owned())
            })
        };
        assert_eq!(
            with(&[("XDG_SEAT", "seat0"), ("DISPLAY", ":0")]),
            Some(false)
        );
        assert_eq!(with(&[("DISPLAY", "localhost:10.0")]), Some(true));
        assert_eq!(
            with(&[("XRDP_SESSION", "1"), ("DISPLAY", ":10")]),
            Some(true)
        );
        assert_eq!(with(&[("DISPLAY", ":0")]), None);
    }
}
