//! A page drawn by the system's WebKit, without a window anyone sees
//! (ADR-0399).
//!
//! WebKit draws a page only while it is in a window on the desktop: the
//! page is in one without a border, far outside every display, of a
//! process that has no icon in the Dock and takes no focus. Its pictures
//! are asked for (`takeSnapshot`), their transparency kept; WebKit does
//! not say when a page changed, so each is compared with the last one, and
//! a page that stays still is looked at less often.
//!
//! What a page may not do is turned off before it loads: it opens no
//! window, download or dialog, gets no camera or microphone, and is muted.
//! It keeps nothing on the disk. It goes to `http` and `https` addresses,
//! and to the folder of the chosen file only, under a scheme of its own
//! ([`delegate`]), since WebKit lets nobody answer for `https`.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

mod delegate;
mod snapshot;

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2::{msg_send, sel, ClassType, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSWindow,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{
    ns_string, NSActivityOptions, NSDate, NSDefaultRunLoopMode, NSNumber, NSProcessInfo, NSRunLoop,
    NSString, NSURLRequest, NSURL,
};
use objc2_web_kit::{
    WKAudiovisualMediaTypes, WKInactiveSchedulingPolicy, WKUserScript, WKUserScriptInjectionTime,
    WKWebView, WKWebViewConfiguration, WKWebsiteDataStore,
};

use self::delegate::{own_address, Delegate, SCHEME};
use super::host::{PageNews, PageView};
use super::local_files::LocalFolder;
use super::policy::{style_script, Target};
use super::protocol::{HostProblem, Opening};

/// Where the window is: no arrangement of displays reaches there.
const OUTSIDE: f64 = -30_000.0;

/// The level under `NSNormalWindowLevel`, which is 0.
const UNDER_WINDOWS: isize = -1;

/// How long the system's events are waited for at once.
const EVENTS: Duration = Duration::from_millis(2);

/// How long a page stays the same before it is looked at less often.
const STILL: Duration = Duration::from_secs(2);

/// How often a still page is looked at.
const LOOK_AT_STILL: Duration = Duration::from_millis(100);

/// A picture that does not come is asked for again after this long.
const LOST: Duration = Duration::from_secs(5);

/// `_WKMediaAudioMuted`.
const MUTED: usize = 1;

/// Become a program without an icon, a menu or a focus, before a window
/// is made.
pub(super) fn prepare_process() {
    if let Some(main) = MainThreadMarker::new() {
        NSApplication::sharedApplication(main)
            .setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
    }
}

/// Open the page of `opening`, drawn from [`PageView::turn`].
///
/// # Errors
///
/// The page's address may not be opened, or its folder is not there.
pub(super) fn open(opening: &Opening) -> Result<Box<dyn PageView>, HostProblem> {
    let main = MainThreadMarker::new().ok_or(HostProblem::Failed)?;
    let target = Target::of(&opening.page).ok_or(HostProblem::Failed)?;
    let folder = match &target.folder {
        Some(folder) => Some(LocalFolder::new(Path::new(folder)).ok_or(HostProblem::NotLoaded)?),
        None => None,
    };
    let address = if folder.is_some() {
        own_address(&target.address)
    } else {
        target.address
    };
    let page = WebKitPage::new(main, opening, address, folder).ok_or(HostProblem::Failed)?;
    page.load();
    Ok(Box::new(page))
}

/// What the page's delegate and its pictures share, on the one thread of
/// the process.
#[derive(Default)]
struct Shared {
    news: RefCell<Vec<PageNews>>,
    /// Whether the page is there: it was loaded, and it is not an error.
    loaded: Cell<bool>,
    /// Grows with each document: a picture asked for before is of another.
    document: Cell<u64>,
    /// The newest picture, not looked at yet.
    picture: RefCell<Option<Vec<u8>>>,
    /// When the picture that has not come yet was asked for.
    asked: Cell<Option<Instant>>,
}

/// The page as the process's loop draws it.
struct WebKitPage {
    main: MainThreadMarker,
    address: String,
    size: (u32, u32),
    view: Retained<WKWebView>,
    window: Retained<NSWindow>,
    /// The view holds it weakly.
    _delegate: Retained<Delegate>,
    /// Keeps the system from slowing a process nobody sees.
    _activity: Retained<ProtocolObject<dyn NSObjectProtocol>>,
    shared: Rc<Shared>,
    shown: Vec<u8>,
    changed: Instant,
    looked: Instant,
}

impl WebKitPage {
    fn new(
        main: MainThreadMarker,
        opening: &Opening,
        address: String,
        folder: Option<LocalFolder>,
    ) -> Option<Self> {
        let shared = Rc::new(Shared::default());
        let delegate = Delegate::new(main, Rc::clone(&shared), folder, address.clone());
        let size = CGSize::new(f64::from(opening.width), f64::from(opening.height));
        let view = make_view(main, size, &opening.css, &delegate)?;
        let window = make_window(main, size, &view);
        let activity = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
            NSActivityOptions::UserInitiatedAllowingIdleSystemSleep
                | NSActivityOptions::LatencyCritical,
            ns_string!("Drawing a page of a scene"),
        );
        Some(Self {
            main,
            address,
            size: (opening.width, opening.height),
            view,
            window,
            _delegate: delegate,
            _activity: activity,
            shared,
            shown: Vec::new(),
            changed: Instant::now(),
            looked: Instant::now(),
        })
    }

    fn load(&self) {
        let Some(address) = NSURL::URLWithString(&NSString::from_str(&self.address)) else {
            self.shared
                .news
                .borrow_mut()
                .push(PageNews::Problem(HostProblem::NotLoaded));
            return;
        };
        // SAFETY: a plain request on the main thread, for a live view.
        unsafe {
            self.view
                .loadRequest(&NSURLRequest::requestWithURL(&address));
        }
    }

    /// Ask for a picture, unless one is on its way or the page is still.
    fn look(&mut self) {
        let shared = &self.shared;
        let waiting = shared
            .asked
            .get()
            .is_some_and(|asked| asked.elapsed() < LOST);
        let still = self.changed.elapsed() >= STILL && self.looked.elapsed() < LOOK_AT_STILL;
        if waiting || still || !shared.loaded.get() {
            return;
        }
        self.looked = Instant::now();
        snapshot::ask(self.main, &self.view, self.size, &self.shared);
    }
}

