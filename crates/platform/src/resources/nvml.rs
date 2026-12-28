//! NVIDIA's management library, which its Linux driver installs and which
//! tells what its cards do; the kernel does not (ADR-0398). It is loaded
//! when it is there, never linked. This module may use `unsafe`; each block
//! states why it is sound.
//!
//! Source: <https://docs.nvidia.com/deploy/nvml-api/>.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::{c_int, c_uint, c_ulonglong, c_void};
use std::fmt;

use libloading::Library;

use super::cpu::clamp_percent;
use super::engines::ProcessEngines;
use super::linux_gpu::{both, GpuReading};

/// `nvmlDevice_t`.
type Device = *mut c_void;
/// `nvmlReturn_t`.
type Return = c_int;

const SUCCESS: Return = 0;
/// `NVML_ERROR_NOT_FOUND`: no program used the card meanwhile.
const NOT_FOUND: Return = 6;
/// `NVML_ERROR_INSUFFICIENT_SIZE`.
const TOO_SMALL: Return = 7;
/// `NVML_VALUE_NOT_AVAILABLE`.
const NOT_AVAILABLE: c_ulonglong = c_ulonglong::MAX;

/// `nvmlUtilization_t`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Utilization {
    gpu: c_uint,
    memory: c_uint,
}

/// `nvmlProcessUtilizationSample_t`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ProcessSample {
    pid: c_uint,
    time_stamp: c_ulonglong,
    sm: c_uint,
    memory: c_uint,
    encoder: c_uint,
    decoder: c_uint,
}

/// `nvmlProcessInfo_t`, as the `_v3` functions have it.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ProcessInfo {
    pid: c_uint,
    used_gpu_memory: c_ulonglong,
    gpu_instance_id: c_uint,
    compute_instance_id: c_uint,
}

type Processes = unsafe extern "C" fn(Device, *mut c_uint, *mut ProcessInfo) -> Return;
type Samples = unsafe extern "C" fn(Device, *mut ProcessSample, *mut c_uint, c_ulonglong) -> Return;

/// The library, open, and the cards it knows.
pub(super) struct Nvml {
    /// Each card, and the time of the newest sample read of it.
    cards: Vec<(Device, c_ulonglong)>,
    utilization: unsafe extern "C" fn(Device, *mut Utilization) -> Return,
    encoder: unsafe extern "C" fn(Device, *mut c_uint, *mut c_uint) -> Return,
    samples: Samples,
    drawing: Processes,
    computing: Processes,
    shutdown: unsafe extern "C" fn() -> Return,
    /// Last: the functions above are its own.
    _library: Library,
}

// SAFETY: NVIDIA states that the library may be called from any thread, and
// a device is a name it gives, not memory of this program. The value is used
// by one thread at a time, through `&mut`.
unsafe impl Send for Nvml {}

impl fmt::Debug for Nvml {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Nvml")
            .field("cards", &self.cards.len())
            .finish_non_exhaustive()
    }
}

impl Drop for Nvml {
    fn drop(&mut self) {
        // SAFETY: matches the start in `open`; the library is still loaded.
        unsafe { (self.shutdown)() };
    }
}

impl Nvml {
    /// `None` when the library is missing, too old, or finds no card.
    pub(super) fn open() -> Option<Self> {
        // SAFETY: the driver's own library, by the name it is installed
        // under; its start code only sets itself up.
        let library = unsafe { Library::new("libnvidia-ml.so.1") }.ok()?;
        macro_rules! function {
            ($name:literal) => {
                // SAFETY: the type is the one `nvml.h` declares for this
                // name, given by the place it is stored in; the library
                // stays loaded as long as the value that holds it.
                *unsafe { library.get($name) }.ok()?
            };
        }
        let init: unsafe extern "C" fn() -> Return = function!(b"nvmlInit_v2\0");
        let count: unsafe extern "C" fn(*mut c_uint) -> Return =
            function!(b"nvmlDeviceGetCount_v2\0");
        let handle: unsafe extern "C" fn(c_uint, *mut Device) -> Return =
            function!(b"nvmlDeviceGetHandleByIndex_v2\0");
        let mut nvml = Self {
            cards: Vec::new(),
            utilization: function!(b"nvmlDeviceGetUtilizationRates\0"),
            encoder: function!(b"nvmlDeviceGetEncoderUtilization\0"),
            samples: function!(b"nvmlDeviceGetProcessUtilization\0"),
            drawing: function!(b"nvmlDeviceGetGraphicsRunningProcesses_v3\0"),
            computing: function!(b"nvmlDeviceGetComputeRunningProcesses_v3\0"),
            shutdown: function!(b"nvmlShutdown\0"),
            _library: library,
        };
        // SAFETY: takes nothing. Dropping `nvml` after a start that failed
        // calls the shutdown, which then only answers an error.
        if unsafe { init() } != SUCCESS {
            return None;
        }
        let mut cards = 0;
        // SAFETY: writes one number into a live local.
        if unsafe { count(&raw mut cards) } != SUCCESS {
            return None;
        }
        for index in 0..cards {
            let mut card: Device = std::ptr::null_mut();
            // SAFETY: writes one device into a live local.
            if unsafe { handle(index, &raw mut card) } == SUCCESS {
                nvml.cards.push((card, 0));
            }
        }
        (!nvml.cards.is_empty()).then_some(nvml)
    }

