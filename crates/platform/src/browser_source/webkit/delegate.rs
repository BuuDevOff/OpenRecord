//! What WebKit asks about a page: where it may go, whether it loaded, and
//! the files of its folder (ADR-0399).

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use block2::DynBlock;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{
    define_class, msg_send, sel, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly,
};
use objc2_foundation::{
    ns_string, NSData, NSDictionary, NSError, NSHTTPURLResponse, NSObject, NSObjectProtocol,
    NSString, NSURLAuthenticationChallenge, NSURLAuthenticationMethodServerTrust, NSURLCredential,
    NSURLErrorCancelled, NSURLErrorDomain, NSURLErrorFileDoesNotExist, NSURLRequest,
    NSURLSessionAuthChallengeDisposition,
};
use objc2_web_kit::{
    WKFrameInfo, WKMediaCaptureType, WKNavigation, WKNavigationAction, WKNavigationActionPolicy,
    WKNavigationDelegate, WKNavigationResponse, WKNavigationResponsePolicy, WKPermissionDecision,
    WKSecurityOrigin, WKUIDelegate, WKURLSchemeHandler, WKURLSchemeTask, WKWebView,
};

use super::Shared;
use crate::browser_source::host::PageNews;
use crate::browser_source::local_files::{path_of, LocalFolder};
use crate::browser_source::policy::may_load;
use crate::browser_source::protocol::HostProblem;

/// The scheme the folder of a local page is served under, to that page
/// alone: WebKit lets nobody answer for `https`.
pub(super) const SCHEME: &str = "openrecord-page";

/// The start of every address of the folder.
const FOLDER: &str = "openrecord-page://page/";

/// `WebKitErrorDomain`, and its code for a load the policy stopped.
const WEBKIT_ERRORS: &str = "WebKitErrorDomain";
const STOPPED_BY_POLICY: isize = 102;

/// The address of the local page `address` names under the reserved name.
pub(super) fn own_address(address: &str) -> String {
    format!("{FOLDER}{}", path_of(address).trim_start_matches('/'))
}

/// Whether the page, or a frame in it, may go to `target`. `own`: it is
/// asked by a document of the folder, or by the app.
fn may_go(target: &str, own: bool) -> bool {
    may_load(target, false) || (own && target.starts_with(FOLDER))
}

/// How long after WebKit asked to go somewhere it may ask for the file.
const GOING: Duration = Duration::from_secs(5);

pub(super) struct Kept {
    shared: Rc<Shared>,
    folder: Option<LocalFolder>,
    /// The addresses of the folder a document was allowed to go to, whose
    /// files WebKit asks for next.
    going: RefCell<Vec<(String, Instant)>>,
    /// The address the app loads.
    page: String,
}

