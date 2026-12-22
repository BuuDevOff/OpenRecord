//! A page drawn by the system's WebView2 runtime, without a window
//! (ADR-0313).
//!
//! The page is hosted in a composition visual that belongs to no window
//! on screen: its parent is a message-only window, which cannot be
//! shown. Windows.Graphics.Capture takes the visual's pictures, their
//! transparency kept, and only when it changed.
//!
//! What a page may not do is turned off before it loads: it opens no
//! window, download, dialog or outside application, gets no permission
//! (camera, microphone, location, clipboard, notifications), no password
//! or form memory, no developer tools and no way to call the host, and is
//! muted. It goes to `http` and `https` addresses and to the folder of
//! the chosen file only ([`super::policy`]).

mod capture;
mod com;
mod runtime;

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;

use ::windows::core::{Result, HRESULT, PCWSTR};
use ::windows::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_PRODUCT_UNINSTALLED, E_FAIL, E_NOINTERFACE, RECT,
};
use openrecord_application::ports::browser_page::BrowserPage;

use self::capture::Visual;
use self::com::{Called, Color, Handler, Iid, Object, Slot};
use super::host::{newest_until, PageNews, PageView};
use super::policy::{local_page, may_load, style_script, LOCAL_HOST};
use super::protocol::{HostProblem, Opening};

pub(super) use self::runtime::prepare_process;

/// `COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED`: a navigation this
/// module refused, or one another replaced. The page shown stays.
const CANCELED: i32 = 14;

/// `COREWEBVIEW2_PERMISSION_STATE_DENY`.
const DENY: i32 = 2;

/// `COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_DENY_CORS`: the folder is read
/// by the page served from it only.
const DENY_CORS: i32 = 2;

/// `COREWEBVIEW2_BOUNDS_MODE_USE_RAW_PIXELS`.
const RAW_PIXELS: i32 = 0;

/// The last of `COREWEBVIEW2_PROCESS_FAILED_KIND` that ends the page: the
/// browser's process or the page's own ended, or the page does not answer.
const LAST_FATAL_FAILURE: i32 = 2;

/// Open the page of `opening`, drawn from [`WebViewPage::turn`].
///
/// # Errors
///
/// The system has no WebView2 runtime, or nothing can be drawn.
pub(super) fn open(opening: &Opening) -> std::result::Result<Box<dyn PageView>, HostProblem> {
    let target = Target::of(opening).ok_or(HostProblem::Failed)?;
    let library = runtime::library().ok_or(HostProblem::RuntimeMissing)?;
    let visual = Visual::new(opening.width, opening.height).map_err(|_| HostProblem::Failed)?;
    let page = Rc::new(Page {
        target,
        width: opening.width,
        height: opening.height,
        css: opening.css.clone(),
        visual,
        browser: RefCell::default(),
        news: RefCell::default(),
    });
    let opened = Rc::clone(&page);
    let on_environment = Handler::new(com::ON_ENVIRONMENT, move |called| {
        opened.guarded(|| opened.make_controller(called));
        Ok(())
    });
    library
        .create_environment(&opening.profile, &on_environment)
        .map_err(|error| problem_of(error.code()))?;
    Ok(Box::new(WebViewPage { page }))
}

/// Why a step of the opening that ended with `code` shows nothing. A
/// runtime too old lacks an interface asked for; one that is there but
/// refuses, such as for the rights of this process, is not said to be
/// missing.
fn problem_of(code: HRESULT) -> HostProblem {
    let missing = [
        E_NOINTERFACE,
        ERROR_FILE_NOT_FOUND.to_hresult(),
        ERROR_PRODUCT_UNINSTALLED.to_hresult(),
    ];
    if missing.contains(&code) {
        HostProblem::RuntimeMissing
    } else {
        HostProblem::Failed
    }
}

/// Where the page is, and the folder served to it for a local file.
struct Target {
    address: String,
    folder: Option<String>,
}

