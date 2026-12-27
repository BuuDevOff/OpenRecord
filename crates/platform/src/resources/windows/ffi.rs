//! Every Windows call of the resource monitor. This is the only Windows
//! module of the crate that may use `unsafe`; each block states why it is
//! sound (ADR-0015).
//!
//! Sources:
//! - `GetProcessTimes`, `GetSystemTimes`:
//!   <https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocesstimes>,
//!   <https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getsystemtimes>
//! - `PROCESS_MEMORY_COUNTERS_EX`:
//!   <https://learn.microsoft.com/en-us/windows/win32/api/psapi/ns-psapi-process_memory_counters_ex>
//! - `GetProcessHandleCount`:
//!   <https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocesshandlecount>
//! - `MEMORYSTATUSEX`, `GetPhysicallyInstalledSystemMemory`:
//!   <https://learn.microsoft.com/en-us/windows/win32/api/sysinfoapi/ns-sysinfoapi-memorystatusex>,
//!   <https://learn.microsoft.com/en-us/windows/win32/api/sysinfoapi/nf-sysinfoapi-getphysicallyinstalledsystemmemory>
//! - PDH: <https://learn.microsoft.com/en-us/windows/win32/api/pdh/nf-pdh-pdhaddenglishcounterw>,
//!   <https://learn.microsoft.com/en-us/windows/win32/api/pdh/nf-pdh-pdhgetformattedcounterarrayw>,
//!   <https://learn.microsoft.com/en-us/windows/win32/api/pdh/nf-pdh-pdhcollectquerydata>
//! - DXGI: <https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_4/nf-dxgi1_4-idxgiadapter3-queryvideomemoryinfo>,
//!   <https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_4/ne-dxgi1_4-dxgi_memory_segment_group>

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::mem::size_of;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use ::windows::core::{w, Interface, PCWSTR};
use ::windows::Win32::Foundation::{FILETIME, HANDLE, STILL_ACTIVE};
use ::windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter3, IDXGIFactory1, DXGI_ADAPTER_FLAG_REMOTE,
    DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_ERROR_NOT_FOUND, DXGI_MEMORY_SEGMENT_GROUP,
    DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL,
    DXGI_QUERY_VIDEO_MEMORY_INFO,
};
use ::windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT,
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
};
use ::windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use ::windows::Win32::System::SystemInformation::{
    GetPhysicallyInstalledSystemMemory, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use ::windows::Win32::System::Threading::{
    GetActiveProcessorCount, GetActiveProcessorGroupCount, GetCurrentProcess, GetExitCodeProcess,
    GetProcessHandleCount, GetProcessTimes, GetSystemTimes, OpenProcess, ALL_PROCESSOR_GROUPS,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use tracing::debug;

use crate::resources::gpu_engines::AdapterLuid;
use crate::resources::memory::kib_to_bytes;

/// `ERROR_SUCCESS`, the PDH success status.
const PDH_OK: u32 = 0;

/// `PDH_FMT_NOCAP100` from `pdh.h` (`0x00008000`): do not cap values at
/// 100. Not in the `windows` crate's metadata; the value matches the
/// `winapi` 0.3.9 bindings of `pdh.h`. Per-instance values can exceed 100
/// and are clamped by the aggregator after summing, not before.
const PDH_FMT_NOCAP100: PDH_FMT = PDH_FMT(0x0000_8000);

/// Attempts at formatting the counter array before giving up.
const FORMAT_ATTEMPTS: usize = 3;

fn filetime_100ns(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

/// The process a monitor reads.
pub(in crate::resources) enum Target {
    /// This process.
    Own,
    /// Another one, opened to read its counters only.
    Other(OwnedHandle),
}

impl Target {
    /// Another process, with the right to read its times and memory
    /// counters and nothing else. `None` when no such process runs or the
    /// system refuses.
    pub(super) fn open(pid: u32) -> Option<Self> {
        // SAFETY: no pointers; the access right asked for only reads
        // counters.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
        // SAFETY: `OpenProcess` returned a new handle that nothing else
        // owns or closes.
        Some(Self::Other(unsafe {
            OwnedHandle::from_raw_handle(handle.0)
        }))
    }

    /// A handle that stays valid as long as `self`.
    fn handle(&self) -> HANDLE {
        match self {
            // SAFETY: returns a pseudo-handle, always valid; it needs no
            // closing.
            Self::Own => unsafe { GetCurrentProcess() },
            Self::Other(handle) => HANDLE(handle.as_raw_handle()),
        }
    }

    /// Whether the process still runs. The handle keeps the counters of a
    /// process that ended readable, so they alone do not say.
    pub(super) fn is_running(&self) -> bool {
        let mut code = 0_u32;
        // SAFETY: the handle is valid while `self` lives and the pointer
        // refers to a local `u32`.
        unsafe { GetExitCodeProcess(self.handle(), &raw mut code) }.is_ok()
            && code == STILL_ACTIVE.0.cast_unsigned()
    }
}

/// Kernel plus user time of all threads of `target`, in 100 ns.
pub(super) fn process_cpu_time_100ns(target: &Target) -> Option<u64> {
    let mut creation = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: the handle is valid while `target` lives. The four
    // out-pointers refer to locals that outlive the call.
    unsafe {
        GetProcessTimes(
            target.handle(),
            &raw mut creation,
            &raw mut exit,
            &raw mut kernel,
            &raw mut user,
        )
    }
    .ok()?;
    filetime_100ns(kernel).checked_add(filetime_100ns(user))
}

/// System-wide idle, kernel (which includes idle) and user time summed
/// over every processor, in 100 ns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SystemTimes {
    pub idle: u64,
    pub kernel: u64,
    pub user: u64,
}

pub(super) fn system_times_100ns() -> Option<SystemTimes> {
    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: the three out-pointers refer to locals that outlive the
    // call.
    unsafe {
        GetSystemTimes(
            Some(&raw mut idle),
            Some(&raw mut kernel),
            Some(&raw mut user),
        )
    }
    .ok()?;
    Some(SystemTimes {
        idle: filetime_100ns(idle),
        kernel: filetime_100ns(kernel),
        user: filetime_100ns(user),
    })
}

/// Active logical processors in every processor group; 0 on failure.
pub(super) fn active_logical_processors() -> u32 {
    // SAFETY: no pointers; `ALL_PROCESSOR_GROUPS` is a documented argument.
    unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) }
}

