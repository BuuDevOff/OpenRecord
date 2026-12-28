//! Process taps: what an output device or some processes play, read
//! through a private device made for it (macOS 14.4).
//!
//! The two functions and the class are looked up at run time, so the
//! application starts on a macOS without them.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::CStr;
use std::ptr::NonNull;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, NSObject};
use objc2::{msg_send, sel};
use objc2_core_audio::{
    kAudioAggregateDeviceIsPrivateKey, kAudioAggregateDeviceIsStackedKey,
    kAudioAggregateDeviceNameKey, kAudioAggregateDeviceTapAutoStartKey,
    kAudioAggregateDeviceTapListKey, kAudioAggregateDeviceUIDKey, kAudioSubTapDriftCompensationKey,
    kAudioSubTapUIDKey, kAudioTapPropertyDescription, AudioHardwareCreateAggregateDevice,
    AudioHardwareDestroyAggregateDevice, AudioObjectID,
};
use objc2_core_foundation::{CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_foundation::{NSArray, NSNumber, NSString, NSUUID};
use openrecord_application::ports::audio::{AudioDeviceError, AudioFlow};

use super::enumerate::{channels, uid};
use super::permission::answers;
use super::property::{checked, global, set, Status};
use super::BACKEND_ID;
use crate::mac_audio::{parse_version, tap_gate};

/// Start of the identifiers of the devices made here.
pub const AGGREGATE_PREFIX: &str = "fr.buudevoff.openrecord.tap.";

/// How long the device of a tap may take to have its channels.
const READY_WITHIN: Duration = Duration::from_secs(2);

type CreateTap = unsafe extern "C-unwind" fn(*const AnyObject, *mut AudioObjectID) -> i32;
type DestroyTap = unsafe extern "C-unwind" fn(AudioObjectID) -> i32;

/// What the system has for taps.
#[derive(Debug, Clone, Copy)]
struct Functions {
    create: CreateTap,
    destroy: DestroyTap,
    class: &'static AnyClass,
}

fn symbol(name: &CStr) -> Option<NonNull<libc::c_void>> {
    // SAFETY: a NUL-terminated name, searched in what is loaded.
    NonNull::new(unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) })
}

fn functions() -> Option<Functions> {
    static FOUND: OnceLock<Option<Functions>> = OnceLock::new();
    *FOUND.get_or_init(|| {
        let class = AnyClass::get(c"CATapDescription")?;
        let create = symbol(c"AudioHardwareCreateProcessTap")?;
        let destroy = symbol(c"AudioHardwareDestroyProcessTap")?;
        let methods = [
            sel!(initStereoMixdownOfProcesses:),
            sel!(initExcludingProcesses:andDeviceUID:withStream:),
            sel!(setPrivate:),
            sel!(setName:),
            sel!(setUUID:),
        ];
        if !methods.into_iter().all(|method| answers(class, method)) {
            return None;
        }
        // SAFETY: the signatures of `AudioHardwareTapping.h` for these two
        // names.
        Some(unsafe {
            Functions {
                create: std::mem::transmute::<*mut libc::c_void, CreateTap>(create.as_ptr()),
                destroy: std::mem::transmute::<*mut libc::c_void, DestroyTap>(destroy.as_ptr()),
                class,
            }
        })
    })
}

fn system_version() -> Option<(u32, u32)> {
    let mut version = [0_u8; 32];
    let mut length = version.len();
    // SAFETY: writes at most `length` bytes of the string it names.
    let status = unsafe {
        libc::sysctlbyname(
            c"kern.osproductversion".as_ptr(),
            version.as_mut_ptr().cast(),
            &raw mut length,
            std::ptr::null_mut(),
            0,
        )
    };
    let version = CStr::from_bytes_until_nul(&version).ok()?;
    (status == 0)
        .then(|| parse_version(version.to_str().ok()?))
        .flatten()
}

/// Whether this macOS has taps that may be used.
pub fn available() -> Result<(), AudioDeviceError> {
    tap_gate(system_version(), functions().is_some())
}

/// A tap and the private device it is read through. Both go away on drop,
/// and with the process.
#[derive(Debug)]
pub struct Tap {
    functions: Functions,
    object: AudioObjectID,
    /// 0 until made.
    device: AudioObjectID,
    uuid: Retained<NSUUID>,
}

