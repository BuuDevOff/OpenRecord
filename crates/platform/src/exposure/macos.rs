//! The exposure tracker of macOS (ADR-0398). AppKit tells the main thread
//! when a window is covered, minimised, moved to another display or
//! closed, and when the displays are turned off and on (ADR-0409); each
//! notice is read there and passed on to the watches of that window. No
//! thread and no timer. A locked session covers every window: the window
//! server then says so. This module may use `unsafe`; each block
//! states why it is sound.
//!
//! Source:
//! <https://developer.apple.com/documentation/appkit/nswindow/occlusionstate-swift.property>,
//! <https://developer.apple.com/documentation/appkit/nsworkspace/screensdidsleepnotification>,
//! <https://developer.apple.com/documentation/coregraphics/cgsessioncopycurrentdictionary()>.
//! The key of the lock is not in Apple's documentation: without it the
//! window is told as covered, which stops the preview all the same.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::collections::HashMap;
use std::fmt;
use std::ptr::NonNull;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use block2::RcBlock;
use objc2::rc::{Retained, Weak as WeakObject};
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2::{MainThreadMarker, Message};
use objc2_app_kit::{
    NSView, NSWindow, NSWindowDidChangeOcclusionStateNotification,
    NSWindowDidChangeScreenNotification, NSWindowDidDeminiaturizeNotification,
    NSWindowDidMiniaturizeNotification, NSWindowOcclusionState, NSWindowWillCloseNotification,
    NSWorkspace, NSWorkspaceScreensDidSleepNotification, NSWorkspaceScreensDidWakeNotification,
};
use objc2_core_foundation::{CFBoolean, CFString, CFType};
use objc2_core_graphics::{CGDisplayIsAsleep, CGMainDisplayID, CGSessionCopyCurrentDictionary};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSNotificationName};
use openrecord_application::ports::exposure::{
    ClientRect, Exposure, ExposureTracker as _, ExposureWatch, FrameRate, NativeWindow,
    UnknownExposure, WatchedRegion,
};
use tracing::debug;

/// The watches of one window, and what AppKit calls for it.
struct Followed {
    watches: Vec<Arc<WatchedRegion>>,
    _observers: Vec<Observer>,
}

/// The windows followed, by the address of their view.
type Windows = Mutex<HashMap<isize, Followed>>;

fn lock(windows: &Windows) -> MutexGuard<'_, HashMap<isize, Followed>> {
    windows.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Watches regions of windows of this program.
pub(super) struct Tracker {
    windows: Arc<Windows>,
}

impl fmt::Debug for Tracker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tracker")
            .field("windows", &lock(&self.windows).len())
            .finish()
    }
}

impl Tracker {
    pub(super) fn new() -> Self {
        Self {
            windows: Arc::default(),
        }
    }

    pub(super) fn watch(&self, window: NativeWindow, region: ClientRect) -> ExposureWatch {
        let Some(native) = native(window) else {
            return UnknownExposure.watch(window, region);
        };
        let (exposure, rate) = look(&native);
        // A window just opened is not told as showing yet: only a notice
        // says for sure that it is covered.
        let exposure = match exposure {
            Exposure::Covered => Exposure::Visible,
            exposure => exposure,
        };
        let windows = Arc::downgrade(&self.windows);
        let view = window.raw();
        let (watch, region) = ExposureWatch::new(window, region, exposure, move || {
            drop_closed(&windows, view);
        });
        region.publish_refresh_rate(rate);
        lock(&self.windows)
            .entry(view)
            .or_insert_with(|| Followed {
                watches: Vec::new(),
                _observers: observe(&native, &self.windows, view),
            })
            .watches
            .push(region);
        watch
    }
}

/// One check of `window`, now; unknown away from the main thread.
pub(super) fn check_now(window: NativeWindow, _: ClientRect) -> Exposure {
    native(window).map_or(Exposure::Unknown, |window| look(&window).0)
}

