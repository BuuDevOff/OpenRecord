//! What the performance statistics say of the computer beside its parts
//! (ADR-0369): the processor's physical cores, its power, its displays,
//! and the time a thread of this process took. Read at most once a
//! session. Nothing here names the computer or a part of it.
//!
//! | Field | Windows | Elsewhere |
//! |---|---|---|
//! | physical cores | `GetLogicalProcessorInformationEx` | none |
//! | on the mains | `GetSystemPowerStatus` | none |
//! | remote session | `GetSystemMetrics(SM_REMOTESESSION)` | none |
//! | displays | `GetSystemMetrics(SM_CMONITORS)` | none |
//! | highest refresh rate | `EnumDisplaySettingsW` | none |
//! | a thread's time | `GetThreadTimes` | none |

use std::time::Duration;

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
        #[cfg(not(windows))]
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
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn this_computer_says_what_it_is() {
        let read = Computer::read();
        let threads = std::thread::available_parallelism().map_or(1, usize::from);
        let cores = read.cores.expect("its cores");
        assert!((1..=u32::try_from(threads).unwrap().max(1)).contains(&cores) || cores > 64);
        assert!(read.remote.is_some());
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