// SAFETY: identifiers, function pointers, a class and an NSUUID, which is
// immutable and may be used from any thread.
unsafe impl Send for Tap {}

fn failed(message: &str) -> AudioDeviceError {
    AudioDeviceError::Backend {
        backend: BACKEND_ID,
        message: message.into(),
    }
}

fn numbers(objects: &[AudioObjectID]) -> Retained<NSArray<NSNumber>> {
    let numbers: Vec<_> = objects.iter().map(|id| NSNumber::new_u32(*id)).collect();
    NSArray::from_retained_slice(&numbers)
}

/// A description of what to tap, private to this application: heard by the
/// user as before, seen by no other application.
fn describe(
    functions: Functions,
    uuid: &NSUUID,
    fill: impl FnOnce(Allocated<NSObject>) -> Option<Retained<NSObject>>,
) -> Result<Retained<NSObject>, AudioDeviceError> {
    // SAFETY: `+alloc` of a class of NSObject; `fill` initialises it.
    let allocated: Allocated<NSObject> = unsafe { msg_send![functions.class, alloc] };
    let description = fill(allocated).ok_or_else(|| failed("describe what to record"))?;
    let name = NSString::from_str("Open Record");
    // SAFETY: setters `functions` checked are there, with the argument
    // types of `CATapDescription.h`.
    unsafe {
        let () = msg_send![&description, setName: &*name];
        let () = msg_send![&description, setUUID: uuid];
        let () = msg_send![&description, setPrivate: true];
    }
    Ok(description)
}

fn mixdown(
    functions: Functions,
    uuid: &NSUUID,
    objects: &[AudioObjectID],
) -> Result<Retained<NSObject>, AudioDeviceError> {
    describe(functions, uuid, |allocated| {
        // SAFETY: an initialiser taking an array of process objects.
        unsafe { msg_send![allocated, initStereoMixdownOfProcesses: &*numbers(objects)] }
    })
}

impl Tap {
    /// What everything plays on the first stream of the output `device`,
    /// with that stream's channels.
    pub fn of_output(device: AudioObjectID) -> Result<Self, AudioDeviceError> {
        let output = uid(device).map_err(|status| status.during("read the output's identifier"))?;
        Self::new(|functions, uuid| {
            describe(functions, uuid, |allocated| {
                let output = NSString::from_str(&output);
                // SAFETY: an initialiser taking an array of process
                // objects, a device identifier and a stream's index.
                unsafe {
                    msg_send![
                        allocated,
                        initExcludingProcesses: &*numbers(&[]),
                        andDeviceUID: &*output,
                        withStream: 0_isize
                    ]
                }
            })
        })
    }

    /// What some processes play, on any output, mixed down to stereo.
    pub fn of_processes(objects: &[AudioObjectID]) -> Result<Self, AudioDeviceError> {
        Self::new(|functions, uuid| mixdown(functions, uuid, objects))
    }

    fn new(
        description: impl FnOnce(Functions, &NSUUID) -> Result<Retained<NSObject>, AudioDeviceError>,
    ) -> Result<Self, AudioDeviceError> {
        available()?;
        let functions = functions().ok_or(AudioDeviceError::NotFound)?;
        let uuid = NSUUID::new();
        let description = description(functions, &uuid)?;
        let mut tap = 0;
        // SAFETY: a description and a place for the identifier.
        checked(unsafe { (functions.create)(Retained::as_ptr(&description).cast(), &raw mut tap) })
            .map_err(|status| status.during("listen to what is played"))?;
        // Owned from here: dropped, and the tap with it, on any error.
        let mut made = Self {
            functions,
            object: tap,
            device: 0,
            uuid,
        };
        made.device = aggregate(&made.uuid.UUIDString().to_string())
            .map_err(|status| status.during("make the device that reads what is played"))?;
        made.wait_ready()?;
        Ok(made)
    }

    /// The device to read.
    pub const fn device(&self) -> AudioObjectID {
        self.device
    }