impl Target {
    fn of(opening: &Opening) -> Option<Self> {
        match &opening.page {
            BrowserPage::Address(address) => may_load(address, false).then(|| Self {
                address: address.clone(),
                folder: None,
            }),
            BrowserPage::File(file) => {
                let (folder, address) = local_page(Path::new(file))?;
                Some(Self {
                    address,
                    folder: Some(folder.to_str()?.to_owned()),
                })
            }
        }
    }
}

/// The browser once it is made.
#[derive(Default)]
struct Browser {
    controller: Option<Object>,
    webview: Option<Object>,
    /// Whether the last load failed: Reload then goes back to the page.
    unloaded: bool,
}

/// What the page's handlers share, on the one thread of the process.
struct Page {
    target: Target,
    width: u32,
    height: u32,
    css: String,
    visual: Visual,
    browser: RefCell<Browser>,
    news: RefCell<Vec<PageNews>>,
}

impl Page {
    fn tell(&self, news: PageNews) {
        self.news.borrow_mut().push(news);
    }

    /// Run a step of the opening; one that fails ends the process.
    fn guarded(&self, step: impl FnOnce() -> Result<()>) {
        if let Err(error) = step() {
            self.tell(PageNews::Problem(problem_of(error.code())));
        }
    }

    /// The environment is made: ask for a page without a window.
    fn make_controller(self: &Rc<Self>, called: &Called) -> Result<()> {
        called.result()?;
        let environment = called.object().ok_or(E_FAIL)?.query(com::ENVIRONMENT_3)?;
        let page = Rc::clone(self);
        let handler = Handler::new(com::ON_COMPOSITION_CONTROLLER, move |called| {
            page.guarded(|| page.set_up(called));
            Ok(())
        });
        environment.ask(
            com::ENVIRONMENT_3_CREATE_COMPOSITION_CONTROLLER,
            self.visual.parent(),
            &handler,
        )
    }

    /// The page is made: close what it may not do, then load it.
    fn set_up(self: &Rc<Self>, called: &Called) -> Result<()> {
        called.result()?;
        let composition = called
            .object()
            .ok_or(E_FAIL)?
            .query(com::COMPOSITION_CONTROLLER)?;
        let controller = composition.query(com::CONTROLLER_3)?;
        let webview = controller
            .get_object(com::CONTROLLER_GET_CORE_WEBVIEW2)?
            .query(com::WEBVIEW_8)?;
        *self.browser.borrow_mut() = Browser {
            controller: Some(controller.clone()),
            webview: Some(webview.clone()),
            unloaded: false,
        };

        // One pixel of the page is one of the picture, whatever the
        // system's scale.
        controller.put_int(com::CONTROLLER_3_PUT_BOUNDS_MODE, RAW_PIXELS)?;
        controller.put_int(com::CONTROLLER_3_PUT_SHOULD_DETECT_MONITOR_SCALE_CHANGES, 0)?;
        controller.put_double(com::CONTROLLER_3_PUT_RASTERIZATION_SCALE, 1.0)?;
        controller.put_rect(
            com::CONTROLLER_PUT_BOUNDS,
            RECT {
                left: 0,
                top: 0,
                right: i32::try_from(self.width).unwrap_or(i32::MAX),
                bottom: i32::try_from(self.height).unwrap_or(i32::MAX),
            },
        )?;
        // Clear wherever the page draws nothing.
        controller.put_color(
            com::CONTROLLER_2_PUT_DEFAULT_BACKGROUND_COLOR,
            Color::default(),
        )?;
        composition.put_object(
            com::COMPOSITION_CONTROLLER_PUT_ROOT_VISUAL_TARGET,
            self.visual.page(),
        )?;

        self.restrict(&webview)?;
        self.watch(&webview)?;
        if let Some(folder) = &self.target.folder {
            webview.map_folder(LOCAL_HOST, folder, DENY_CORS)?;
        }
        controller.put_int(com::CONTROLLER_PUT_IS_VISIBLE, 1)?;
        if self.css.trim().is_empty() {
            return self.load(&webview);
        }
        // The script counts from the page loaded after it was taken.
        let page = Rc::clone(self);
        let loading = webview.clone();
        let handler = Handler::new(com::ON_SCRIPT_ADDED, move |_| {
            page.guarded(|| page.load(&loading));
            Ok(())
        });
        let script = com::wide(&style_script(&self.css));
        webview.ask(
            com::WEBVIEW_ADD_SCRIPT_ON_DOCUMENT_CREATED,
            PCWSTR(script.as_ptr()),
            &handler,
        )
    }

