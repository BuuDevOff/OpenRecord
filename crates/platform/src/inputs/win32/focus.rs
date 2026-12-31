//! Whether a password field has the focus, as UI Automation tells it.
//!
//! Windows calls the handler as the focus moves, in any program, with
//! whether the field is one of a password already read: nothing is asked
//! again and again, and no text is ever read. What has the focus as the
//! watch starts is asked once, and again each second only while there is no
//! answer.
//!
//! A program that does not tell UI Automation, a terminal that asks for a
//! password and a field that shows it are not known as such.
//!
//! Sources: `IUIAutomation::AddFocusChangedEventHandler`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomation-addfocuschangedeventhandler>;
//! `IUIAutomationElement::CachedIsPassword`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationelement-get_cachedispassword>;
//! the threads of a client,
//! <https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-threading>.

#![allow(unsafe_code)]
// `#[implement]` generates `#[inline(always)]` conversions.
#![allow(clippy::inline_always)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use openrecord_application::ports::input_watch::InputUnavailable;
use windows::core::{implement, Ref, Result as WinResult, BOOL};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, CUIAutomation8, IUIAutomation, IUIAutomationCacheRequest, IUIAutomationElement,
    IUIAutomationFocusChangedEventHandler, IUIAutomationFocusChangedEventHandler_Impl,
    UIA_IsPasswordPropertyId,
};

use crate::inputs::privacy::Privacy;

/// How long the start may take before nothing is watched.
const START: Duration = Duration::from_secs(5);
/// How long after there was no answer it is asked again.
const ASK_AGAIN: Duration = Duration::from_secs(1);

enum Said {
    /// What has the focus did not answer.
    Unknown,
    /// The watch ended.
    Stop,
}

/// Follows the focus until it is dropped. The thread is not waited for: a
/// program that does not answer may hold it a moment.
pub(super) struct Focus(Sender<Said>);

impl Drop for Focus {
    fn drop(&mut self) {
        let _ = self.0.send(Said::Stop);
    }
}

/// Tell `privacy` of the focus from now on.
pub(super) fn follow(privacy: Arc<Privacy>) -> Result<Focus, InputUnavailable> {
    let (say, said) = mpsc::channel();
    let (ready, started) = mpsc::sync_channel(1);
    // Ends the thread too if the start fails or takes too long.
    let focus = Focus(say.clone());
    thread::Builder::new()
        .name("openrecord-focus".into())
        .spawn(move || {
            // SAFETY: balanced below on this thread, once nothing of COM is
            // left.
            if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
                return;
            }
            if let Ok(follower) = Follower::new(&privacy, say) {
                let _ = ready.send(());
                follower.run(&privacy, &said);
            }
            // SAFETY: balances the call above.
            unsafe { CoUninitialize() };
        })
        .map_err(|_| InputUnavailable::Failed)?;
    match started.recv_timeout(START) {
        Ok(()) => Ok(focus),
        Err(_) => Err(InputUnavailable::Failed),
    }
}

struct Follower {
    automation: IUIAutomation,
    /// What is read of what has the focus: whether it is a password field.
    read: IUIAutomationCacheRequest,
    handler: IUIAutomationFocusChangedEventHandler,
}

impl Follower {
    fn new(privacy: &Arc<Privacy>, say: Sender<Said>) -> WinResult<Self> {
        let handler: IUIAutomationFocusChangedEventHandler = Moved {
            privacy: Arc::clone(privacy),
            say,
        }
        .into();
        // SAFETY: COM is started on this thread, and the arguments are
        // objects made here.
        unsafe {
            let automation: IUIAutomation =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
                    .or_else(|_| CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER))?;
            let read = automation.CreateCacheRequest()?;
            read.AddProperty(UIA_IsPasswordPropertyId)?;
            automation.AddFocusChangedEventHandler(&read, &handler)?;
            Ok(Self {
                automation,
                read,
                handler,
            })
        }
    }

    fn run(self, privacy: &Privacy, said: &mpsc::Receiver<Said>) {
        let mut wait = Some(Duration::ZERO);
        loop {
            let next = match wait {
                Some(wait) => said.recv_timeout(wait),
                None => said.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            wait = match next {
                Ok(Said::Unknown) => Some(ASK_AGAIN),
                Ok(Said::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => (!self.ask(privacy)).then_some(ASK_AGAIN),
            };
        }
        // SAFETY: the handler added in `new`.
        let _ = unsafe {
            self.automation
                .RemoveFocusChangedEventHandler(&self.handler)
        };
    }

    /// Ask what has the focus now; whether it answered.
    fn ask(&self, privacy: &Privacy) -> bool {
        let moves = privacy.moves();
        // SAFETY: objects of this thread's COM.
        let password = unsafe {
            match self.automation.GetFocusedElementBuildCache(&self.read) {
                Ok(element) => is_password(&element),
                // No error and no element: nothing has the focus.
                Err(error) if error.code().is_ok() => Some(false),
                Err(_) => None,
            }
        };
        if let Some(password) = password {
            privacy.focus_is(password, moves);
        }
        password.is_some()
    }
}

/// Whether `element` is a password field; `None` when it does not say.
fn is_password(element: &IUIAutomationElement) -> Option<bool> {
    // SAFETY: an element read with this property.
    let password = unsafe { element.CachedIsPassword() };
    password.ok().map(BOOL::as_bool)
}

/// Called by UI Automation as the focus moves, on threads of its own.
#[implement(IUIAutomationFocusChangedEventHandler)]
struct Moved {
    privacy: Arc<Privacy>,
    say: Sender<Said>,
}

impl IUIAutomationFocusChangedEventHandler_Impl for Moved_Impl {
    fn HandleFocusChangedEvent(&self, sender: Ref<'_, IUIAutomationElement>) -> WinResult<()> {
        let password = sender.as_ref().and_then(is_password);
        self.privacy.focus_moved(password);
        if password.is_none() {
            let _ = self.say.send(Said::Unknown);
        }
        Ok(())
    }
}
