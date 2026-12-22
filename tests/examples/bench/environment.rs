//! The machine and build a benchmark ran on: OS, CPU model, logical
//! processors, memory, GPU models and drivers, app version and commit.
//! Nothing else: no user, host or path.

use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use openrecord_application::ports::resources::ResourceMonitor;
use openrecord_platform::SystemResourceMonitor;
use serde_json::{json, Value};

/// What a benchmark ran on, as JSON.
pub fn collect() -> Value {
    let memory = SystemResourceMonitor::new()
        .sample()
        .system_memory_total_bytes;
    json!({
        "os": os_version(),
        "os_family": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "cpu_model": cpu_model(),
        "logical_processors": logical_processors(),
        "memory_total_bytes": memory,
        "gpus": gpus(),
        "app_version": env!("CARGO_PKG_VERSION"),
        "commit": git(&["rev-parse", "--short=10", "HEAD"]),
        "tracked_changes": git(&["status", "--porcelain", "--untracked-files=no"])
            .map(|status| !status.is_empty()),
        "build": if cfg!(debug_assertions) { "debug" } else { "release" },
        "rustc": command_line("rustc", &["--version"]),
        "started_utc": utc_stamp(SystemTime::now()),
    })
}

/// Logical processors this process may run on.
pub fn logical_processors() -> usize {
    std::thread::available_parallelism().map_or(1, std::num::NonZero::get)
}

/// The first line a command prints, trimmed; `None` when it fails.
fn command_line(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_owned)
}

fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

#[cfg(windows)]
fn os_version() -> Option<String> {
    // "Microsoft Windows [Version 10.0.26300.1234]"
    command_line("cmd", &["/d", "/c", "ver"])
}

#[cfg(target_os = "linux")]
fn os_version() -> Option<String> {
    let release = std::fs::read_to_string("/etc/os-release").ok();
    let name = release.as_deref().and_then(|text| {
        text.lines()
            .find_map(|line| line.strip_prefix("PRETTY_NAME="))
            .map(|value| value.trim_matches('"').to_owned())
    });
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .ok()
        .map(|text| text.trim().to_owned());
    match (name, kernel) {
        (Some(name), Some(kernel)) => Some(format!("{name}, Linux {kernel}")),
        (name, kernel) => name.or(kernel),
    }
}

#[cfg(target_os = "macos")]
fn os_version() -> Option<String> {
    command_line("sw_vers", &["-productVersion"]).map(|version| format!("macOS {version}"))
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn os_version() -> Option<String> {
    None
}

/// The processor's brand string, from `cpuid` on x86-64.
#[cfg(target_arch = "x86_64")]
fn cpu_model() -> Option<String> {
    use std::arch::x86_64::__cpuid;
    // Leaves 0x8000_0002 to 0x8000_0004 hold the 48-byte brand string
    // when the extended leaf count reaches them.
    if __cpuid(0x8000_0000).eax < 0x8000_0004 {
        return None;
    }
    let mut bytes = Vec::with_capacity(48);
    for leaf in 0x8000_0002_u32..=0x8000_0004 {
        let registers = __cpuid(leaf);
        for register in [registers.eax, registers.ebx, registers.ecx, registers.edx] {
            bytes.extend_from_slice(&register.to_le_bytes());
        }
    }
    let text = String::from_utf8_lossy(&bytes);
    let model = text.trim_matches(char::from(0)).trim();
    (!model.is_empty()).then(|| model.to_owned())
}

#[cfg(all(not(target_arch = "x86_64"), target_os = "linux"))]
fn cpu_model() -> Option<String> {
    let info = std::fs::read_to_string("/proc/cpuinfo").ok()?;
    info.lines()
        .find_map(|line| line.strip_prefix("model name"))
        .and_then(|rest| rest.split_once(':'))
        .map(|(_, model)| model.trim().to_owned())
}

#[cfg(all(not(target_arch = "x86_64"), target_os = "macos"))]
fn cpu_model() -> Option<String> {
    command_line("sysctl", &["-n", "machdep.cpu.brand_string"])
}

#[cfg(all(
    not(target_arch = "x86_64"),
    not(any(target_os = "linux", target_os = "macos"))
))]
fn cpu_model() -> Option<String> {
    None
}

/// Hardware adapters DXGI lists, with their user-mode driver version.
#[cfg(windows)]
fn gpus() -> Value {
    use windows::core::Interface;
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, IDXGIDevice, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
    };

    // SAFETY: creates a factory object; no arguments.
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return Value::Array(Vec::new());
    };
    let mut adapters: Vec<Value> = Vec::new();
    for index in 0.. {
        // SAFETY: `factory` is live; a missing index returns an error.
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else {
            break;
        };
        // SAFETY: `adapter` is live; GetDesc1 only fills its result.
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0.cast_unsigned() != 0 {
            continue;
        }
        let length = desc
            .Description
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(desc.Description.len());
        // SAFETY: `adapter` is live; the call only reads the interface id
        // and returns the user-mode driver version for DXGI 1.x devices.
        let driver = unsafe { adapter.CheckInterfaceSupport(&IDXGIDevice::IID) }
            .ok()
            .map(|version| {
                let parts = version.cast_unsigned().to_be_bytes();
                let part = |at: usize| u16::from_be_bytes([parts[at], parts[at + 1]]);
                format!("{}.{}.{}.{}", part(0), part(2), part(4), part(6))
            });
        let entry = json!({
            "model": String::from_utf16_lossy(&desc.Description[..length]),
            "vendor_id": format!("{:#06x}", desc.VendorId),
            "driver": driver,
            "dedicated_video_memory_bytes": desc.DedicatedVideoMemory,
        });
        // DXGI lists one GPU more than once when a virtual display renders
        // on it, under another LUID: identical entries are counted, not
        // repeated (two identical GPUs read the same way).
        let found = adapters.iter().position(|known| {
            known["model"] == entry["model"]
                && known["driver"] == entry["driver"]
                && known["dedicated_video_memory_bytes"] == entry["dedicated_video_memory_bytes"]
        });
        if let Some(index) = found {
            let count = adapters[index]["dxgi_entries"].as_u64().unwrap_or(1);
            adapters[index]["dxgi_entries"] = json!(count + 1);
        } else {
            let mut entry = entry;
            entry["dxgi_entries"] = json!(1);
            adapters.push(entry);
        }
    }
    Value::Array(adapters)
}

#[cfg(not(windows))]
fn gpus() -> Value {
    Value::Array(Vec::new())
}

/// `YYYY-MM-DDTHHMMSSZ` in UTC, for folder names and records.
pub fn utc_stamp(time: SystemTime) -> String {
    let seconds = time
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let days = i64::try_from(seconds / 86_400).unwrap_or(0);
    let of_day = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}{:02}{:02}Z",
        of_day / 3600,
        of_day / 60 % 60,
        of_day % 60
    )
}

/// The proleptic Gregorian date of a day count from 1970-01-01
/// (H. Hinnant's `civil_from_days`).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let of_era = shifted.rem_euclid(146_097);
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let day_of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = u32::try_from(day_of_year - (153 * month_index + 2) / 5 + 1).unwrap_or(1);
    let month = u32::try_from(if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    })
    .unwrap_or(1);
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}