impl PageView for WebKitPage {
    fn turn(&mut self, until: Instant, rows: &mut Vec<u8>, news: &mut Vec<PageNews>) -> bool {
        self.look();
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let wait = NSDate::dateWithTimeIntervalSinceNow(left.min(EVENTS).as_secs_f64());
            // SAFETY: the mode is a constant of the system.
            unsafe {
                NSRunLoop::currentRunLoop().runMode_beforeDate(NSDefaultRunLoopMode, &wait);
            }
            if Instant::now() >= until {
                break;
            }
        }
        let told = std::mem::take(&mut *self.shared.news.borrow_mut());
        if !told.is_empty() {
            // The app shows nothing any more: the same picture counts again.
            self.shown.clear();
            self.changed = Instant::now();
        }
        news.extend(told);
        let Some(picture) = self.shared.picture.borrow_mut().take() else {
            return false;
        };
        if !self.shared.loaded.get() || picture == self.shown {
            return false;
        }
        self.changed = Instant::now();
        self.shown = picture;
        rows.clone_from(&self.shown);
        true
    }

    fn reload(&mut self) {
        if self.shared.loaded.get() {
            // SAFETY: on the main thread, for a live view.
            unsafe { self.view.reload() };
        } else {
            self.load();
        }
    }
}

impl Drop for WebKitPage {
    fn drop(&mut self) {
        // SAFETY: on the main thread, for a live view; the delegate is
        // let go of before it is freed.
        unsafe {
            self.view.stopLoading();
            self.view.setNavigationDelegate(None);
            self.view.setUIDelegate(None);
        }
        self.window.close();
    }
}

