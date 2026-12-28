//! The graphics cards of a Linux computer (ADR-0398): this process's own
//! files on them, AMD's load in `/sys`, and NVIDIA's library.

use std::fs;
use std::path::Path;
use std::time::Instant;

use super::cpu::clamp_percent;
use super::drm::Clients;
use super::engines::ProcessEngines;
use super::nvml::Nvml;

/// One reading of the graphics cards; `None` for what no driver tells.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct GpuReading {
    pub engines: Option<ProcessEngines>,
    /// The busiest card, by every program.
    pub system: Option<f32>,
    /// Video memory of this process, in bytes.
    pub memory: Option<u64>,
    /// The encoder this process uses, by every program.
    pub encode: Option<f32>,
}

/// NVIDIA's library: asked for once this process uses such a card, since
/// opening it wakes a card that sleeps.
#[derive(Debug, Default)]
enum Nvidia {
    #[default]
    NotAsked,
    Missing,
    Open(Nvml),
}

/// What is kept between two samples.
#[derive(Debug, Default)]
pub(super) struct Gpu {
    last: Option<(Instant, Clients)>,
    nvidia: Nvidia,
    engines: Option<ProcessEngines>,
}

impl Gpu {
    /// The engines at the last sample.
    pub(super) fn engines(&self) -> Option<ProcessEngines> {
        self.engines
    }

    pub(super) fn sample(&mut self) -> GpuReading {
        let (clients, uses_nvidia) = own_clients();
        let now = Instant::now();
        let kernel = self.last.as_ref().and_then(|(then, before)| {
            let elapsed = now.saturating_duration_since(*then).as_nanos();
            clients.engines_since(before, u64::try_from(elapsed).ok()?)
        });
        let memory = clients.video_memory();
        self.last = Some((now, clients));

        if uses_nvidia && matches!(self.nvidia, Nvidia::NotAsked) {
            self.nvidia = Nvml::open().map_or(Nvidia::Missing, Nvidia::Open);
        }
        let nvidia = match &mut self.nvidia {
            Nvidia::Open(nvml) => nvml.read(std::process::id()),
            _ => GpuReading::default(),
        };
        self.engines = both(kernel, nvidia.engines, ProcessEngines::with);
        GpuReading {
            engines: self.engines,
            system: both(
                amd_busy(Path::new("/sys/class/drm")),
                nvidia.system,
                f32::max,
            ),
            memory: both(memory, nvidia.memory, u64::saturating_add),
            encode: nvidia.encode,
        }
    }
}

/// One of the two, or both put together.
pub(super) fn both<T>(one: Option<T>, other: Option<T>, join: impl Fn(T, T) -> T) -> Option<T> {
    [one, other].into_iter().flatten().reduce(join)
}

/// The clients this process has on the cards, and whether it uses one of
/// NVIDIA's.
fn own_clients() -> (Clients, bool) {
    let mut clients = Clients::default();
    let mut nvidia = false;
    for open in fs::read_dir("/proc/self/fd")
        .into_iter()
        .flatten()
        .flatten()
    {
        let Ok(target) = fs::read_link(open.path()) else {
            continue;
        };
        if target.starts_with("/dev/dri") {
            let info = Path::new("/proc/self/fdinfo").join(open.file_name());
            if let Ok(info) = fs::read_to_string(info) {
                clients.add(&info);
            }
        } else if let Some(card) = target
            .to_str()
            .and_then(|to| to.strip_prefix("/dev/nvidia"))
        {
            // `/dev/nvidia0`, not `/dev/nvidiactl`.
            nvidia |= card.bytes().all(|byte| byte.is_ascii_digit()) && !card.is_empty();
        }
    }
    (clients, nvidia)
}

/// The load of the busiest AMD card, which `amdgpu` writes in `folder`.
fn amd_busy(folder: &Path) -> Option<f32> {
    fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter_map(|card| {
            let device = card.path().join("device");
            // Asking a card that sleeps would wake it.
            let asleep = fs::read_to_string(device.join("power/runtime_status"))
                .is_ok_and(|status| status.trim() == "suspended");
            let busy = device.join("gpu_busy_percent");
            if asleep {
                return busy.exists().then_some(0.0);
            }
            let busy: f64 = fs::read_to_string(busy).ok()?.trim().parse().ok()?;
            clamp_percent(busy)
        })
        .reduce(f32::max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_busiest_amd_card_counts_and_one_asleep_is_idle() {
        let folder = std::env::temp_dir().join(format!("openrecord-drm-{}", std::process::id()));
        let card = |name: &str, status: &str, busy: Option<&str>| {
            let device = folder.join(name).join("device");
            fs::create_dir_all(device.join("power")).unwrap();
            fs::write(device.join("power/runtime_status"), status).unwrap();
            if let Some(busy) = busy {
                fs::write(device.join("gpu_busy_percent"), busy).unwrap();
            }
        };
        card("card0", "active\n", None);
        assert_eq!(amd_busy(&folder), None);
        card("card1", "suspended\n", Some("99\n"));
        assert_eq!(amd_busy(&folder), Some(0.0));
        card("card2", "active\n", Some("37\n"));
        assert_eq!(amd_busy(&folder), Some(37.0));
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(amd_busy(&folder), None);
    }
}