/// The window whose view `window` names; `None` away from the main thread,
/// where AppKit may not be asked, and for a view in no window.
fn native(window: NativeWindow) -> Option<Retained<NSWindow>> {
    MainThreadMarker::new()?;
    let view = NonNull::new(window.raw() as *mut NSView)?;
    // SAFETY: the raw value is the `NSView` of a window the caller has open
    // and is laying out, on this same main thread, so it is alive during
    // this call. The window is retained before it returns.
    unsafe { view.as_ref() }.window()
}

/// How much of `window` shows, and the refresh rate of the display that
/// holds most of it. The answer is for the whole window: AppKit does not
/// tell a part of it.
fn look(window: &NSWindow) -> (Exposure, Option<FrameRate>) {
    let exposure = if window.isMiniaturized() {
        Exposure::Minimized
    } else if !window.isVisible() {
        Exposure::Hidden
    } else if window
        .occlusionState()
        .contains(NSWindowOcclusionState::Visible)
    {
        Exposure::Visible
    } else {
        why_covered()
    };
    let rate = window
        .screen()
        .and_then(|screen| u32::try_from(screen.maximumFramesPerSecond()).ok())
        .filter(|hertz| *hertz > 1)
        .map(|num| FrameRate { num, den: 1 });
    (exposure, rate)
}

/// Why a window that is open shows nothing.
fn why_covered() -> Exposure {
    if CGDisplayIsAsleep(CGMainDisplayID()) {
        Exposure::DisplayOff
    } else if session_locked() {
        Exposure::SessionLocked
    } else {
        Exposure::Covered
    }
}

/// Whether the window server says that the session is locked: the key is
/// only there then.
fn session_locked() -> bool {
    let key = CFString::from_static_str("CGSSessionScreenIsLocked");
    CGSessionCopyCurrentDictionary().is_some_and(|session| {
        // SAFETY: the keys of this dictionary are strings and its values
        // Core Foundation objects, as Core Graphics documents them.
        let session = unsafe { session.cast_unchecked::<CFString, CFType>() };
        session
            .get(&key)
            .and_then(|locked| locked.downcast::<CFBoolean>().ok())
            .is_some_and(|locked| locked.as_bool())
    })
}

/// Pass what AppKit says of `window` on to the watches of `view`.
fn observe(window: &NSWindow, windows: &Arc<Windows>, view: isize) -> Vec<Observer> {
    // SAFETY: names AppKit defines, set before the program runs and never
    // changed.
    let (changes, closing) = unsafe {
        (
            [
                NSWindowDidChangeOcclusionStateNotification,
                NSWindowDidMiniaturizeNotification,
                NSWindowDidDeminiaturizeNotification,
                NSWindowDidChangeScreenNotification,
            ],
            NSWindowWillCloseNotification,
        )
    };
    let mut observers: Vec<Observer> = changes
        .into_iter()
        .map(|name| {
            let windows = Arc::downgrade(windows);
            Observer::new(window, name, move |window| {
                let (exposure, rate) = look(window);
                tell(&windows, view, exposure, rate);
            })
        })
        .collect();
    let closed = Arc::downgrade(windows);
    observers.push(Observer::new(window, closing, move |_| {
        tell(&closed, view, Exposure::Hidden, None);
    }));
    // SAFETY: as above.
    let (sleep, wake) = unsafe {
        (
            NSWorkspaceScreensDidSleepNotification,
            NSWorkspaceScreensDidWakeNotification,
        )
    };
    for (name, asleep) in [(sleep, true), (wake, false)] {
        let windows = Arc::downgrade(windows);
        observers.push(Observer::of_the_displays(window, name, move |window| {
            let (exposure, rate) = look(window);
            // Of a window that shows, AppKit may only say later that it
            // no longer does.
            let exposure = match exposure {
                Exposure::Visible if asleep => Exposure::DisplayOff,
                exposure => exposure,
            };
            tell(&windows, view, exposure, rate);
        }));
    }
    observers
}

