//! Reading, writing and watching the properties of Core Audio objects
//! (macOS).

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::{Arc, Mutex, PoisonError};

use objc2_core_audio::{
    kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal,
    kAudioObjectPropertyScopeInput, kAudioObjectPropertyScopeOutput,
    AudioObjectAddPropertyListener, AudioObjectGetPropertyData, AudioObjectGetPropertyDataSize,
    AudioObjectID, AudioObjectPropertyAddress, AudioObjectPropertySelector,
    AudioObjectRemovePropertyListener, AudioObjectSetPropertyData,
};
use objc2_core_audio_types::AudioStreamBasicDescription;
use objc2_core_foundation::{CFRetained, CFString};
use openrecord_application::ports::audio::{AudioDeviceError, AudioFlow};

use super::BACKEND_ID;

/// `kAudioObjectSystemObject`.
pub const SYSTEM: AudioObjectID = 1;

/// A status of Core Audio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status(pub i32);

impl std::fmt::Display for Status {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let code = self.0.to_be_bytes();
        if code
            .iter()
            .all(|byte| byte.is_ascii_graphic() || *byte == b' ')
        {
            write!(f, "Core Audio status '{}'", String::from_utf8_lossy(&code))
        } else {
            write!(f, "Core Audio status {}", self.0)
        }
    }
}

/// `kAudioHardwareBadObjectError` and `kAudioHardwareBadDeviceError`: the
/// device went away.
const BAD_OBJECT: i32 = i32::from_be_bytes(*b"!obj");
const BAD_DEVICE: i32 = i32::from_be_bytes(*b"!dev");

impl Status {
    /// The status as an error of the port, saying what was being done.
    pub fn during(self, what: &str) -> AudioDeviceError {
        if matches!(self.0, BAD_OBJECT | BAD_DEVICE) {
            AudioDeviceError::DeviceLost
        } else {
            AudioDeviceError::Backend {
                backend: BACKEND_ID,
                message: format!("{what}: {self}"),
            }
        }
    }
}

/// `Ok` for the status 0.
pub const fn checked(status: i32) -> Result<(), Status> {
    if status == 0 {
        Ok(())
    } else {
        Err(Status(status))
    }
}

/// `selector` of the object as a whole.
pub const fn global(selector: AudioObjectPropertySelector) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    }
}

/// `selector` of one direction of a device.
pub const fn scoped(
    selector: AudioObjectPropertySelector,
    flow: AudioFlow,
) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: match flow {
            AudioFlow::Render => kAudioObjectPropertyScopeOutput,
            AudioFlow::Capture => kAudioObjectPropertyScopeInput,
        },
        mElement: kAudioObjectPropertyElementMain,
    }
}

/// A value made of numbers: any bytes are one.
///
/// # Safety
///
/// Implemented for types of integers, floats and nullable pointers.
pub unsafe trait Plain: Copy {}

// SAFETY: a number.
unsafe impl Plain for u32 {}
// SAFETY: a number.
unsafe impl Plain for i32 {}
// SAFETY: a number.
unsafe impl Plain for u64 {}
// SAFETY: a number.
unsafe impl Plain for f64 {}
// SAFETY: numbers.
unsafe impl Plain for AudioStreamBasicDescription {}
// SAFETY: numbers.
unsafe impl Plain for [f64; 2] {}
// SAFETY: a nullable pointer, not followed here.
unsafe impl Plain for *const CFString {}
// SAFETY: a nullable pointer, not followed here.
unsafe impl Plain for *mut objc2::runtime::AnyObject {}

/// The values of a property that is a list.
pub fn list<T: Plain>(
    object: AudioObjectID,
    mut address: AudioObjectPropertyAddress,
) -> Result<Vec<T>, Status> {
    let mut size = 0_u32;
    // SAFETY: a live address and a place for the size, no qualifier.
    checked(unsafe {
        AudioObjectGetPropertyDataSize(
            object,
            NonNull::from(&mut address),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
        )
    })?;
    let count = size as usize / size_of::<T>();
    if count == 0 {
        return Ok(Vec::new());
    }
    let mut values: Vec<T> = Vec::with_capacity(count);
    let mut read = u32::try_from(count * size_of::<T>()).unwrap_or(0);
    // SAFETY: room for `read` bytes; the call says how many it wrote, and
    // any bytes are a `T`.
    unsafe {
        checked(AudioObjectGetPropertyData(
            object,
            NonNull::from(&mut address),
            0,
            std::ptr::null(),
            NonNull::from(&mut read),
            NonNull::new_unchecked(values.as_mut_ptr()).cast(),
        ))?;
        values.set_len((read as usize / size_of::<T>()).min(count));
    }
    Ok(values)
}