/// Active processor groups; 0 on failure.
pub(super) fn active_processor_groups() -> u16 {
    // SAFETY: no arguments.
    unsafe { GetActiveProcessorGroupCount() }
}

/// `PrivateUsage` of `target`: its commit charge, in bytes.
pub(super) fn private_bytes(target: &Target) -> Option<u64> {
    u64::try_from(memory_counters(target)?.PrivateUsage).ok()
}

/// `WorkingSetSize` of `target`: its pages resident in physical memory,
/// shared ones included, in bytes.
pub(super) fn working_set_bytes(target: &Target) -> Option<u64> {
    u64::try_from(memory_counters(target)?.WorkingSetSize).ok()
}

/// `PageFaultCount` of `target`: pages brought in, from the disk or not.
pub(super) fn page_faults(target: &Target) -> Option<u32> {
    Some(memory_counters(target)?.PageFaultCount)
}

/// The memory counters of `target`.
fn memory_counters(target: &Target) -> Option<PROCESS_MEMORY_COUNTERS_EX> {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
    #[allow(clippy::cast_possible_truncation)] // the struct is 80 bytes
    let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    counters.cb = size;
    // SAFETY: the handle is valid while `target` lives. The function takes a
    // `PROCESS_MEMORY_COUNTERS` pointer but fills the larger `_EX` layout,
    // which starts with the same fields, when `cb` is the `_EX` size; the
    // pointer refers to a local of exactly that size.
    unsafe {
        GetProcessMemoryInfo(
            target.handle(),
            (&raw mut counters).cast::<PROCESS_MEMORY_COUNTERS>(),
            size,
        )
    }
    .ok()?;
    Some(counters)
}

