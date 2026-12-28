//! Every macOS call of the resource monitor. This module may
//! use `unsafe`; each block states why it is sound (ADR-0015).
//!
//! Mach ports and task information come from `mach2`, because `libc`
//! deprecates its own Mach bindings (since 0.2.55) in favour of it; the
//! BSD calls and host statistics come from `libc`.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::{c_char, c_void, CStr};
use std::mem::{offset_of, size_of};
use std::ptr::NonNull;

use mach2::kern_return::KERN_SUCCESS;
use mach2::mach_init::mach_host_self;
use mach2::mach_port::mach_port_deallocate;
use mach2::message::mach_msg_type_number_t;
use mach2::port::{mach_port_t, MACH_PORT_NULL};
use mach2::task::task_info;
use mach2::task_info::{task_vm_info, TASK_VM_INFO};
use mach2::traps::mach_task_self;
use mach2::vm_types::{integer_t, natural_t};
use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString, CFType};

/// A send right to this machine's host port, released on drop.
pub(super) struct HostPort(mach_port_t);

impl HostPort {
    pub(super) fn get() -> Option<Self> {
        // SAFETY: no arguments; the returned send right is owned by the
        // new value and released in `Drop`.
        let port = unsafe { mach_host_self() };
        (port != MACH_PORT_NULL).then_some(Self(port))
    }

    /// Cumulative CPU ticks of every processor, indexed by
    /// `CPU_STATE_USER`, `_SYSTEM`, `_IDLE` and `_NICE`. Each wraps at
    /// `u32::MAX`.
    pub(super) fn cpu_ticks(&self) -> Option<[natural_t; 4]> {
        // SAFETY: `host_cpu_load_info` only holds integers, for which all
        // zero bits are a valid value.
        let mut info: libc::host_cpu_load_info = unsafe { std::mem::zeroed() };
        let mut count: libc::mach_msg_type_number_t = libc::HOST_CPU_LOAD_INFO_COUNT;
        // SAFETY: `info` is a `host_cpu_load_info` of exactly
        // `HOST_CPU_LOAD_INFO_COUNT` integers, which the kernel fills; the
        // count pointer refers to a local; the port is a valid host port.
        let result = unsafe {
            libc::host_statistics(
                self.0,
                libc::HOST_CPU_LOAD_INFO,
                (&raw mut info).cast::<libc::integer_t>(),
                &raw mut count,
            )
        };
        (result == KERN_SUCCESS).then_some(info.cpu_ticks)
    }

    /// Page counts of `vm_statistics64`.
    pub(super) fn vm_pages(&self) -> Option<VmPages> {
        // SAFETY: `vm_statistics64` only holds integers, for which all
        // zero bits are a valid value.
        let mut stats: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
        let mut count: libc::mach_msg_type_number_t = libc::HOST_VM_INFO64_COUNT;
        // SAFETY: `stats` holds `HOST_VM_INFO64_COUNT` integers; the
        // kernel writes at most `count` of them and lowers `count` to what
        // it wrote. The count pointer refers to a local; the port is a
        // valid host port.
        let result = unsafe {
            libc::host_statistics64(
                self.0,
                libc::HOST_VM_INFO64,
                (&raw mut stats).cast::<libc::integer_t>(),
                &raw mut count,
            )
        };
        if result != KERN_SUCCESS {
            return None;
        }
        // The fields used below belong to revision 1 of the structure;
        // refuse an older kernel that filled less.
        let needed = (offset_of!(libc::vm_statistics64, internal_page_count)
            + size_of::<natural_t>())
            / size_of::<libc::integer_t>();
        if usize::try_from(count).ok()? < needed {
            return None;
        }
        // Copies out of the packed structure; no field is borrowed.
        let internal = stats.internal_page_count;
        let purgeable = stats.purgeable_count;
        let wired = stats.wire_count;
        let compressor = stats.compressor_page_count;
        Some(VmPages {
            internal: u64::from(internal),
            purgeable: u64::from(purgeable),
            wired: u64::from(wired),
            compressor: u64::from(compressor),
        })
    }
}

