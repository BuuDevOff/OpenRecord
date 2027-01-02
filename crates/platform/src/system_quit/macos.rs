//! `applicationShouldTerminate:`, added to the application delegate of GPUI,
//! which answers no such question: without it `terminate:` ends the process
//! at once.
#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::cell::RefCell;

use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{class, ffi, msg_send, sel};
use objc2_app_kit::NSApplicationTerminateReply;

/// `kAEQuitReason`: the system says it when a session ends.
const QUIT_REASON: u32 = u32::from_be_bytes(*b"why?");

/// The method, as the runtime calls it.
type ShouldTerminate =
    extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> NSApplicationTerminateReply;

thread_local! {
    /// Asked at each request; kept by the main thread, which the system
    /// calls the delegate on.
    static MAY_QUIT: RefCell<Option<Box<dyn FnMut() -> bool>>> = const { RefCell::new(None) };
}

/// Ask `may_quit` from now on.
pub(super) fn ask(may_quit: Box<dyn FnMut() -> bool>) {
    MAY_QUIT.set(Some(may_quit));
}

/// Add the method to GPUI's delegate. Whether it was added: not without
/// that class, nor to one that answers by itself.
pub(super) fn answer() -> bool {
    let Some(delegate) = AnyClass::get(c"GPUIApplicationDelegate") else {
        return false;
    };
    // SAFETY: both are function pointers; the runtime calls this one with
    // the arguments and the result of the type encoding given below.
    let method = unsafe { std::mem::transmute::<ShouldTerminate, Imp>(should_terminate) };
    // SAFETY: the class is registered and lives for the whole process, and
    // the runtime locks it while it adds a method. The encoding is the one
    // of the declared method: an unsigned integer as wide as a pointer,
    // from the object, the selector and the sender.
    unsafe {
        ffi::class_addMethod(
            std::ptr::from_ref(delegate).cast_mut(),
            sel!(applicationShouldTerminate:),
            method,
            c"Q@:@".as_ptr(),
        )
    }
    .as_bool()
}

extern "C-unwind" fn should_terminate(
    _: *mut AnyObject,
    _: Sel,
    _: *mut AnyObject,
) -> NSApplicationTerminateReply {
    if session_ends() || may_quit() {
        NSApplicationTerminateReply::TerminateNow
    } else {
        NSApplicationTerminateReply::TerminateCancel
    }
}

fn may_quit() -> bool {
    // Taken out while it runs: it goes through the interface.
    let Some(mut ask) = MAY_QUIT.take() else {
        return true;
    };
    let may = ask();
    MAY_QUIT.set(Some(ask));
    may
}

/// Whether the request comes from the end of the session, a restart or a
/// shutdown: those are never held up.
fn session_ends() -> bool {
    // SAFETY: messages of Foundation with the types it declares, on the main
    // thread. Each answer is autoreleased, used at once, and looked at only
    // when it is not nil.
    unsafe {
        let manager: *mut AnyObject =
            msg_send![class!(NSAppleEventManager), sharedAppleEventManager];
        let event: *mut AnyObject = msg_send![manager, currentAppleEvent];
        if event.is_null() {
            return false;
        }
        let reason: *mut AnyObject = msg_send![event, attributeDescriptorForKeyword: QUIT_REASON];
        if reason.is_null() {
            return false;
        }
        let code: u32 = msg_send![reason, typeCodeValue];
        code != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_is_granted_as_what_is_asked_says() {
        assert!(may_quit(), "nobody asks");
        let mut answers = vec![true, false];
        ask(Box::new(move || answers.pop().unwrap_or(true)));
        assert!(!may_quit());
        assert!(may_quit());
    }

    #[test]
    fn no_session_ends_during_a_test() {
        assert!(!session_ends());
    }
}
