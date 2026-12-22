//! The few WebView2 COM interfaces a page needs, called by slot
//! (ADR-0313). This module may use `unsafe`; each block states why it is
//! sound.
//!
//! WebView2's interfaces are not in the `windows` crate. Rather than add a
//! binding crate, the slots used are numbered here from Microsoft's
//! `WebView2.idl` (each interface's table starts with `IUnknown`'s three,
//! then its base's, then its own in the order of the file). Published
//! interfaces never change: a slot is right for every runtime that
//! answers for the interface's identifier.
//!
//! Sources: the Win32 reference,
//! <https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/>.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::cell::Cell;
use std::ffi::c_void;
use std::marker::PhantomData;
use std::ptr;
use std::rc::Rc;

use ::windows::core::{IUnknown, Interface, Result, GUID, HRESULT, PCWSTR, PWSTR};
use ::windows::Win32::Foundation::{E_NOINTERFACE, E_POINTER, RECT, S_OK};
use ::windows::Win32::System::Com::CoTaskMemFree;

/// `COREWEBVIEW2_COLOR`: a colour of a page's background.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct Color {
    pub alpha: u8,
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

/// `EventRegistrationToken`. Handlers stay until the page closes.
#[repr(C)]
#[derive(Default)]
struct Token(i64);

/// An interface, its identifier.
#[derive(Clone, Copy)]
pub(super) struct Iid(pub u128);

/// A method of an interface: its place in the interface's table.
#[derive(Clone, Copy)]
pub(super) struct Slot(pub usize);

pub(super) const ENVIRONMENT_3: Iid = Iid(0x80a22ae3_be7c_4ce2_afe1_5a50056cdeeb);
pub(super) const ENVIRONMENT_3_CREATE_COMPOSITION_CONTROLLER: Slot = Slot(9);

pub(super) const COMPOSITION_CONTROLLER: Iid = Iid(0x3df9b733_b9ae_4a15_86b4_eb9ee9826469);
pub(super) const COMPOSITION_CONTROLLER_PUT_ROOT_VISUAL_TARGET: Slot = Slot(4);

/// `ICoreWebView2Controller3`, which holds the slots of the first two.
pub(super) const CONTROLLER_3: Iid = Iid(0xf9614724_5d2b_41dc_aef7_73d62b51543b);
pub(super) const CONTROLLER_PUT_IS_VISIBLE: Slot = Slot(4);
pub(super) const CONTROLLER_PUT_BOUNDS: Slot = Slot(6);
pub(super) const CONTROLLER_CLOSE: Slot = Slot(24);
pub(super) const CONTROLLER_GET_CORE_WEBVIEW2: Slot = Slot(25);
pub(super) const CONTROLLER_2_PUT_DEFAULT_BACKGROUND_COLOR: Slot = Slot(27);
pub(super) const CONTROLLER_3_PUT_RASTERIZATION_SCALE: Slot = Slot(29);
pub(super) const CONTROLLER_3_PUT_SHOULD_DETECT_MONITOR_SCALE_CHANGES: Slot = Slot(31);
pub(super) const CONTROLLER_3_PUT_BOUNDS_MODE: Slot = Slot(35);

/// `ICoreWebView2_8`, which holds the slots of the ones before it.
pub(super) const WEBVIEW_8: Iid = Iid(0xe9632730_6e1e_43ab_b7b8_7b2c9e62e094);
pub(super) const WEBVIEW_GET_SETTINGS: Slot = Slot(3);
pub(super) const WEBVIEW_NAVIGATE: Slot = Slot(5);
pub(super) const WEBVIEW_ADD_NAVIGATION_STARTING: Slot = Slot(7);
pub(super) const WEBVIEW_ADD_NAVIGATION_COMPLETED: Slot = Slot(15);
pub(super) const WEBVIEW_ADD_FRAME_NAVIGATION_STARTING: Slot = Slot(17);
pub(super) const WEBVIEW_ADD_PERMISSION_REQUESTED: Slot = Slot(23);
pub(super) const WEBVIEW_ADD_PROCESS_FAILED: Slot = Slot(25);
pub(super) const WEBVIEW_ADD_SCRIPT_ON_DOCUMENT_CREATED: Slot = Slot(27);
pub(super) const WEBVIEW_RELOAD: Slot = Slot(31);
pub(super) const WEBVIEW_ADD_NEW_WINDOW_REQUESTED: Slot = Slot(44);
pub(super) const WEBVIEW_3_SET_VIRTUAL_HOST_NAME_TO_FOLDER_MAPPING: Slot = Slot(71);
pub(super) const WEBVIEW_4_ADD_DOWNLOAD_STARTING: Slot = Slot(75);
pub(super) const WEBVIEW_5_ADD_CLIENT_CERTIFICATE_REQUESTED: Slot = Slot(77);
pub(super) const WEBVIEW_8_PUT_IS_MUTED: Slot = Slot(84);