fn tell(windows: &Weak<Windows>, view: isize, exposure: Exposure, rate: Option<FrameRate>) {
    let Some(windows) = windows.upgrade() else {
        return;
    };
    let watches = lock(&windows)
        .get(&view)
        .map_or_default(|followed| followed.watches.clone());
    for watch in watches {
        if exposure.should_render() {
            watch.publish_refresh_rate(rate);
        }
        if watch.publish(exposure) {
            debug!(?exposure, "region exposure changed");
        }
    }
}

/// Forget the watches of `view` that were dropped, and the window with its
/// last one.
fn drop_closed(windows: &Weak<Windows>, view: isize) {
    let Some(windows) = windows.upgrade() else {
        return;
    };
    let mut held = lock(&windows);
    let empty = held.get_mut(&view).is_some_and(|followed| {
        followed.watches.retain(|watch| !watch.is_closed());
        followed.watches.is_empty()
    });
    let ended = empty.then(|| held.remove(&view));
    drop(held);
    // The observers go once the lock is free.
    drop(ended);
}

/// A registration with the notification center, ended when dropped.
struct Observer {
    center: Retained<NSNotificationCenter>,
    token: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

// SAFETY: the token is only kept, then handed back to the notification
// center, which may be called from any thread; what it calls holds a weak
// reference and a number, both `Send`.
unsafe impl Send for Observer {}

impl Observer {
    /// Call `told` with `window` at each notice `name` of it.
    fn new(
        window: &NSWindow,
        name: &NSNotificationName,
        told: impl Fn(&NSWindow) + Send + 'static,
    ) -> Self {
        let block = RcBlock::new(move |notice: NonNull<NSNotification>| {
            // SAFETY: the center passes a notification that lives during
            // the call.
            let sender = unsafe { notice.as_ref() }.object();
            // AppKit posts these on the main thread, where a window may be
            // read; one posted elsewhere by other code is not read.
            if MainThreadMarker::new().is_none() {
                return;
            }
            if let Some(window) = sender.and_then(|sender| sender.downcast::<NSWindow>().ok()) {
                told(&window);
            }
        });
        let center = NSNotificationCenter::defaultCenter();
        // SAFETY: the object is a window, as these notices have; without a
        // queue the block runs on the thread that posts, and it is `Send`.
        let token = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(name),
                Some(window),
                None,
                &block,
            )
        };
        Self { center, token }
    }

    /// Call `told` with `window`, while it is open, at each notice `name`
    /// of the workspace.
    fn of_the_displays(
        window: &NSWindow,
        name: &NSNotificationName,
        told: impl Fn(&NSWindow) + Send + 'static,
    ) -> Self {
        let window = HeldWindow(WeakObject::from_retained(&window.retain()));
        let block = RcBlock::new(move |_: NonNull<NSNotification>| {
            if MainThreadMarker::new().is_none() {
                return;
            }
            if let Some(window) = window.load() {
                told(&window);
            }
        });
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        // SAFETY: any object may post it; without a queue the block runs on
        // the thread that posts, and it is `Send`.
        let token = unsafe {
            center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
        };
        Self { center, token }
    }
}

impl Drop for Observer {
    fn drop(&mut self) {
        // SAFETY: the token is the one the center gave for this
        // registration, removed once.
        unsafe { self.center.removeObserver(self.token.as_ref()) };
    }
}

/// A window that is not kept open, for a block that may be freed on any
/// thread.
struct HeldWindow(WeakObject<NSWindow>);

// SAFETY: the window is only loaded on the main thread, which `load`
// checks; a weak reference may be freed on any thread.
unsafe impl Send for HeldWindow {}

impl HeldWindow {
    /// The window, on the main thread and while it lives.
    fn load(&self) -> Option<Retained<NSWindow>> {
        MainThreadMarker::new()?;
        self.0.load()
    }
}
