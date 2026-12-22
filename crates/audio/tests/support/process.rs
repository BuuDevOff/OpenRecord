//! CPU time and private memory of the whole test process, for the
//! benchmarks (TASK 6.1v). These count what a counting allocator cannot
//! see: memory a system codec allocates for itself, and the CPU time of
//! every thread, the engine's and the codec's own included.
//!
//! On Windows they read `GetProcessTimes` and `K32GetProcessMemoryInfo`
//! from kernel32, which every Windows process already links; elsewhere
//! they return `None` and the benchmarks print "n/a".
//!
//! Pulled in with `#[path = "support/process.rs"] mod process;` (the
//! codec benchmarks of `openrecord-audio-codecs` point at this file too).

#![allow(dead_code)]
#![allow(unsafe_code)]

use std::time::Duration;

/// User plus kernel CPU time of every thread of this process so far.
#[must_use]
pub fn cpu_time() -> Option<Duration> {
    imp::cpu_time()
}

/// Private bytes committed by this process (its "commit size").
#[must_use]
pub fn private_bytes() -> Option<u64> {
    imp::private_bytes()
}

/// `value` as text, or "n/a".
#[must_use]
pub fn or_na<T: std::fmt::Display>(value: Option<T>) -> String {
    value.map_or_else(|| "n/a".to_owned(), |v| v.to_string())
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::time::Duration;

    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    impl FileTime {
        /// The time in 100 ns units.
        fn ticks(&self) -> u64 {
            (u64::from(self.high) << 32) | u64::from(self.low)
        }
    }

    /// `PROCESS_MEMORY_COUNTERS_EX`.
    #[repr(C)]
    #[derive(Default)]
    struct MemoryCounters {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
        private_usage: usize,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn GetProcessTimes(
            process: *mut c_void,
            creation: *mut FileTime,
            exit: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
        fn K32GetProcessMemoryInfo(
            process: *mut c_void,
            counters: *mut MemoryCounters,
            size: u32,
        ) -> i32;
    }

    pub fn cpu_time() -> Option<Duration> {
        let mut creation = FileTime::default();
        let mut exit = FileTime::default();
        let mut kernel = FileTime::default();
        let mut user = FileTime::default();
        // SAFETY: `GetCurrentProcess` returns a pseudo-handle that needs
        // no closing; the four pointers are to live, writable `FILETIME`
        // values with the layout the function expects.
        let ok = unsafe {
            GetProcessTimes(
                GetCurrentProcess(),
                &raw mut creation,
                &raw mut exit,
                &raw mut kernel,
                &raw mut user,
            )
        };
        (ok != 0).then(|| Duration::from_nanos((kernel.ticks() + user.ticks()) * 100))
    }

    pub fn private_bytes() -> Option<u64> {
        let mut counters = MemoryCounters {
            cb: u32::try_from(std::mem::size_of::<MemoryCounters>()).ok()?,
            ..MemoryCounters::default()
        };
        // SAFETY: the pseudo-handle needs no closing; `counters` is a
        // live `PROCESS_MEMORY_COUNTERS_EX` whose `cb` gives its size,
        // passed again as `size`.
        let ok =
            unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &raw mut counters, counters.cb) };
        (ok != 0).then(|| u64::try_from(counters.private_usage).unwrap_or(u64::MAX))
    }
}

#[cfg(not(windows))]
mod imp {
    use std::time::Duration;

    pub fn cpu_time() -> Option<Duration> {
        None
    }

    pub fn private_bytes() -> Option<u64> {
        None
    }
}