    fn load(&self, webview: &Object) -> Result<()> {
        webview.say(com::WEBVIEW_NAVIGATE, &self.target.address)
    }

    /// Turn off what a page drawn for a scene has no use for, and refuse
    /// what it asks.
    fn restrict(&self, webview: &Object) -> Result<()> {
        let settings = webview
            .get_object(com::WEBVIEW_GET_SETTINGS)?
            .query(com::SETTINGS_4)?;
        for switch in com::SETTINGS_TURNED_OFF {
            settings.put_int(switch, 0)?;
        }
        webview.put_int(com::WEBVIEW_8_PUT_IS_MUTED, 1)?;

        let local = self.target.folder.is_some();
        let guard = move |called: &Called| {
            let Some(asked) = called.object() else {
                return Ok(());
            };
            let target = asked.get_text(com::NAVIGATION_STARTING_GET_URI)?;
            if may_load(&target, local) {
                Ok(())
            } else {
                asked.put_int(com::NAVIGATION_STARTING_PUT_CANCEL, 1)
            }
        };
        on(
            webview,
            com::WEBVIEW_ADD_NAVIGATION_STARTING,
            com::ON_NAVIGATION_STARTING,
            guard,
        )?;
        on(
            webview,
            com::WEBVIEW_ADD_FRAME_NAVIGATION_STARTING,
            com::ON_FRAME_NAVIGATION_STARTING,
            guard,
        )?;
        // Said to be handled, with no window given: none opens.
        on(
            webview,
            com::WEBVIEW_ADD_NEW_WINDOW_REQUESTED,
            com::ON_NEW_WINDOW,
            answer(&[(com::NEW_WINDOW_PUT_HANDLED, 1)]),
        )?;
        on(
            webview,
            com::WEBVIEW_ADD_PERMISSION_REQUESTED,
            com::ON_PERMISSION,
            answer(&[(com::PERMISSION_PUT_STATE, DENY)]),
        )?;
        on(
            webview,
            com::WEBVIEW_4_ADD_DOWNLOAD_STARTING,
            com::ON_DOWNLOAD,
            answer(&[
                (com::DOWNLOAD_PUT_CANCEL, 1),
                (com::DOWNLOAD_PUT_HANDLED, 1),
            ]),
        )?;
        on(
            webview,
            com::WEBVIEW_5_ADD_CLIENT_CERTIFICATE_REQUESTED,
            com::ON_CLIENT_CERTIFICATE,
            answer(&[(com::CERTIFICATE_PUT_CANCEL, 1)]),
        )?;
        // Newer than the rest: a runtime without one of these asks nobody
        // either, as nothing of its own window can be shown.
        if let Ok(newer) = webview.query(com::WEBVIEW_10) {
            on(
                &newer,
                com::WEBVIEW_10_ADD_BASIC_AUTHENTICATION_REQUESTED,
                com::ON_BASIC_AUTHENTICATION,
                answer(&[(com::AUTHENTICATION_PUT_CANCEL, 1)]),
            )?;
        }
        if let Ok(newer) = webview.query(com::WEBVIEW_18) {
            on(
                &newer,
                com::WEBVIEW_18_ADD_LAUNCHING_EXTERNAL_URI_SCHEME,
                com::ON_EXTERNAL_SCHEME,
                answer(&[(com::EXTERNAL_SCHEME_PUT_CANCEL, 1)]),
            )?;
        }
        Ok(())
    }