pub(super) const WEBVIEW_10: Iid = Iid(0xb1690564_6f5a_4983_8e48_31d1143fecdb);
pub(super) const WEBVIEW_10_ADD_BASIC_AUTHENTICATION_REQUESTED: Slot = Slot(97);

pub(super) const WEBVIEW_18: Iid = Iid(0x7a626017_28be_49b2_b865_3ba2b3522d90);
pub(super) const WEBVIEW_18_ADD_LAUNCHING_EXTERNAL_URI_SCHEME: Slot = Slot(117);

/// `ICoreWebView2Settings4`, which holds the slots of the ones before it.
pub(super) const SETTINGS_4: Iid = Iid(0xcb56846c_4168_4d53_b04f_03b6d6796ff2);
/// The switches of the settings turned off, by the slot of their `put_`:
/// web messages to the host, script dialogs, the status bar, developer
/// tools, context menus, host objects, the zoom control, the browser's
/// own error page, its accelerator keys, saved passwords and form filling.
pub(super) const SETTINGS_TURNED_OFF: [Slot; 11] = [
    Slot(6),
    Slot(8),
    Slot(10),
    Slot(12),
    Slot(14),
    Slot(16),
    Slot(18),
    Slot(20),
    Slot(24),
    Slot(26),
    Slot(28),
];

/// `ICoreWebView2NavigationStartingEventArgs`.
pub(super) const NAVIGATION_STARTING_GET_URI: Slot = Slot(3);
pub(super) const NAVIGATION_STARTING_PUT_CANCEL: Slot = Slot(8);
/// `ICoreWebView2NavigationCompletedEventArgs`.
pub(super) const NAVIGATION_COMPLETED_GET_IS_SUCCESS: Slot = Slot(3);
pub(super) const NAVIGATION_COMPLETED_GET_WEB_ERROR_STATUS: Slot = Slot(4);
/// `ICoreWebView2NewWindowRequestedEventArgs`.
pub(super) const NEW_WINDOW_PUT_HANDLED: Slot = Slot(6);
/// `ICoreWebView2PermissionRequestedEventArgs`.
pub(super) const PERMISSION_PUT_STATE: Slot = Slot(7);
/// `ICoreWebView2DownloadStartingEventArgs`.
pub(super) const DOWNLOAD_PUT_CANCEL: Slot = Slot(5);
pub(super) const DOWNLOAD_PUT_HANDLED: Slot = Slot(9);
/// `ICoreWebView2ClientCertificateRequestedEventArgs`.
pub(super) const CERTIFICATE_PUT_CANCEL: Slot = Slot(11);
/// `ICoreWebView2BasicAuthenticationRequestedEventArgs`.
pub(super) const AUTHENTICATION_PUT_CANCEL: Slot = Slot(7);
/// `ICoreWebView2LaunchingExternalUriSchemeEventArgs`.
pub(super) const EXTERNAL_SCHEME_PUT_CANCEL: Slot = Slot(7);
/// `ICoreWebView2ProcessFailedEventArgs`.
pub(super) const PROCESS_FAILED_GET_KIND: Slot = Slot(3);

pub(super) const ON_ENVIRONMENT: Iid = Iid(0x4e8a3389_c9d8_4bd2_b6b5_124fee6cc14d);
pub(super) const ON_COMPOSITION_CONTROLLER: Iid = Iid(0x02fab84b_1428_4fb7_ad45_1b2e64736184);
pub(super) const ON_SCRIPT_ADDED: Iid = Iid(0xb99369f3_9b11_47b5_bc6f_8e7895fcea17);
pub(super) const ON_NAVIGATION_STARTING: Iid = Iid(0x9adbe429_f36d_432b_9ddc_f8881fbd76e3);
pub(super) const ON_FRAME_NAVIGATION_STARTING: Iid = Iid(0xe79908bf_2d5d_4968_83db_263fea2c1da3);
pub(super) const ON_NAVIGATION_COMPLETED: Iid = Iid(0xd33a35bf_1c49_4f98_93ab_006e0533fe1c);
pub(super) const ON_NEW_WINDOW: Iid = Iid(0xd4c185fe_c81c_4989_97af_2d3fa7ab5651);
pub(super) const ON_PERMISSION: Iid = Iid(0x15e1c6a3_c72a_4df3_91d7_d097fbec6bfd);
pub(super) const ON_DOWNLOAD: Iid = Iid(0xefedc989_c396_41ca_83f7_07f845a55724);
pub(super) const ON_CLIENT_CERTIFICATE: Iid = Iid(0xd7175ba2_bcc3_11eb_8529_0242ac130003);
pub(super) const ON_BASIC_AUTHENTICATION: Iid = Iid(0x58b4d6c2_18d4_497e_b39b_9a96533fa278);
pub(super) const ON_EXTERNAL_SCHEME: Iid = Iid(0x74f712e0_8165_43a9_a13f_0cce597e75df);
pub(super) const ON_PROCESS_FAILED: Iid = Iid(0x79e0aea4_990b_42d9_aa1d_0fcc2e5bc7f1);