/// Kernel object handles `target` holds open (`GetProcessHandleCount`).
pub(super) fn handle_count(target: &Target) -> Option<u64> {
    let mut count = 0_u32;
    // SAFETY: the handle is valid while `target` lives and the pointer
    // refers to a local `u32`, the type the function writes.
    unsafe { GetProcessHandleCount(target.handle(), &raw mut count) }.ok()?;
    Some(u64::from(count))
}

/// Physical memory as `GlobalMemoryStatusEx` reports it, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct MemoryStatus {
    /// Physical memory usable by the OS.
    pub total_phys: u64,
    /// Standby, free and zero page lists.
    pub avail_phys: u64,
}

pub(super) fn memory_status() -> Option<MemoryStatus> {
    #[allow(clippy::cast_possible_truncation)] // the struct is 64 bytes
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..MEMORYSTATUSEX::default()
    };
    // SAFETY: `dwLength` is set as documented and the pointer refers to a
    // local that outlives the call.
    unsafe { GlobalMemoryStatusEx(&raw mut status) }.ok()?;
    Some(MemoryStatus {
        total_phys: status.ullTotalPhys,
        avail_phys: status.ullAvailPhys,
    })
}

/// Physically installed RAM from the SMBIOS tables, in bytes. `None` when
/// the firmware tables are missing or malformed.
pub(super) fn installed_memory_bytes() -> Option<u64> {
    let mut kib = 0_u64;
    // SAFETY: the out-pointer refers to a local that outlives the call.
    unsafe { GetPhysicallyInstalledSystemMemory(&raw mut kib) }.ok()?;
    kib_to_bytes(kib)
}

/// `\GPU Engine(*)\Utilization Percentage`: how busy each engine is, per
/// process.
pub(super) const GPU_ENGINE_UTILIZATION: PCWSTR = w!(r"\GPU Engine(*)\Utilization Percentage");

/// `\GPU Process Memory(*)\Dedicated Usage`: the video memory of each
/// process, per adapter, in bytes.
pub(super) const GPU_PROCESS_DEDICATED: PCWSTR = w!(r"\GPU Process Memory(*)\Dedicated Usage");

/// A PDH query with a single wildcard counter.
pub(super) struct PdhQuery {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
    /// Reused formatting buffer; `u64` keeps it 8-byte aligned, as the
    /// `f64` in `PDH_FMT_COUNTERVALUE_ITEM_W` requires.
    buffer: Vec<u64>,
}

// SAFETY: the handles are owned by this value alone and are only used
// through `&mut self` (the monitor keeps it behind its `Mutex`), so one
// thread at a time calls PDH with them. PDH documents no thread affinity
// for query handles. The query is closed exactly once, in `Drop`.
unsafe impl Send for PdhQuery {}