    /// Hear whether the page loads, and when its processes end.
    fn watch(self: &Rc<Self>, webview: &Object) -> Result<()> {
        let page = Rc::clone(self);
        on(
            webview,
            com::WEBVIEW_ADD_NAVIGATION_COMPLETED,
            com::ON_NAVIGATION_COMPLETED,
            move |called| {
                let Some(ended) = called.object() else {
                    return Ok(());
                };
                let loaded = ended.get_int(com::NAVIGATION_COMPLETED_GET_IS_SUCCESS)? != 0;
                if !loaded
                    && ended.get_int(com::NAVIGATION_COMPLETED_GET_WEB_ERROR_STATUS)? == CANCELED
                {
                    return Ok(());
                }
                page.browser.borrow_mut().unloaded = !loaded;
                page.tell(if loaded {
                    PageNews::Loaded
                } else {
                    PageNews::Problem(HostProblem::NotLoaded)
                });
                Ok(())
            },
        )?;
        let page = Rc::clone(self);
        on(
            webview,
            com::WEBVIEW_ADD_PROCESS_FAILED,
            com::ON_PROCESS_FAILED,
            move |called| {
                let fatal = match called.object() {
                    Some(failed) => {
                        failed.get_int(com::PROCESS_FAILED_GET_KIND)? <= LAST_FATAL_FAILURE
                    }
                    None => true,
                };
                if fatal {
                    page.tell(PageNews::Ended);
                }
                Ok(())
            },
        )
    }
}

/// Run `invoke` at each event of `slot`, for as long as the page is open.
fn on(
    object: &Object,
    slot: Slot,
    handler: Iid,
    invoke: impl Fn(&Called) -> Result<()> + 'static,
) -> Result<()> {
    object.listen(slot, &Handler::new(handler, invoke))
}

/// Answer an event by setting these properties of its arguments.
fn answer(properties: &'static [(Slot, i32)]) -> impl Fn(&Called) -> Result<()> + 'static {
    move |called| {
        let Some(asked) = called.object() else {
            return Ok(());
        };
        properties
            .iter()
            .try_for_each(|(slot, value)| asked.put_int(*slot, *value))
    }
}

/// The page as the process's loop draws it.
struct WebViewPage {
    page: Rc<Page>,
}

impl PageView for WebViewPage {
    fn turn(&mut self, until: Instant, rows: &mut Vec<u8>, news: &mut Vec<PageNews>) -> bool {
        let visual = &self.page.visual;
        let newest = newest_until(until, runtime::run_messages, || visual.next());
        news.append(&mut self.page.news.borrow_mut());
        let Some(frame) = newest else {
            return false;
        };
        let read = visual.read(&frame, rows);
        if read.is_err() {
            // The graphics device is lost: a new process opens another.
            news.push(PageNews::Ended);
        }
        read.is_ok()
    }

    fn reload(&mut self) {
        let (webview, unloaded) = {
            let browser = self.page.browser.borrow();
            (browser.webview.clone(), browser.unloaded)
        };
        // Not made yet: it is about to load anyway.
        let Some(webview) = webview else {
            return;
        };
        let asked = if unloaded {
            self.page.load(&webview)
        } else {
            webview.act(com::WEBVIEW_RELOAD)
        };
        if asked.is_err() {
            self.page.tell(PageNews::Ended);
        }
    }
}

impl Drop for WebViewPage {
    fn drop(&mut self) {
        // Lets go of the handlers, which hold the page, too.
        let browser = std::mem::take(&mut *self.page.browser.borrow_mut());
        if let Some(controller) = browser.controller {
            let _ = controller.act(com::CONTROLLER_CLOSE);
        }
    }
}

#[cfg(test)]
mod tests {
    use ::windows::Win32::Foundation::E_ACCESSDENIED;

    use super::*;

    #[test]
    fn only_a_runtime_that_is_not_there_is_said_to_be_missing() {
        for code in [
            E_NOINTERFACE,
            ERROR_FILE_NOT_FOUND.to_hresult(),
            ERROR_PRODUCT_UNINSTALLED.to_hresult(),
        ] {
            assert_eq!(problem_of(code), HostProblem::RuntimeMissing, "{code:?}");
        }
        for code in [E_ACCESSDENIED, E_FAIL] {
            assert_eq!(problem_of(code), HostProblem::Failed, "{code:?}");
        }
    }
}