impl Drop for HostPort {
    fn drop(&mut self) {
        // SAFETY: the send right was obtained from `mach_host_self` and is
        // released exactly once, here, in this task's IPC space.
        unsafe {
            mach_port_deallocate(mach_task_self(), self.0);
        }
    }
}

/// Page counts used for the "Memory Used" figure.
#[derive(Debug, Clone, Copy)]
pub(super) struct VmPages {
    pub internal: u64,
    pub purgeable: u64,
    pub wired: u64,
    pub compressor: u64,
}

/// User plus system CPU time of this process, in microseconds.
pub(super) fn process_cpu_micros() -> Option<u64> {
    let usage = usage()?;
    micros(usage.ru_utime)?.checked_add(micros(usage.ru_stime)?)
}

/// Page faults of this process, with and without a read from the disk.
pub(super) fn page_faults() -> Option<u64> {
    let usage = usage()?;
    u64::try_from(usage.ru_minflt)
        .ok()?
        .checked_add(u64::try_from(usage.ru_majflt).ok()?)
}

fn usage() -> Option<libc::rusage> {
    // SAFETY: `rusage` only holds integers and `timeval`s, for which all
    // zero bits are a valid value.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: the pointer refers to a local `rusage` that outlives the
    // call.
    let read = unsafe { libc::getrusage(libc::RUSAGE_SELF, &raw mut usage) };
    (read == 0).then_some(usage)
}

fn micros(time: libc::timeval) -> Option<u64> {
    let seconds = u64::try_from(time.tv_sec).ok()?;
    let microseconds = u64::try_from(time.tv_usec).ok()?;
    seconds.checked_mul(1_000_000)?.checked_add(microseconds)
}

/// The memory of this task, in bytes.
#[derive(Debug, Clone, Copy)]
pub(super) struct TaskMemory {
    /// `phys_footprint`: the memory charged to it, including compressed and
    /// IOKit memory.
    pub footprint: u64,
    /// `resident_size`: its pages in physical memory, shared ones included.
    pub resident: u64,
}

pub(super) fn task_memory() -> Option<TaskMemory> {
    let mut info = task_vm_info::default();
    let full = size_of::<task_vm_info>() / size_of::<natural_t>();
    let mut count = mach_msg_type_number_t::try_from(full).ok()?;
    // SAFETY: `info` is a `task_vm_info` of `count` natural-sized words;
    // the kernel writes at most `count` of them and lowers `count` to
    // what it wrote. `mach_task_self` names this task.
    let result = unsafe {
        task_info(
            mach_task_self(),
            TASK_VM_INFO,
            (&raw mut info).cast::<integer_t>(),
            &raw mut count,
        )
    };
    if result != KERN_SUCCESS {
        return None;
    }
    // `phys_footprint` belongs to revision 1; refuse an older kernel
    // that did not fill it.
    let needed =
        (offset_of!(task_vm_info, phys_footprint) + size_of::<u64>()) / size_of::<natural_t>();
    if usize::try_from(count).ok()? < needed {
        return None;
    }
    // Copies out of the packed structure; no field is borrowed.
    let (footprint, resident) = (info.phys_footprint, info.resident_size);
    Some(TaskMemory {
        footprint,
        resident,
    })
}

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOServiceMatching(name: *const c_char) -> *mut c_void;
    fn IOServiceGetMatchingServices(
        main_port: mach_port_t,
        matching: *mut c_void,
        existing: *mut mach_port_t,
    ) -> i32;
    fn IOIteratorNext(iterator: mach_port_t) -> mach_port_t;
    fn IOObjectRelease(object: mach_port_t) -> i32;
    fn IORegistryEntryCreateCFProperty(
        entry: mach_port_t,
        key: *const c_void,
        allocator: *const c_void,
        options: u32,
    ) -> *mut c_void;
}

/// An object of the I/O registry, released when dropped.
struct RegistryObject(mach_port_t);

impl Drop for RegistryObject {
    fn drop(&mut self) {
        // SAFETY: the object was handed over by the call that gave it, and
        // is released once, here.
        unsafe { IOObjectRelease(self.0) };
    }
}