/// A WebView2 object, held through the interface it was asked for.
#[derive(Clone)]
pub(super) struct Object(IUnknown);

impl Object {
    /// The object at `pointer`, a reference of its own taken; `None` for
    /// null.
    ///
    /// # Safety
    ///
    /// `pointer` is null or a COM object alive during the call.
    pub(super) unsafe fn borrowed(pointer: *mut c_void) -> Option<Self> {
        // SAFETY: as this function's contract says; the borrow is cloned,
        // which takes a reference of its own.
        unsafe { IUnknown::from_raw_borrowed(&pointer) }
            .cloned()
            .map(Self)
    }

    /// The same object through another interface.
    pub(super) fn query(&self, interface: Iid) -> Result<Self> {
        let iid = GUID::from_u128(interface.0);
        let mut found = ptr::null_mut();
        // SAFETY: the object is alive and both pointers are valid; on
        // success `found` holds a reference that is ours.
        unsafe {
            self.0.query(&raw const iid, &raw mut found).ok()?;
            Ok(Self(IUnknown::from_raw(found)))
        }
    }

    /// The method at `slot`, as a pointer.
    fn method(&self, slot: Slot) -> *const c_void {
        // SAFETY: a COM object starts with a pointer to its table, whose
        // entries are pointers; every caller names a slot of the interface
        // the object was asked for.
        unsafe { *(*self.0.as_raw().cast::<*const *const c_void>()).add(slot.0) }
    }

    fn call0(&self, slot: Slot) -> Result<()> {
        type Method = unsafe extern "system" fn(*mut c_void) -> HRESULT;
        // SAFETY: the callers name a slot of this signature.
        unsafe {
            std::mem::transmute::<*const c_void, Method>(self.method(slot))(self.0.as_raw()).ok()
        }
    }

    /// Call a method that takes one value `T`.
    fn call1<T>(&self, slot: Slot, value: T) -> Result<()> {
        type Method<T> = unsafe extern "system" fn(*mut c_void, T) -> HRESULT;
        // SAFETY: the callers name a slot of this signature; `value` is
        // what it takes, valid for the call.
        unsafe {
            std::mem::transmute::<*const c_void, Method<T>>(self.method(slot))(
                self.0.as_raw(),
                value,
            )
            .ok()
        }
    }

    /// Set a switch, one of the number-valued properties.
    pub(super) fn put_int(&self, slot: Slot, value: i32) -> Result<()> {
        self.call1(slot, value)
    }

    pub(super) fn put_double(&self, slot: Slot, value: f64) -> Result<()> {
        self.call1(slot, value)
    }

    pub(super) fn put_rect(&self, slot: Slot, value: RECT) -> Result<()> {
        self.call1(slot, value)
    }

    pub(super) fn put_color(&self, slot: Slot, value: Color) -> Result<()> {
        self.call1(slot, value)
    }

    pub(super) fn put_object(&self, slot: Slot, value: &IUnknown) -> Result<()> {
        self.call1(slot, value.as_raw())
    }

    /// Call a method that takes nothing.
    pub(super) fn act(&self, slot: Slot) -> Result<()> {
        self.call0(slot)
    }

    /// Call a method that takes one string.
    pub(super) fn say(&self, slot: Slot, text: &str) -> Result<()> {
        let text = wide(text);
        self.call1(slot, PCWSTR(text.as_ptr()))
    }

    pub(super) fn get_int(&self, slot: Slot) -> Result<i32> {
        let mut value = 0i32;
        self.call1(slot, &raw mut value)?;
        Ok(value)
    }

    pub(super) fn get_object(&self, slot: Slot) -> Result<Self> {
        let mut found: *mut c_void = ptr::null_mut();
        self.call1(slot, &raw mut found)?;
        if found.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: the call succeeded: a reference that is ours.
        Ok(Self(unsafe { IUnknown::from_raw(found) }))
    }

