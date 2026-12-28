//! The macOS calls that say how the computer is set up. This module may use
//! `unsafe`; each block states why it is sound (ADR-0398).
//!
//! Sources:
//! <https://developer.apple.com/documentation/coregraphics/cggetactivedisplaylist(_:_:_:)>,
//! <https://developer.apple.com/documentation/coregraphics/cgdisplaymode/refreshrate>,
//! <https://developer.apple.com/documentation/iokit/1523839-iopscopypowersourcesinfo>.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::c_void;
use std::ptr::NonNull;

use objc2_core_foundation::{CFRetained, CFString, CFType};
use objc2_core_graphics::{
    CGDisplayCopyDisplayMode, CGDisplayMode, CGError, CGGetActiveDisplayList,
};

/// More displays than any Mac drives.
const MOST_DISPLAYS: u32 = 32;

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOPSCopyPowerSourcesInfo() -> *mut c_void;
    fn IOPSGetProvidingPowerSourceType(snapshot: *const c_void) -> *const c_void;
}

/// Read it now. macOS does not tell a program whether its session is
/// shown through Screen Sharing.
pub(super) fn read() -> super::Computer {
    let displays = active_displays();
    super::Computer {
        cores: physical_cores(),
        on_mains: on_mains(),
        remote: None,
        displays: u32::try_from(displays.len())
            .ok()
            .filter(|count| *count > 0),
        refresh_hz: displays
            .iter()
            .filter_map(|display| refresh(*display))
            .max(),
    }
}

fn physical_cores() -> Option<u32> {
    let mut count = 0_i32;
    let mut size = size_of::<i32>();
    // SAFETY: the name ends with a NUL; `count` takes the `size` bytes the
    // call may write; no new value is set.
    let read = unsafe {
        libc::sysctlbyname(
            c"hw.physicalcpu".as_ptr(),
            (&raw mut count).cast(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    (read == 0 && size == size_of::<i32>())
        .then(|| u32::try_from(count).ok())
        .flatten()
        .filter(|count| *count > 0)
}

/// `machdep.cpu.brand_string`: "Apple M1".
#[cfg(not(target_arch = "x86_64"))]
pub(crate) fn processor_name() -> Option<Vec<u8>> {
    let mut name = vec![0_u8; 128];
    let mut size = name.len();
    // SAFETY: the name ends with a NUL; the buffer takes the `size` bytes
    // the call may write; no new value is set.
    let read = unsafe {
        libc::sysctlbyname(
            c"machdep.cpu.brand_string".as_ptr(),
            name.as_mut_ptr().cast(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    name.truncate(size);
    (read == 0).then_some(name)
}

fn active_displays() -> Vec<u32> {
    let mut displays = [0_u32; MOST_DISPLAYS as usize];
    let mut count = 0_u32;
    // SAFETY: the array holds the number of displays the call is told it
    // may write, and `count` is a live local.
    let read =
        unsafe { CGGetActiveDisplayList(MOST_DISPLAYS, displays.as_mut_ptr(), &raw mut count) };
    if read != CGError::Success {
        return Vec::new();
    }
    displays[..count.min(MOST_DISPLAYS) as usize].to_vec()
}

/// The refresh rate of a display, to the nearest hertz. A built-in panel
/// may answer 0: unknown.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // between 1 and 1000
fn refresh(display: u32) -> Option<u32> {
    let mode = CGDisplayCopyDisplayMode(display)?;
    let hertz = CGDisplayMode::refresh_rate(Some(&mode)).round();
    (1.0..=1000.0).contains(&hertz).then_some(hertz as u32)
}

/// Whether the Mac draws its power from the mains. One without a battery
/// always does.
fn on_mains() -> Option<bool> {
    // SAFETY: no argument; the answer is null or an object this call hands
    // over, released when `snapshot` is dropped.
    let snapshot: CFRetained<CFType> =
        unsafe { CFRetained::from_raw(NonNull::new(IOPSCopyPowerSourcesInfo().cast())?) };
    // SAFETY: `snapshot` is what the call above made, alive here. The
    // answer is null or a string it lends as long as the snapshot lives,
    // which outlives the reference.
    let kind: &CFString = unsafe {
        let snapshot: *const CFType = &raw const *snapshot;
        IOPSGetProvidingPowerSourceType(snapshot.cast())
            .cast::<CFString>()
            .as_ref()?
    };
    match kind.to_string().as_str() {
        "AC Power" => Some(true),
        "Battery Power" | "UPS Power" => Some(false),
        _ => None,
    }
}