/// How busy the busiest graphics card is, by every program, in percent: the
/// "Device Utilization %" its driver publishes, which Activity Monitor
/// shows. `None` where no driver does, as in most virtual machines.
pub(super) fn gpu_percent() -> Option<f64> {
    let mut iterator: mach_port_t = MACH_PORT_NULL;
    // SAFETY: the name ends with a NUL. The dictionary made of it, null or
    // not, is taken over by the second call, which writes `iterator`; port
    // 0 is the default main port.
    let found = unsafe {
        let matching = IOServiceMatching(c"IOAccelerator".as_ptr());
        if matching.is_null() {
            return None;
        }
        IOServiceGetMatchingServices(MACH_PORT_NULL, matching, &raw mut iterator)
    };
    if found != KERN_SUCCESS || iterator == MACH_PORT_NULL {
        return None;
    }
    let iterator = RegistryObject(iterator);
    std::iter::from_fn(|| {
        // SAFETY: `iterator` lives; the object it gives is handed over.
        let card = unsafe { IOIteratorNext(iterator.0) };
        (card != MACH_PORT_NULL).then(|| RegistryObject(card))
    })
    .filter_map(|card| device_utilization(&card))
    .reduce(f64::max)
}

fn device_utilization(card: &RegistryObject) -> Option<f64> {
    let key = CFString::from_static_str("PerformanceStatistics");
    // SAFETY: `card` and `key` live during the call; no allocator is the
    // default one. The answer is null or an object handed over, released
    // when dropped.
    let statistics: CFRetained<CFType> = unsafe {
        let key: *const CFString = &raw const *key;
        let read = IORegistryEntryCreateCFProperty(card.0, key.cast(), std::ptr::null(), 0);
        CFRetained::from_raw(NonNull::new(read.cast())?)
    };
    let statistics = statistics.downcast::<CFDictionary>().ok()?;
    let key = CFString::from_static_str("Device Utilization %");
    let key: *const CFString = &raw const *key;
    // SAFETY: a property list's dictionary: its keys and values are Core
    // Foundation objects. The value is null or one the dictionary keeps
    // while it lives, which outlives the reference.
    let value = unsafe { statistics.value(key.cast()).cast::<CFType>().as_ref()? };
    value.downcast_ref::<CFNumber>()?.as_f64()
}

/// `hw.memsize`: installed physical memory, in bytes.
pub(super) fn installed_memory_bytes() -> Option<u64> {
    let mut value = 0_u64;
    // SAFETY: `value` is a local `u64` and the size passed is its size.
    let read = unsafe { sysctl(c"hw.memsize", (&raw mut value).cast(), size_of::<u64>()) };
    read.then_some(value)
}

/// `hw.logicalcpu`: logical processors available in the current power
/// management mode.
pub(super) fn logical_processors() -> Option<u32> {
    let mut value = 0_i32;
    // SAFETY: `value` is a local `i32` and the size passed is its size.
    let read = unsafe { sysctl(c"hw.logicalcpu", (&raw mut value).cast(), size_of::<i32>()) };
    if !read {
        return None;
    }
    u32::try_from(value).ok().filter(|&count| count > 0)
}

/// Read the sysctl `name` into the `size` bytes at `out`. `true` when it
/// succeeded and filled exactly `size` bytes.
///
/// # Safety
///
/// `out` must be valid for writes of `size` bytes, and any bit pattern of
/// that many bytes must be a valid value of the pointee.
unsafe fn sysctl(name: &CStr, out: *mut libc::c_void, size: usize) -> bool {
    let mut length = size;
    // SAFETY: `name` is NUL-terminated; the caller guarantees `out` takes
    // `size` bytes, and the kernel writes at most `length` (= `size`)
    // bytes; no new value is set.
    let result =
        unsafe { libc::sysctlbyname(name.as_ptr(), out, &raw mut length, std::ptr::null_mut(), 0) };
    result == 0 && length == size
}

/// The VM page size the kernel reports statistics in, in bytes.
pub(super) fn page_size() -> Option<u64> {
    // SAFETY: no pointers; `_SC_PAGESIZE` is a documented name.
    let size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    u64::try_from(size).ok().filter(|&size| size > 0)
}