    /// A string the method allocates, freed here.
    pub(super) fn get_text(&self, slot: Slot) -> Result<String> {
        let mut found = PWSTR::null();
        self.call1(slot, &raw mut found)?;
        if found.is_null() {
            return Ok(String::new());
        }
        // SAFETY: the call succeeded: a NUL-ended string allocated for the
        // caller, read once then freed once.
        unsafe {
            let text = found.to_string();
            CoTaskMemFree(Some(found.0.cast_const().cast()));
            Ok(text.unwrap_or_default())
        }
    }

    /// Call `add_…` with `handler`; it stays until the object closes.
    pub(super) fn listen(&self, slot: Slot, handler: &Handler) -> Result<()> {
        type Method = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut Token) -> HRESULT;
        let mut token = Token::default();
        // SAFETY: the callers name an `add_…` slot, which is of this
        // signature; the handler is alive, and the callee takes its own
        // reference.
        unsafe {
            std::mem::transmute::<*const c_void, Method>(self.method(slot))(
                self.0.as_raw(),
                handler.as_raw(),
                &raw mut token,
            )
            .ok()
        }
    }

    /// Call a method that takes one value then a completion handler.
    pub(super) fn ask<T>(&self, slot: Slot, value: T, handler: &Handler) -> Result<()> {
        type Method<T> = unsafe extern "system" fn(*mut c_void, T, *mut c_void) -> HRESULT;
        // SAFETY: the callers name a slot of this signature; the callee
        // takes its own reference to the handler.
        unsafe {
            std::mem::transmute::<*const c_void, Method<T>>(self.method(slot))(
                self.0.as_raw(),
                value,
                handler.as_raw(),
            )
            .ok()
        }
    }

    /// `SetVirtualHostNameToFolderMapping`.
    pub(super) fn map_folder(&self, host: &str, folder: &str, access: i32) -> Result<()> {
        type Method = unsafe extern "system" fn(*mut c_void, PCWSTR, PCWSTR, i32) -> HRESULT;
        let (host, folder) = (wide(host), wide(folder));
        // SAFETY: the slot of this signature; both strings are NUL-ended
        // and outlive the call.
        unsafe {
            std::mem::transmute::<*const c_void, Method>(
                self.method(WEBVIEW_3_SET_VIRTUAL_HOST_NAME_TO_FOLDER_MAPPING),
            )(
                self.0.as_raw(),
                PCWSTR(host.as_ptr()),
                PCWSTR(folder.as_ptr()),
                access,
            )
            .ok()
        }
    }
}

/// `text` as a NUL-ended wide string.
pub(super) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// What a handler is called with.
///
/// Every WebView2 handler has one method, `Invoke`, taking two values: an
/// event's sender and arguments, or a call's result code and what it
/// made.
pub(super) struct Called {
    first: usize,
    second: *mut c_void,
}

impl Called {
    /// The result code of a completed call.
    pub(super) fn result(&self) -> Result<()> {
        // The code is the low half of the register it came in.
        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
        HRESULT(self.first as i32).ok()
    }

    /// The event's arguments, or what the call made.
    pub(super) fn object(&self) -> Option<Object> {
        // SAFETY: the second value is null or an object alive during the
        // call, for every handler this is asked of.
        unsafe { Object::borrowed(self.second) }
    }
}

type Invoke = Box<dyn Fn(&Called) -> Result<()>>;

#[repr(C)]
struct HandlerTable {
    query: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    invoke: unsafe extern "system" fn(*mut c_void, usize, *mut c_void) -> HRESULT,
}

/// The COM object behind a [`Handler`]. WebView2 calls it on the thread
/// that made the page, the only one it is ever used from.
#[repr(C)]
struct HandlerObject {
    table: *const HandlerTable,
    references: Cell<u32>,
    iid: GUID,
    invoke: Invoke,
}

static HANDLER_TABLE: HandlerTable = HandlerTable {
    query: handler_query,
    add: handler_add,
    release: handler_release,
    invoke: handler_invoke,
};

/// A handler given to WebView2, and the reference this side holds.
pub(super) struct Handler {
    object: *mut HandlerObject,
    /// Used from one thread only.
    thread: PhantomData<Rc<()>>,
}