impl PdhQuery {
    /// Open a real-time query and add `counter`, one of the constants
    /// above, by its English name, so it works on localized Windows.
    pub(super) fn open(counter: PCWSTR) -> Result<Self, u32> {
        let mut query = PDH_HQUERY::default();
        // SAFETY: a null data source selects real-time data; the
        // out-pointer refers to a local that outlives the call.
        let status = unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &raw mut query) };
        if status != PDH_OK {
            return Err(status);
        }
        // From here `Drop` closes the query, also on the error path below.
        let mut this = Self {
            query,
            counter: PDH_HCOUNTER::default(),
            buffer: Vec::new(),
        };
        // SAFETY: the query handle is open; the path is one of this
        // module's static NUL-terminated UTF-16 strings; the out-pointer
        // refers to a field of `this`, which outlives the call.
        let status =
            unsafe { PdhAddEnglishCounterW(this.query, counter, 0, &raw mut this.counter) };
        if status != PDH_OK {
            return Err(status);
        }
        Ok(this)
    }

    /// Take a new raw sample of every instance.
    pub(super) fn collect(&mut self) -> Result<(), u32> {
        // SAFETY: the query handle is open until `Drop`.
        let status = unsafe { PdhCollectQueryData(self.query) };
        if status == PDH_OK {
            Ok(())
        } else {
            Err(status)
        }
    }

    /// Call `visit` with the name of every instance and its value, `None`
    /// unless PDH marks it valid. A rate counter has no valid value until
    /// an instance has been collected twice, so after the first collection
    /// this reports no values or fails.
    pub(super) fn for_each_item(
        &mut self,
        mut visit: impl FnMut(&[u16], Option<f64>),
    ) -> Result<(), u32> {
        let format = PDH_FMT(PDH_FMT_DOUBLE.0 | PDH_FMT_NOCAP100.0);
        for _ in 0..FORMAT_ATTEMPTS {
            // The documented protocol: ask for the size with a null buffer
            // and a zero size, then format into a buffer of that size.
            // Passing a smaller non-zero size is not reliable
            // (PdhGetFormattedCounterArrayW remarks).
            let mut size = 0_u32;
            let mut count = 0_u32;
            // SAFETY: the counter handle is valid while the query is open;
            // with a zero size and no buffer PDH only writes the two
            // out-parameters, which refer to locals.
            let status = unsafe {
                PdhGetFormattedCounterArrayW(
                    self.counter,
                    format,
                    &raw mut size,
                    &raw mut count,
                    None,
                )
            };
            if status == PDH_OK {
                // Nothing to format.
                return Ok(());
            }
            if status != PDH_MORE_DATA {
                return Err(status);
            }
            let bytes = usize::try_from(size).map_err(|_| PDH_MORE_DATA)?;
            self.buffer.clear();
            self.buffer.resize(bytes.div_ceil(8), 0);
            // SAFETY: the buffer holds at least `size` writable bytes and
            // is 8-byte aligned, which `PDH_FMT_COUNTERVALUE_ITEM_W`
            // requires; the other out-parameters refer to locals.
            let status = unsafe {
                PdhGetFormattedCounterArrayW(
                    self.counter,
                    format,
                    &raw mut size,
                    &raw mut count,
                    Some(
                        self.buffer
                            .as_mut_ptr()
                            .cast::<PDH_FMT_COUNTERVALUE_ITEM_W>(),
                    ),
                )
            };
            if status == PDH_MORE_DATA {
                continue;
            }
            if status != PDH_OK {
                return Err(status);
            }
            self.visit_items(count, &mut visit);
            return Ok(());
        }
        Err(PDH_MORE_DATA)
    }

    /// Walk the `count` items PDH just wrote at the start of the buffer.
    /// Their names point into the same buffer, after the items.
    fn visit_items(&self, count: u32, visit: &mut impl FnMut(&[u16], Option<f64>)) {
        let base = self.buffer.as_ptr();
        let buffer_bytes = self.buffer.len() * size_of::<u64>();
        // SAFETY: the `u64` buffer is initialized and its storage may be
        // read as `u16` (smaller alignment, no invalid bit patterns). The
        // view lives no longer than the shared borrow of `self.buffer`.
        let units: &[u16] =
            unsafe { std::slice::from_raw_parts(base.cast::<u16>(), buffer_bytes / 2) };
        let Ok(count) = usize::try_from(count) else {
            return;
        };
        // Never read past the buffer, whatever count PDH reported.
        let capacity = buffer_bytes / size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        let items = base.cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        for index in 0..count.min(capacity) {
            // SAFETY: `index` is below the number of whole items that fit
            // in the buffer, the buffer is 8-byte aligned, and PDH wrote
            // `count` items at its start.
            let item = unsafe { items.add(index).read() };
            let status = item.FmtValue.CStatus;
            // SAFETY: the item was formatted with `PDH_FMT_DOUBLE`, so the
            // union holds `doubleValue`; any bit pattern is a valid `f64`,
            // also for items PDH marks invalid, which are discarded here.
            let raw = unsafe { item.FmtValue.Anonymous.doubleValue };
            let value =
                (status == PDH_CSTATUS_VALID_DATA || status == PDH_CSTATUS_NEW_DATA).then_some(raw);
            if let Some(name) = name_in_buffer(units, base.cast::<u16>(), item.szName.0) {
                visit(name, value);
            }
        }
    }
}

/// The NUL-terminated string `name` points to, if it lies wholly inside
/// `units` (whose first element is at `base`).
fn name_in_buffer(units: &[u16], base: *const u16, name: *const u16) -> Option<&[u16]> {
    let offset_bytes = name.addr().checked_sub(base.addr())?;
    if offset_bytes % 2 != 0 {
        return None;
    }
    let rest = units.get(offset_bytes / 2..)?;
    let length = rest.iter().position(|&unit| unit == 0)?;
    Some(&rest[..length])
}