define_class!(
    // SAFETY: NSObject has no rule for its subclasses, and this one has no
    // Drop of its own.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "OpenRecordPageDelegate"]
    #[ivars = Kept]
    pub(super) struct Delegate;

    // SAFETY: the protocol has no rule to keep.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: the methods have the types the protocol says, and each
    // decision is given exactly once.
    unsafe impl WKNavigationDelegate for Delegate {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide_action(
            &self,
            _view: &WKWebView,
            action: &WKNavigationAction,
            decide: &DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            decide.call((if self.lets_go(action) {
                WKNavigationActionPolicy::Allow
            } else {
                WKNavigationActionPolicy::Cancel
            },));
        }

        #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
        fn decide_response(
            &self,
            _view: &WKWebView,
            response: &WKNavigationResponse,
            decide: &DynBlock<dyn Fn(WKNavigationResponsePolicy)>,
        ) {
            decide.call((if self.lets_in(response) {
                WKNavigationResponsePolicy::Allow
            } else {
                WKNavigationResponsePolicy::Cancel
            },));
        }

        #[unsafe(method(webView:didCommitNavigation:))]
        fn committed(&self, _view: &WKWebView, _navigation: Option<&WKNavigation>) {
            let shared = &self.ivars().shared;
            // An answer that is an error was stopped before it came here.
            shared.document.set(shared.document.get() + 1);
            shared.picture.borrow_mut().take();
            shared.asked.set(None);
            shared.loaded.set(true);
            shared.news.borrow_mut().push(PageNews::Loaded);
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn did_not_start(
            &self,
            _view: &WKWebView,
            _navigation: Option<&WKNavigation>,
            error: &NSError,
        ) {
            if !was_stopped(error) {
                self.not_loaded();
            }
        }

        #[unsafe(method(webView:didReceiveAuthenticationChallenge:completionHandler:))]
        fn challenged(
            &self,
            _view: &WKWebView,
            challenge: &NSURLAuthenticationChallenge,
            answer: &DynBlock<dyn Fn(NSURLSessionAuthChallengeDisposition, *mut NSURLCredential)>,
        ) {
            let method = challenge.protectionSpace().authenticationMethod();
            // SAFETY: a constant of the system.
            let certificate = &*method == unsafe { NSURLAuthenticationMethodServerTrust };
            // The certificate of a site is checked as everywhere on this
            // Mac; nobody is asked for a name, a password or a key.
            let answered = if certificate {
                NSURLSessionAuthChallengeDisposition::PerformDefaultHandling
            } else {
                NSURLSessionAuthChallengeDisposition::RejectProtectionSpace
            };
            answer.call((answered, std::ptr::null_mut()));
        }

        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn ended(&self, _view: &WKWebView) {
            self.ivars().shared.news.borrow_mut().push(PageNews::Ended);
        }
    }

    // SAFETY: the method has the types the protocol says, and the decision
    // is given exactly once. Without the others, WebKit opens no window and
    // no panel, and answers every dialog as closed.
    unsafe impl WKUIDelegate for Delegate {
        #[unsafe(method(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:))]
        fn camera_asked(
            &self,
            _view: &WKWebView,
            _origin: &WKSecurityOrigin,
            _frame: &WKFrameInfo,
            _kind: WKMediaCaptureType,
            decide: &DynBlock<dyn Fn(WKPermissionDecision)>,
        ) {
            decide.call((WKPermissionDecision::Deny,));
        }
    }

    // SAFETY: the methods have the types the protocol says; a task is
    // answered whole before `start` returns, so it is never answered once
    // stopped.
    unsafe impl WKURLSchemeHandler for Delegate {
        #[unsafe(method(webView:startURLSchemeTask:))]
        fn start(&self, _view: &WKWebView, task: &ProtocolObject<dyn WKURLSchemeTask>) {
            self.serve(task);
        }

        #[unsafe(method(webView:stopURLSchemeTask:))]
        fn stop(&self, _view: &WKWebView, _task: &ProtocolObject<dyn WKURLSchemeTask>) {}
    }
);

impl Delegate {
    pub(super) fn new(
        main: MainThreadMarker,
        shared: Rc<Shared>,
        folder: Option<LocalFolder>,
        page: String,
    ) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(Kept {
            shared,
            folder,
            going: RefCell::default(),
            page,
        });
        // SAFETY: NSObject's own initialiser.
        unsafe { msg_send![super(this), init] }
    }

    fn lets_go(&self, action: &WKNavigationAction) -> bool {
        // SAFETY: plain getters of live objects, on the main thread.
        let (request, frame, from) = unsafe {
            (
                action.request(),
                action.targetFrame(),
                action
                    .sourceFrame()
                    .map_or_default(|frame| frame.securityOrigin().protocol().to_string()),
            )
        };
        // A new window has no frame yet: it is not opened.
        let Some(frame) = frame else {
            return false;
        };
        let address = address_of(&request);
        // What the app loads itself comes from no document, and is the page.
        // SAFETY: a plain getter of a live object, on the main thread.
        let by_app =
            from.is_empty() && address == self.ivars().page && unsafe { frame.isMainFrame() };
        let own = self.ivars().folder.is_some() && (by_app || from == SCHEME);
        let goes = may_go(&address, own);
        if goes && address.starts_with(FOLDER) {
            self.ivars()
                .going
                .borrow_mut()
                .push((address, Instant::now()));
        }
        goes
    }

    fn lets_in(&self, response: &WKNavigationResponse) -> bool {
        // SAFETY: plain getters of a live object, on the main thread.
        let (shown, page, answer) = unsafe {
            (
                response.canShowMIMEType(),
                response.isForMainFrame(),
                response.response(),
            )
        };
        let status = answer
            .downcast_ref::<NSHTTPURLResponse>()
            .map_or(200, NSHTTPURLResponse::statusCode);
        if page && status >= 400 {
            // Its own words are not shown in a scene.
            self.not_loaded();
            return false;
        }
        // What cannot be shown would be downloaded.
        shown
    }

    fn not_loaded(&self) {
        let shared = &self.ivars().shared;
        shared.loaded.set(false);
        shared
            .news
            .borrow_mut()
            .push(PageNews::Problem(HostProblem::NotLoaded));
    }

    /// Whether the folder may answer `task`, asked for `address`: to go
    /// there was allowed, or a document of the folder asks. WebKit hands
    /// over what any frame asks for, those of other sites included.
    fn answers(&self, task: &ProtocolObject<dyn WKURLSchemeTask>, address: &str) -> bool {
        if !address.starts_with(FOLDER) {
            return false;
        }
        let mut going = self.ivars().going.borrow_mut();
        going.retain(|(_, since)| since.elapsed() < GOING);
        if let Some(at) = going.iter().position(|(going, _)| going == address) {
            going.swap_remove(at);
            return true;
        }
        // Not published: without it, nobody but the page itself is told
        // apart, and the folder stays closed.
        if !task.respondsToSelector(sel!(_frame)) {
            return false;
        }
        // SAFETY: the task has the property, a `WKFrameInfo` or nothing,
        // read on the main thread.
        let frame: Option<Retained<WKFrameInfo>> = unsafe { msg_send![task, _frame] };
        // SAFETY: plain getters of a live object, on the main thread.
        frame
            .is_some_and(|frame| unsafe { frame.securityOrigin().protocol() }.to_string() == SCHEME)
    }

    fn serve(&self, task: &ProtocolObject<dyn WKURLSchemeTask>) {
        // SAFETY: a live task, on the main thread, answered in the order
        // WebKit asks for: a response, the data, the end.
        unsafe {
            let request = task.request();
            let Some(url) = request.URL() else {
                return;
            };
            let address = address_of(&request);
            let range = request.valueForHTTPHeaderField(ns_string!("Range"));
            let range = range.map(|range| range.to_string());
            let file = self
                .ivars()
                .folder
                .as_ref()
                .filter(|_| self.answers(task, &address))
                .and_then(|folder| folder.read(path_of(&address), range.as_deref()));
            // What is refused and what is not there look the same.
            let Some(file) = file else {
                task.didFailWithError(&NSError::errorWithDomain_code_userInfo(
                    NSURLErrorDomain,
                    NSURLErrorFileDoesNotExist,
                    None,
                ));
                return;
            };
            let length = file.bytes.len().to_string();
            let mut names = vec![
                ns_string!("Content-Type"),
                ns_string!("Content-Length"),
                ns_string!("Accept-Ranges"),
                ns_string!("Cache-Control"),
            ];
            let mut values = vec![
                NSString::from_str(file.mime),
                NSString::from_str(&length),
                NSString::from_str("bytes"),
                NSString::from_str("no-store"),
            ];
            if let Some(part) = &file.range {
                names.push(ns_string!("Content-Range"));
                values.push(NSString::from_str(part));
            }
            let response = NSHTTPURLResponse::initWithURL_statusCode_HTTPVersion_headerFields(
                NSHTTPURLResponse::alloc(),
                &url,
                isize::try_from(file.status()).unwrap_or(200),
                Some(ns_string!("HTTP/1.1")),
                Some(&NSDictionary::from_retained_objects(&names, &values)),
            );
            if let Some(response) = response {
                task.didReceiveResponse(&response);
            }
            task.didReceiveData(&NSData::with_bytes(&file.bytes));
            task.didFinish();
        }
    }
}