/// The view of a page of `size`, with everything a page may not do turned
/// off.
fn make_view(
    main: MainThreadMarker,
    size: CGSize,
    css: &str,
    delegate: &Retained<Delegate>,
) -> Option<Retained<WKWebView>> {
    // SAFETY: all on the main thread, with live objects; the interfaces
    // that are newer than macOS 13 or not published are asked for first.
    unsafe {
        let configuration = WKWebViewConfiguration::new(main);
        // Cookies, caches and storage in memory only.
        configuration.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(main));
        configuration.setURLSchemeHandler_forURLScheme(
            Some(ProtocolObject::from_ref(&**delegate)),
            &NSString::from_str(SCHEME),
        );
        let preferences = configuration.preferences();
        preferences.setJavaScriptCanOpenWindowsAutomatically(false);
        if preferences.respondsToSelector(sel!(setInactiveSchedulingPolicy:)) {
            preferences.setInactiveSchedulingPolicy(WKInactiveSchedulingPolicy::None);
        }
        if !css.trim().is_empty() {
            let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly(
                WKUserScript::alloc(main),
                &NSString::from_str(&style_script(css)),
                WKUserScriptInjectionTime::AtDocumentStart,
                true,
            );
            configuration.userContentController().addUserScript(&script);
        }
        let mutes = WKWebView::class().responds_to(sel!(_setPageMuted:));
        if !mutes {
            // Without a way to mute the page, what has sound does not play.
            configuration
                .setMediaTypesRequiringUserActionForPlayback(WKAudiovisualMediaTypes::Audio);
        }
        let frame = CGRect::new(CGPoint::new(0.0, 0.0), size);
        let view =
            WKWebView::initWithFrame_configuration(WKWebView::alloc(main), frame, &configuration);
        if mutes {
            let _: () = msg_send![&*view, _setPageMuted: MUTED];
        }
        // Clear wherever the page draws nothing.
        if !view.respondsToSelector(sel!(_setDrawsBackground:)) {
            return None;
        }
        let no = NSNumber::new_bool(false);
        let _: () = msg_send![&*view, setValue: &*no, forKey: ns_string!("drawsBackground")];
        if view.respondsToSelector(sel!(_setWindowOcclusionDetectionEnabled:)) {
            let _: () = msg_send![&*view, _setWindowOcclusionDetectionEnabled: false];
        }
        // One pixel of the page is one of the picture.
        if view.respondsToSelector(sel!(_setOverrideDeviceScaleFactor:)) {
            let _: () = msg_send![&*view, _setOverrideDeviceScaleFactor: 1.0_f64];
        }
        view.setNavigationDelegate(Some(ProtocolObject::from_ref(&**delegate)));
        view.setUIDelegate(Some(ProtocolObject::from_ref(&**delegate)));
        Some(view)
    }
}

/// The window that holds `view`, outside every display.
fn make_window(main: MainThreadMarker, size: CGSize, view: &WKWebView) -> Retained<NSWindow> {
    // SAFETY: on the main thread; the window is not freed when it closes,
    // since it is held here.
    let window = unsafe {
        let window = NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(main),
            CGRect::new(CGPoint::new(OUTSIDE, OUTSIDE), size),
            NSWindowStyleMask::Borderless,
            NSBackingStoreType::Buffered,
            false,
        );
        window.setReleasedWhenClosed(false);
        window
    };
    window.setIgnoresMouseEvents(true);
    window.setExcludedFromWindowsMenu(true);
    // Under every ordinary window: the lists of windows to capture, this
    // app's among them, start at the ordinary level.
    window.setLevel(UNDER_WINDOWS);
    window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    window.setContentView(Some(view));
    window.orderFrontRegardless();
    window
}