    /// What the cards do for every program, and for `pid`.
    pub(super) fn read(&mut self, pid: u32) -> GpuReading {
        let mut all = GpuReading::default();
        for index in 0..self.cards.len() {
            let (card, since) = self.cards[index];
            let engines = self.engines(card, since, pid);
            if let Some((_, newest)) = engines {
                self.cards[index].1 = newest;
            }
            let engines = engines.map(|(engines, _)| engines);
            let encodes = engines.is_some_and(|engines| engines.video_encode > 0.0);
            all = GpuReading {
                engines: both(all.engines, engines, ProcessEngines::with),
                system: both(all.system, self.busy(card), f32::max),
                memory: both(all.memory, self.memory(card, pid), u64::saturating_add),
                encode: both(
                    all.encode,
                    encodes.then(|| self.encoder_busy(card)).flatten(),
                    f32::max,
                ),
            };
        }
        all
    }

    /// The busiest of the card's engines, as Windows' own figure is.
    fn busy(&self, card: Device) -> Option<f32> {
        let mut used = Utilization::default();
        // SAFETY: `card` comes from this library, still started; the answer
        // goes into a live local of its type.
        let read = unsafe { (self.utilization)(card, &raw mut used) };
        let drawing = (read == SUCCESS).then(|| percent(used.gpu)).flatten();
        both(drawing, self.encoder_busy(card), f32::max)
    }

    fn encoder_busy(&self, card: Device) -> Option<f32> {
        let (mut used, mut period) = (0, 0);
        // SAFETY: as above, two live locals.
        let read = unsafe { (self.encoder)(card, &raw mut used, &raw mut period) };
        (read == SUCCESS).then(|| percent(used)).flatten()
    }

    /// The engines `pid` used since the sample at `since`, and the time of
    /// the newest one. `None` when the driver does not tell.
    fn engines(
        &self,
        card: Device,
        since: c_ulonglong,
        pid: u32,
    ) -> Option<(ProcessEngines, c_ulonglong)> {
        let mut count: c_uint = 0;
        // SAFETY: a null buffer asks for the number of samples, written
        // into a live local.
        let asked = unsafe { (self.samples)(card, std::ptr::null_mut(), &raw mut count, since) };
        if asked == NOT_FOUND || (asked == SUCCESS && count == 0) {
            return Some((ProcessEngines::default(), since));
        }
        if asked != TOO_SMALL && asked != SUCCESS {
            return None;
        }
        // Some more, for programs that start meanwhile.
        count = count.saturating_add(16);
        let mut samples = vec![ProcessSample::default(); count as usize];
        // SAFETY: the buffer holds the `count` samples the call is told it
        // may write.
        let read = unsafe { (self.samples)(card, samples.as_mut_ptr(), &raw mut count, since) };
        if read == NOT_FOUND {
            return Some((ProcessEngines::default(), since));
        }
        if read != SUCCESS {
            return None;
        }
        samples.truncate(count as usize);
        let mut newest = since;
        let mut used = ProcessEngines::default();
        for sample in samples {
            newest = newest.max(sample.time_stamp);
            if sample.pid == pid && sample.time_stamp > since {
                used = used.with(ProcessEngines {
                    three_d: percent(sample.sm)?,
                    copy: 0.0,
                    video_encode: percent(sample.encoder)?,
                    video_decode: percent(sample.decoder)?,
                    other: 0.0,
                });
            }
        }
        Some((used, newest))
    }

    /// The memory of the card `pid` holds. A program that draws and computes
    /// is in both lists with the same figure.
    fn memory(&self, card: Device, pid: u32) -> Option<u64> {
        [self.drawing, self.computing]
            .into_iter()
            .filter_map(|list| {
                let mut count: c_uint = 0;
                // SAFETY: a null buffer of no size asks for the number.
                let asked = unsafe { list(card, &raw mut count, std::ptr::null_mut()) };
                if asked != TOO_SMALL {
                    return None;
                }
                count = count.saturating_add(16);
                let mut processes = vec![ProcessInfo::default(); count as usize];
                // SAFETY: the buffer holds the `count` records the call is
                // told it may write.
                let read = unsafe { list(card, &raw mut count, processes.as_mut_ptr()) };
                if read != SUCCESS {
                    return None;
                }
                processes.truncate(count as usize);
                processes
                    .iter()
                    .find(|process| process.pid == pid)
                    .map(|process| process.used_gpu_memory)
                    .filter(|bytes| *bytes != NOT_AVAILABLE)
            })
            .max()
    }
}

fn percent(value: c_uint) -> Option<f32> {
    clamp_percent(f64::from(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "needs an NVIDIA card and its driver"]
    fn an_nvidia_card_tells_its_load_live() {
        let mut nvml = Nvml::open().expect("the driver's library");
        for _ in 0..3 {
            let read = nvml.read(std::process::id());
            println!("{nvml:?} {read:?}");
            assert!(read
                .system
                .is_some_and(|busy| (0.0..=100.0).contains(&busy)));
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
    }
}
