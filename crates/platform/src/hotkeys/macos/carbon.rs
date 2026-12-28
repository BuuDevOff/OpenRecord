//! The calls of Carbon's `HIToolbox` the hotkeys need, each value giving
//! back what it took when dropped. All of it on the main thread.

use std::ffi::c_void;
use std::ptr::{self, NonNull};

use objc2::MainThreadMarker;
use objc2_core_foundation::{
    CFDictionary, CFNotificationCenter, CFNotificationName, CFNotificationSuspensionBehavior,
    CFString,
};

type OsStatus = i32;
type EventRef = *mut c_void;
type EventTargetRef = *mut c_void;
type EventHandlerRef = *mut c_void;
type EventHotKeyRef = *mut c_void;
type RawHandler = extern "C" fn(*mut c_void, EventRef, *mut c_void) -> OsStatus;

#[repr(C)]
struct EventTypeSpec {
    class: u32,
    kind: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct EventHotKeyId {
    signature: u32,
    id: u32,
}

const NO_ERROR: OsStatus = 0;
/// `eventNotHandledErr`: another handler may have it.
const NOT_HANDLED: OsStatus = -9874;
/// `eventHotKeyExistsErr`.
const EXISTS: OsStatus = -9878;
/// `kEventClassKeyboard`.
const CLASS_KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
/// `kEventHotKeyPressed`.
const HOT_KEY_PRESSED: u32 = 5;
/// `kEventParamDirectObject`.
const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");
/// `typeEventHotKeyID`.
const TYPE_HOT_KEY_ID: u32 = u32::from_be_bytes(*b"hkid");
/// `kEventHotKeyExclusive`.
const EXCLUSIVE: u32 = 1;
/// Tells Open Record's hot keys from those of libraries in its process.
const SIGNATURE: u32 = u32::from_be_bytes(*b"OpRc");

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn GetEventDispatcherTarget() -> EventTargetRef;
    fn InstallEventHandler(
        target: EventTargetRef,
        handler: RawHandler,
        count: usize,
        kinds: *const EventTypeSpec,
        data: *mut c_void,
        installed: *mut EventHandlerRef,
    ) -> OsStatus;
    fn RemoveEventHandler(handler: EventHandlerRef) -> OsStatus;
    fn GetEventParameter(
        event: EventRef,
        name: u32,
        wanted: u32,
        found: *mut u32,
        size: usize,
        needed: *mut usize,
        value: *mut c_void,
    ) -> OsStatus;
    fn RegisterEventHotKey(
        key: u32,
        modifiers: u32,
        id: EventHotKeyId,
        target: EventTargetRef,
        options: u32,
        registered: *mut EventHotKeyRef,
    ) -> OsStatus;
    fn UnregisterEventHotKey(hotkey: EventHotKeyRef) -> OsStatus;
}

/// A call with the number of the hotkey pressed and the caller's address.
pub(super) type Pressed = extern "C" fn(u32, *mut c_void);

/// What Carbon gives back to [`on_event`].
struct Told {
    pressed: Pressed,
    data: *mut c_void,
}

/// The handler of the hotkeys' presses.
pub(super) struct Handler {
    installed: EventHandlerRef,
    /// Read by Carbon until the handler is removed.
    told: *mut Told,
}

impl Handler {
    /// Call `pressed` with `data` for each press, until dropped. The error
    /// is macOS's code.
    pub(super) fn install(
        _main: MainThreadMarker,
        pressed: Pressed,
        data: *mut c_void,
    ) -> Result<Self, OsStatus> {
        let kind = EventTypeSpec {
            class: CLASS_KEYBOARD,
            kind: HOT_KEY_PRESSED,
        };
        let told = Box::into_raw(Box::new(Told { pressed, data }));
        let mut installed = ptr::null_mut();
        // SAFETY: on the main thread; one kind of event is given and read
        // during the call; `told` lives until the handler is removed;
        // `installed` is a valid place for the handler.
        let code = unsafe {
            InstallEventHandler(
                GetEventDispatcherTarget(),
                on_event,
                1,
                &raw const kind,
                told.cast(),
                &raw mut installed,
            )
        };
        if code == NO_ERROR {
            Ok(Self { installed, told })
        } else {
            // SAFETY: made above, and not kept by a call that failed.
            drop(unsafe { Box::from_raw(told) });
            Err(code)
        }
    }
}

impl Drop for Handler {
    fn drop(&mut self) {
        // SAFETY: installed by this value and removed once; Carbon calls no
        // more with `told`, which came from a box.
        unsafe {
            RemoveEventHandler(self.installed);
            drop(Box::from_raw(self.told));
        }
    }
}