impl Drop for PdhQuery {
    fn drop(&mut self) {
        if !self.query.is_invalid() {
            // SAFETY: the handle was opened by `PdhOpenQueryW` and is
            // closed only here; closing the query also frees its counter.
            unsafe {
                PdhCloseQuery(self.query);
            }
        }
    }
}

/// A discrete hardware adapter.
struct DiscreteAdapter {
    luid: AdapterLuid,
    name: String,
    adapter: IDXGIAdapter3,
    /// Whether its exclusion as an alias was logged.
    alias_logged: bool,
}

/// Dedicated video memory used by this process, from DXGI.
pub(super) struct DxgiVram {
    factory: IDXGIFactory1,
    adapters: Vec<DiscreteAdapter>,
}

impl DxgiVram {
    pub(super) fn new() -> ::windows::core::Result<Self> {
        // SAFETY: plain factory creation; no pointers are passed.
        let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }?;
        let adapters = discrete_adapters(&factory);
        Ok(Self { factory, adapters })
    }

    /// `CurrentUsage` of the local (dedicated) segment group of node 0,
    /// summed over the discrete adapters for which `is_gpu` holds. `None`
    /// when no such adapter answers.
    ///
    /// `is_gpu` tells real GPUs from aliases: DXGI may list one GPU twice
    /// under two LUIDs (measured with a Parsec virtual display installed:
    /// the RTX 3090 Ti appeared twice and both entries reported this
    /// process's usage of the one card), and only the real one has GPU
    /// engines in PDH.
    pub(super) fn process_usage_bytes(
        &mut self,
        is_gpu: impl Fn(AdapterLuid) -> bool,
    ) -> Option<u64> {
        // SAFETY: the factory is a valid COM object owned by `self`.
        if !unsafe { self.factory.IsCurrent() }.as_bool() {
            // Adapters were added, removed or changed: enumerate again.
            // SAFETY: plain factory creation; no pointers are passed.
            if let Ok(factory) = unsafe { CreateDXGIFactory1::<IDXGIFactory1>() } {
                self.adapters = discrete_adapters(&factory);
                self.factory = factory;
            }
        }
        let mut total: Option<u64> = None;
        for entry in &mut self.adapters {
            if !is_gpu(entry.luid) {
                if !entry.alias_logged {
                    debug!(
                        name = %entry.name,
                        luid = %format_luid(entry.luid),
                        "resource monitor: adapter not counted (no GPU engines in PDH, an alias)"
                    );
                    entry.alias_logged = true;
                }
                continue;
            }
            if let Some(info) = query_memory(&entry.adapter, DXGI_MEMORY_SEGMENT_GROUP_LOCAL) {
                total = Some(total.unwrap_or(0).saturating_add(info.CurrentUsage));
            }
        }
        total
    }
}

fn query_memory(
    adapter: &IDXGIAdapter3,
    group: DXGI_MEMORY_SEGMENT_GROUP,
) -> Option<DXGI_QUERY_VIDEO_MEMORY_INFO> {
    let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
    // SAFETY: the adapter is a valid COM object; node 0 always exists;
    // the out-pointer refers to a local that outlives the call.
    unsafe { adapter.QueryVideoMemoryInfo(0, group, &raw mut info) }.ok()?;
    Some(info)
}