impl Handler {
    /// A handler of the interface `iid` that runs `invoke`.
    pub(super) fn new(iid: Iid, invoke: impl Fn(&Called) -> Result<()> + 'static) -> Self {
        let object = Box::new(HandlerObject {
            table: &raw const HANDLER_TABLE,
            references: Cell::new(1),
            iid: GUID::from_u128(iid.0),
            invoke: Box::new(invoke),
        });
        Self {
            object: Box::into_raw(object),
            thread: PhantomData,
        }
    }

    pub(super) fn as_raw(&self) -> *mut c_void {
        self.object.cast()
    }
}

impl Drop for Handler {
    fn drop(&mut self) {
        // SAFETY: the object is alive: this side still holds the
        // reference released here, once.
        unsafe { handler_release(self.object.cast()) };
    }
}

unsafe extern "system" fn handler_query(
    this: *mut c_void,
    iid: *const GUID,
    found: *mut *mut c_void,
) -> HRESULT {
    if iid.is_null() || found.is_null() {
        return E_POINTER;
    }
    // SAFETY: `this` is a live `HandlerObject`, as COM calls its methods;
    // both other pointers are valid for the call.
    unsafe {
        let object = &*this.cast::<HandlerObject>();
        if *iid == IUnknown::IID || *iid == object.iid {
            handler_add(this);
            *found = this;
            S_OK
        } else {
            *found = ptr::null_mut();
            E_NOINTERFACE
        }
    }
}

unsafe extern "system" fn handler_add(this: *mut c_void) -> u32 {
    // SAFETY: `this` is a live `HandlerObject`.
    let object = unsafe { &*this.cast::<HandlerObject>() };
    object.references.set(object.references.get() + 1);
    object.references.get()
}

unsafe extern "system" fn handler_release(this: *mut c_void) -> u32 {
    // SAFETY: `this` is a live `HandlerObject`.
    let left = unsafe {
        let object = &*this.cast::<HandlerObject>();
        object.references.set(object.references.get() - 1);
        object.references.get()
    };
    if left == 0 {
        // SAFETY: the last reference went: nobody else has the pointer,
        // which came from `Box::into_raw`.
        drop(unsafe { Box::from_raw(this.cast::<HandlerObject>()) });
    }
    left
}

unsafe extern "system" fn handler_invoke(
    this: *mut c_void,
    first: usize,
    second: *mut c_void,
) -> HRESULT {
    // A handler may let go of itself while it runs: held meanwhile.
    // SAFETY: `this` is a live `HandlerObject`; the reference added is
    // released below, after the last use.
    unsafe {
        handler_add(this);
        let object = &*this.cast::<HandlerObject>();
        let result = (object.invoke)(&Called { first, second });
        handler_release(this);
        match result {
            Ok(()) => S_OK,
            Err(error) => error.code(),
        }
    }
}

#[cfg(test)]
mod tests {
    use ::windows::Win32::Foundation::E_FAIL;

    use super::*;

    /// The handler as WebView2 uses it: queried, called and released by
    /// its table alone.
    #[test]
    fn a_handler_answers_for_its_interface_and_is_freed_with_its_last_reference() {
        let calls = Rc::new(Cell::new(0));
        let counted = Rc::clone(&calls);
        let handler = Handler::new(ON_NAVIGATION_COMPLETED, move |called| {
            counted.set(counted.get() + 1);
            assert!(called.object().is_none());
            called.result()
        });
        // SAFETY: the handler is alive while `handler` or `object` is.
        let object = unsafe { Object::borrowed(handler.as_raw()) }.unwrap();
        assert!(object.query(ON_NAVIGATION_COMPLETED).is_ok());
        assert!(object.query(ON_DOWNLOAD).is_err());

        let invoke = |first: usize| {
            type Method = unsafe extern "system" fn(*mut c_void, usize, *mut c_void) -> HRESULT;
            // SAFETY: slot 3 of a handler is its `Invoke`.
            unsafe {
                std::mem::transmute::<*const c_void, Method>(object.method(Slot(3)))(
                    object.0.as_raw(),
                    first,
                    ptr::null_mut(),
                )
            }
        };
        assert_eq!(invoke(0), S_OK);
        // Whatever the upper half of the register holds.
        #[allow(clippy::cast_sign_loss)]
        let failed = 0xDEAD_0000_0000 | E_FAIL.0 as u32 as usize;
        assert_eq!(invoke(failed), E_FAIL);
        assert_eq!(calls.get(), 2);

        drop(handler);
        assert_eq!(Rc::strong_count(&calls), 2, "still referenced");
        drop(object);
        assert_eq!(Rc::strong_count(&calls), 1, "freed");
    }

    #[test]
    fn strings_end_with_a_nul() {
        assert_eq!(wide("é"), [0xE9, 0]);
    }
}