/// The address of `request`; empty when it has none.
fn address_of(request: &NSURLRequest) -> String {
    request
        .URL()
        .and_then(|url| url.absoluteString())
        .map_or_else(String::new, |address| address.to_string())
}

/// Whether a load ended because it was stopped, here or for another one:
/// the page shown stays.
fn was_stopped(error: &NSError) -> bool {
    let (domain, code) = (error.domain(), error.code());
    // SAFETY: a constant of the system.
    let cancelled = &*domain == unsafe { NSURLErrorDomain } && code == NSURLErrorCancelled;
    cancelled || (domain.to_string() == WEBKIT_ERRORS && code == STOPPED_BY_POLICY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_page_of_the_folder_goes_into_it() {
        let page = own_address("https://openrecord-page.example/a%20b.html");
        assert_eq!(page, "openrecord-page://page/a%20b.html");
        assert!(may_go(&page, true));
        assert!(!may_go(&page, false));
        for (target, own) in [
            ("openrecord-page://other/", true),
            ("https://openrecord-page.example/", true),
            ("file:///etc/passwd", true),
            ("data:text/html,x", false),
        ] {
            assert!(!may_go(target, own), "{target}");
        }
        assert!(may_go("https://a.example/", false));
        assert!(may_go("about:blank", false));
    }
}