/// The value of a property.
pub fn get<T: Plain>(
    object: AudioObjectID,
    mut address: AudioObjectPropertyAddress,
) -> Result<T, Status> {
    let mut value = std::mem::MaybeUninit::<T>::zeroed();
    let mut size = u32::try_from(size_of::<T>()).unwrap_or(0);
    // SAFETY: room for one `T`, zeroed first, and any bytes are a `T`.
    unsafe {
        checked(AudioObjectGetPropertyData(
            object,
            NonNull::from(&mut address),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut value).cast(),
        ))?;
        Ok(value.assume_init())
    }
}

/// Write a property.
pub fn set<T: Plain>(
    object: AudioObjectID,
    mut address: AudioObjectPropertyAddress,
    mut value: T,
) -> Result<(), Status> {
    let size = u32::try_from(size_of::<T>()).unwrap_or(0);
    // SAFETY: one live `T`, copied by the call.
    checked(unsafe {
        AudioObjectSetPropertyData(
            object,
            NonNull::from(&mut address),
            0,
            std::ptr::null(),
            size,
            NonNull::from(&mut value).cast(),
        )
    })
}

/// A property that is a string.
pub fn string(
    object: AudioObjectID,
    address: AudioObjectPropertyAddress,
) -> Result<CFRetained<CFString>, Status> {
    let raw: *const CFString = get(object, address)?;
    NonNull::new(raw.cast_mut())
        // SAFETY: Core Audio gives a string the caller releases.
        .map(|raw| unsafe { CFRetained::from_raw(raw) })
        .ok_or(Status(0))
}

type Watcher = Arc<dyn Fn() + Send + Sync>;

/// The watchers alive, by the number their callbacks carry. A callback on
/// its way when its watcher is dropped finds nothing here, so none ever
/// follows a pointer to one that is gone.
static WATCHERS: Mutex<(usize, BTreeMap<usize, Watcher>)> = Mutex::new((1, BTreeMap::new()));

/// Calls a function on a thread of Core Audio each time a property
/// changes, until dropped.
pub struct Watch {
    object: AudioObjectID,
    address: AudioObjectPropertyAddress,
    number: usize,
}

impl std::fmt::Debug for Watch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Watch").finish_non_exhaustive()
    }
}

/// # Safety
///
/// Called by Core Audio with the number a [`Watch`] registered.
unsafe extern "C-unwind" fn changed(
    _object: AudioObjectID,
    _count: u32,
    _addresses: NonNull<AudioObjectPropertyAddress>,
    number: *mut c_void,
) -> i32 {
    let watcher = WATCHERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .1
        .get(&number.addr())
        .cloned();
    if let Some(watcher) = watcher {
        watcher();
    }
    0
}

impl Watch {
    /// Watch the property `address` of `object`.
    pub fn new(
        object: AudioObjectID,
        mut address: AudioObjectPropertyAddress,
        watcher: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, Status> {
        let number = {
            let mut watchers = WATCHERS.lock().unwrap_or_else(PoisonError::into_inner);
            let number = watchers.0;
            watchers.0 += 1;
            watchers.1.insert(number, Arc::new(watcher));
            number
        };
        let watch = Self {
            object,
            address,
            number,
        };
        // SAFETY: a live address, a callback of the right type and a
        // number carried as a pointer, never followed.
        checked(unsafe {
            AudioObjectAddPropertyListener(
                object,
                NonNull::from(&mut address),
                Some(changed),
                std::ptr::without_provenance_mut(number),
            )
        })?;
        Ok(watch)
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        // SAFETY: what `new` registered; an object that went away just
        // refuses.
        unsafe {
            AudioObjectRemovePropertyListener(
                self.object,
                NonNull::from(&mut self.address),
                Some(changed),
                std::ptr::without_provenance_mut(self.number),
            );
        }
        let removed = WATCHERS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .1
            .remove(&self.number);
        // Dropped outside the lock: it may own watches of its own.
        drop(removed);
    }
}