/// Hardware adapters with their own video memory.
///
/// Software and remote adapters are skipped, as are adapters without
/// `IDXGIAdapter3` (WDDM 2.0). An adapter counts as discrete when its
/// non-local segment group has a budget: on a UMA adapter the local
/// group already is system memory and the non-local budget is zero.
fn discrete_adapters(factory: &IDXGIFactory1) -> Vec<DiscreteAdapter> {
    let mut discrete = Vec::new();
    for index in 0.. {
        // SAFETY: the factory is a valid COM object; enumeration stops at
        // the first index that returns `DXGI_ERROR_NOT_FOUND`.
        let adapter = match unsafe { factory.EnumAdapters1(index) } {
            Ok(adapter) => adapter,
            Err(error) if error.code() == DXGI_ERROR_NOT_FOUND => break,
            Err(error) => {
                debug!(index, %error, "resource monitor: DXGI adapter enumeration failed");
                break;
            }
        };
        // SAFETY: the adapter is a valid COM object.
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        let name_length = desc
            .Description
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(desc.Description.len());
        let name = String::from_utf16_lossy(&desc.Description[..name_length]);
        let adapter_luid = AdapterLuid {
            high: desc.AdapterLuid.HighPart.cast_unsigned(),
            low: desc.AdapterLuid.LowPart,
        };
        let luid = format_luid(adapter_luid);
        let flags = desc.Flags;
        let skipped_flags = DXGI_ADAPTER_FLAG_SOFTWARE.0 | DXGI_ADAPTER_FLAG_REMOTE.0;
        if flags & skipped_flags.cast_unsigned() != 0 {
            debug!(%name, %luid, flags, "resource monitor: adapter skipped (software or remote)");
            continue;
        }
        let Ok(adapter3) = adapter.cast::<IDXGIAdapter3>() else {
            debug!(%name, %luid, "resource monitor: adapter skipped (no IDXGIAdapter3)");
            continue;
        };
        let local = query_memory(&adapter3, DXGI_MEMORY_SEGMENT_GROUP_LOCAL);
        let non_local = query_memory(&adapter3, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL);
        let is_discrete = non_local.is_some_and(|info| info.Budget > 0);
        debug!(
            %name,
            %luid,
            flags,
            dedicated_video_memory = desc.DedicatedVideoMemory,
            shared_system_memory = desc.SharedSystemMemory,
            local_budget = local.map(|info| info.Budget),
            non_local_budget = non_local.map(|info| info.Budget),
            classification = if is_discrete { "discrete" } else { "uma" },
            "resource monitor: DXGI adapter"
        );
        if is_discrete {
            discrete.push(DiscreteAdapter {
                luid: adapter_luid,
                name,
                adapter: adapter3,
                alias_logged: false,
            });
        }
    }
    discrete
}

/// A LUID as PDH instance names spell it.
fn format_luid(luid: AdapterLuid) -> String {
    format!("0x{:08X}_0x{:08X}", luid.high, luid.low)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filetime_joins_high_and_low_parts() {
        let time = FILETIME {
            dwLowDateTime: 0x89AB_CDEF,
            dwHighDateTime: 0x0123_4567,
        };
        assert_eq!(filetime_100ns(time), 0x0123_4567_89AB_CDEF);
    }

    #[test]
    fn names_are_read_only_inside_the_buffer() {
        let units: Vec<u16> = "ab\0cd\0ef".encode_utf16().collect();
        let base = units.as_ptr();
        assert_eq!(name_in_buffer(&units, base, base), Some(&units[0..2]));
        let second = base.wrapping_add(3);
        assert_eq!(name_in_buffer(&units, base, second), Some(&units[3..5]));
        // No NUL before the end of the buffer.
        let unterminated = base.wrapping_add(6);
        assert_eq!(name_in_buffer(&units, base, unterminated), None);
        // Before the buffer and past its end.
        assert_eq!(name_in_buffer(&units, base, base.wrapping_sub(1)), None);
        assert_eq!(name_in_buffer(&units, base, base.wrapping_add(100)), None);
        // Odd byte offset.
        let odd = base.wrapping_byte_add(1);
        assert_eq!(name_in_buffer(&units, base, odd), None);
    }

    #[test]
    fn os_readings_are_available() {
        assert!(process_cpu_time_100ns(&Target::Own).is_some());
        let times = system_times_100ns().expect("GetSystemTimes");
        assert!(times.kernel >= times.idle);
        assert!(active_logical_processors() >= 1);
        assert!(active_processor_groups() >= 1);
        assert!(private_bytes(&Target::Own).is_some_and(|bytes| bytes > 0));
        let status = memory_status().expect("GlobalMemoryStatusEx");
        assert!(status.total_phys >= status.avail_phys);
    }
}
