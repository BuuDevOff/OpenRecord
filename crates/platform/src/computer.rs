//! What the performance statistics say of the computer beside its parts
//! (ADR-0369): the processor's physical cores, its power, its displays,
//! and the time a thread of this process took. Read at most once a
//! session. Nothing here names the computer or a part of it.
//!
//! | Field | Windows | Linux | macOS |
//! |---|---|---|---|
//! | physical cores | `GetLogicalProcessorInformationEx` | `/sys/devices/system/cpu` | `hw.physicalcpu` |
//! | on the mains | `GetSystemPowerStatus` | `/sys/class/power_supply` | `IOPSGetProvidingPowerSourceType` |
//! | remote session | `GetSystemMetrics(SM_REMOTESESSION)` | the session's variables | none |
//! | displays | `GetSystemMetrics(SM_CMONITORS)` | RandR on X11, `/sys/class/drm` on Wayland | `CGGetActiveDisplayList` |
//! | highest refresh rate | `EnumDisplaySettingsW` | RandR on X11, none on Wayland | `CGDisplayModeGetRefreshRate`, none where macOS answers 0 |
//! | a thread's time | `GetThreadTimes` | `CLOCK_THREAD_CPUTIME_ID` | `CLOCK_THREAD_CPUTIME_ID` |

use std::time::Duration;

#[cfg(any(target_os = "linux", test))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(all(target_os = "macos", not(target_arch = "x86_64")))]
pub(crate) use macos::processor_name;
#[cfg(windows)]
mod win32;

/// How the computer is set up now; `None` where it does not say.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Computer {
    /// Physical processor cores.
    pub cores: Option<u32>,
    /// Whether it runs on the mains; otherwise on its battery.
    pub on_mains: Option<bool>,
    /// Whether the session is shown on another computer.
    pub remote: Option<bool>,
    /// Displays in use.
    pub displays: Option<u32>,
    /// The highest refresh rate among them, in hertz.
    pub refresh_hz: Option<u32>,
}

impl Computer {
    /// Read it now: a few system calls.
    #[must_use]
    pub fn read() -> Self {
        #[cfg(windows)]
        {
            let count = |found: u32| (found > 0).then_some(found);
            Self {
                cores: count(win32::physical_cores()),
                on_mains: win32::on_mains(),
                remote: Some(win32::is_remote()),
                displays: count(win32::displays()),
                refresh_hz: win32::highest_refresh(),
            }
        }
        #[cfg(target_os = "linux")]
        {
            linux::read()
        }
        #[cfg(target_os = "macos")]
        {
            macos::read()
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        {
            Self::default()
        }
    }
}

/// The processor time the calling thread took since it began.
#[must_use]
pub fn thread_time() -> Option<Duration> {
    #[cfg(windows)]
    {
        win32::thread_time()
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        let taken = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
        Some(Duration::new(
            u64::try_from(taken.tv_sec).ok()?,
            u32::try_from(taken.tv_nsec).ok()?,
        ))
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        None
    }
}

#[cfg(all(test, any(windows, target_os = "linux", target_os = "macos")))]
mod tests {
    use super::*;

    #[test]
    fn this_computer_says_what_it_is() {
        let read = Computer::read();
        let threads = std::thread::available_parallelism().map_or(1, usize::from);
        let cores = read.cores.expect("its cores");
        assert!(cores >= 1);
        // A container may be given fewer threads than the computer has.
        if cfg!(windows) {
            assert!(cores <= u32::try_from(threads).unwrap() || cores > 64);
        }
        if cfg!(windows) {
            assert!(read.remote.is_some());
        }
        if let Some(hertz) = read.refresh_hz {
            assert!((2..=2000).contains(&hertz), "{hertz}");
        }
    }

    #[test]
    fn a_thread_that_works_takes_time() {
        let before = thread_time().expect("a time");
        let began = std::time::Instant::now();
        // The system adds a thread's time up a tick at a time.
        while thread_time().expect("a time") == before {
            assert!(began.elapsed() < Duration::from_secs(20));
            std::hint::black_box((0..10_000).sum::<u64>());
        }
    }
}