    /// The device gets its channels a moment after it is made.
    fn wait_ready(&self) -> Result<(), AudioDeviceError> {
        let deadline = Instant::now() + READY_WITHIN;
        while channels(self.device, AudioFlow::Capture).unwrap_or(0) == 0 {
            if Instant::now() >= deadline {
                return Err(failed(
                    "the device that reads what is played has no channel",
                ));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }

    /// What changes the processes of this tap, from any thread.
    pub fn retarget(&self) -> Retarget {
        Retarget {
            functions: self.functions,
            tap: self.object,
            uuid: self.uuid.UUIDString().to_string(),
        }
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        // SAFETY: what `new` made, destroyed once, the device first.
        unsafe {
            if self.device != 0 {
                AudioHardwareDestroyAggregateDevice(self.device);
            }
            (self.functions.destroy)(self.object);
        }
    }
}

/// Changes the processes a [`Tap`] listens to while it runs.
#[derive(Debug, Clone)]
pub struct Retarget {
    functions: Functions,
    tap: AudioObjectID,
    uuid: String,
}

impl Retarget {
    /// Listen to `objects` from now on.
    pub fn to(&self, objects: &[AudioObjectID]) -> Result<(), AudioDeviceError> {
        let uuid = NSUUID::from_string(&NSString::from_str(&self.uuid))
            .ok_or_else(|| failed("name the tap"))?;
        let description = mixdown(self.functions, &uuid, objects)?;
        set(
            self.tap,
            global(kAudioTapPropertyDescription),
            Retained::as_ptr(&description)
                .cast_mut()
                .cast::<AnyObject>(),
        )
        .map_err(|status| status.during("follow the application's processes"))
    }
}

type Entry<'a> = (&'a CStr, &'a CFType);

/// A dictionary with the constant names of `AudioHardware.h` as keys.
fn dictionary(entries: &[Entry<'_>]) -> CFRetained<CFDictionary<CFString, CFType>> {
    let keys: Vec<_> = entries
        .iter()
        .map(|(key, _)| CFString::from_str(&key.to_string_lossy()))
        .collect();
    let keys: Vec<&CFString> = keys.iter().map(|key| &**key).collect();
    let values: Vec<&CFType> = entries.iter().map(|(_, value)| *value).collect();
    CFDictionary::from_slices(&keys, &values)
}

/// Make the private device that reads the tap `uuid`. It has no other
/// device in it, so nothing else is opened, a microphone above all.
fn aggregate(uuid: &str) -> Result<AudioObjectID, Status> {
    let (yes, no) = (CFNumber::new_i32(1), CFNumber::new_i32(0));
    let tap = dictionary(&[
        (kAudioSubTapUIDKey, CFString::from_str(uuid).as_ref()),
        (kAudioSubTapDriftCompensationKey, yes.as_ref()),
    ]);
    let taps = CFArray::from_objects(&[&*tap]);
    let name = CFString::from_str("Open Record");
    let identifier = CFString::from_str(&format!("{AGGREGATE_PREFIX}{uuid}"));
    let description = dictionary(&[
        (kAudioAggregateDeviceNameKey, name.as_ref()),
        (kAudioAggregateDeviceUIDKey, identifier.as_ref()),
        (kAudioAggregateDeviceIsPrivateKey, yes.as_ref()),
        (kAudioAggregateDeviceIsStackedKey, no.as_ref()),
        // Do not wait for the tapped processes to play before running.
        (kAudioAggregateDeviceTapAutoStartKey, no.as_ref()),
        (kAudioAggregateDeviceTapListKey, taps.as_ref()),
    ]);
    let mut device = 0;
    // SAFETY: a dictionary of the keys and types of `AudioHardware.h`, and
    // a place for the identifier.
    checked(unsafe {
        AudioHardwareCreateAggregateDevice(description.as_opaque(), NonNull::from(&mut device))
    })?;
    Ok(device)
}

#[cfg(test)]
mod tests {
    use objc2::runtime::Sel;

    use super::*;

    #[test]
    fn the_version_is_read_and_the_gate_answers() {
        let version = system_version().unwrap();
        assert!(version >= (11, 0), "{version:?}");
        println!(
            "macOS {version:?}, functions {}, {:?}",
            functions().is_some(),
            available()
        );
        if version >= (14, 4) {
            assert_eq!(available(), Ok(()));
        }
    }

    #[test]
    fn a_missing_selector_is_seen() {
        let method: Sel = sel!(aMethodNobodyHas:);
        if let Some(functions) = functions() {
            assert!(!answers(functions.class, method));
        }
    }
}