extern "C" fn on_event(_next: *mut c_void, event: EventRef, told: *mut c_void) -> OsStatus {
    let mut id = EventHotKeyId::default();
    // SAFETY: `event` is Carbon's for the length of the call; `id` has the
    // type and the size asked for; what is not wanted is null.
    let code = unsafe {
        GetEventParameter(
            event,
            DIRECT_OBJECT,
            TYPE_HOT_KEY_ID,
            ptr::null_mut(),
            size_of::<EventHotKeyId>(),
            ptr::null_mut(),
            (&raw mut id).cast(),
        )
    };
    if code != NO_ERROR || id.signature != SIGNATURE {
        return NOT_HANDLED;
    }
    // SAFETY: the address given to `InstallEventHandler`, alive until the
    // handler is removed.
    let told = unsafe { &*told.cast::<Told>() };
    (told.pressed)(id.id, told.data);
    NO_ERROR
}

/// Why a hotkey was not registered.
pub(super) enum Refusal {
    /// Another program has it.
    Exists,
    /// macOS's code.
    Other(OsStatus),
}

/// A hotkey of this process, given back when dropped.
pub(super) struct HotKey(EventHotKeyRef);

impl HotKey {
    /// Register the key and Carbon's modifiers of `place` as number `id`.
    pub(super) fn register(
        _main: MainThreadMarker,
        id: u16,
        (key, modifiers): (u16, u32),
    ) -> Result<Self, Refusal> {
        let id = EventHotKeyId {
            signature: SIGNATURE,
            id: u32::from(id),
        };
        let mut registered = ptr::null_mut();
        // SAFETY: on the main thread, plain values, and a valid place for
        // the hotkey.
        let code = unsafe {
            RegisterEventHotKey(
                u32::from(key),
                modifiers,
                id,
                GetEventDispatcherTarget(),
                EXCLUSIVE,
                &raw mut registered,
            )
        };
        match code {
            NO_ERROR => Ok(Self(registered)),
            EXISTS => Err(Refusal::Exists),
            code => Err(Refusal::Other(code)),
        }
    }
}

impl Drop for HotKey {
    fn drop(&mut self) {
        // SAFETY: registered by this value, given back once.
        unsafe { UnregisterEventHotKey(self.0) };
    }
}

/// A call with the caller's address.
pub(super) type Changed = extern "C" fn(*mut c_void);

/// Hears of each new keyboard layout.
pub(super) struct LayoutWatch {
    /// The observer: the address of a call, unique to this value.
    told: *mut (Changed, *mut c_void),
}

/// `kTISNotifySelectedKeyboardInputSourceChanged`.
const LAYOUT_CHANGED: &str = "com.apple.Carbon.TISNotifySelectedKeyboardInputSourceChanged";

impl LayoutWatch {
    /// Call `changed` with `data` on the main thread for each new layout,
    /// until dropped.
    pub(super) fn start(_main: MainThreadMarker, changed: Changed, data: *mut c_void) -> Self {
        let told = Box::into_raw(Box::new((changed, data)));
        if let Some(center) = CFNotificationCenter::distributed_center() {
            let name = CFString::from_static_str(LAYOUT_CHANGED);
            // SAFETY: `told` lives until the observer is removed, and the
            // callback reads it as what it is. The center calls on the run
            // loop of the thread that adds the first observer, the main one.
            unsafe {
                center.add_observer(
                    told.cast(),
                    Some(on_change),
                    Some(&name),
                    ptr::null(),
                    CFNotificationSuspensionBehavior::DeliverImmediately,
                );
            }
        }
        Self { told }
    }
}

impl Drop for LayoutWatch {
    fn drop(&mut self) {
        if let Some(center) = CFNotificationCenter::distributed_center() {
            // SAFETY: the observer added above; every notification of it
            // goes, and no call comes after.
            unsafe { center.remove_every_observer(self.told.cast()) };
        }
        // SAFETY: from a box, and no longer known to the center.
        drop(unsafe { Box::from_raw(self.told) });
    }
}

unsafe extern "C-unwind" fn on_change(
    _center: *mut CFNotificationCenter,
    told: *mut c_void,
    _name: *const CFNotificationName,
    _object: *const c_void,
    _info: *const CFDictionary,
) {
    let Some(told) = NonNull::new(told) else {
        return;
    };
    // SAFETY: the observer given by `start`, alive until it is removed, and
    // called on the same thread.
    let (changed, data) = unsafe { *told.cast::<(Changed, *mut c_void)>().as_ref() };
    changed(data);
}
