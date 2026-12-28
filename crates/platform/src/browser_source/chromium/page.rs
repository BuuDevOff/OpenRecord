//! A page from the start of its browser to its pictures, as a machine
//! that never waits: each message of the browser moves it one step, and a
//! turn ends in time whatever the browser does.
//!
//! The page is asked for only once every restriction is acknowledged. A
//! browser that refuses one, ends or does not get there in time is given
//! up for the next one of the computer.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::find::{Kind, Program};
use super::picture::{alpha_of_half_blue, decode, Alpha};
use super::pipe::{Browser, Message};
use super::requests::Asked;
use super::Place;
use crate::browser_source::host::{PageNews, PageView};
use crate::browser_source::local_files::LocalFolder;
use crate::browser_source::policy::{style_script, Target, LOCAL_HOST};
use crate::browser_source::protocol::{HostProblem, Opening};

/// How long a browser has to be ready for the page.
const START: Duration = Duration::from_secs(30);

/// How long a picture of the blank page is waited for.
const BLANK: Duration = Duration::from_secs(2);

/// Pause before the browser's first page is looked for again.
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// How long after its last picture a page is taken once more. The browser
/// drops the pictures that come while the ones before are not acknowledged
/// and does not send the last one again: without this, a page would stay on
/// the middle of a movement.
const SETTLE: Duration = Duration::from_millis(120);

/// Half-transparent blue, to learn how the browser writes transparency.
const HALF_BLUE: (u8, f64) = (255, 0.5);

/// Nothing at all.
const CLEAR: (u8, f64) = (0, 0.0);

/// What a browser started for a page is told, besides its folder and size.
const FLAGS: [&str; 24] = [
    "--headless=new",
    "--remote-debugging-pipe",
    "--block-new-web-contents",
    "--deny-permission-prompts",
    "--disable-background-networking",
    "--disable-breakpad",
    "--disable-client-side-phishing-detection",
    "--disable-component-extensions-with-background-pages",
    "--disable-component-update",
    "--disable-crash-reporter",
    "--disable-default-apps",
    "--disable-domain-reliability",
    "--disable-extensions",
    "--disable-features=Translate,MediaRouter,OptimizationHints",
    "--disable-sync",
    "--force-color-profile=srgb",
    "--hide-scrollbars",
    "--metrics-recording-only",
    "--mute-audio",
    "--no-default-browser-check",
    "--no-first-run",
    "--no-pings",
    "--password-store=basic",
    "--disable-search-engine-choice-screen",
];

/// How far a browser is.
#[derive(Debug, PartialEq, Eq)]
enum Stage {
    /// It starts; the number of the question asked, or when to ask again.
    Looking(Result<u64, Instant>),
    /// Its page was found: the number of the question that joins it.
    Joining(u64),
    /// What has not been acknowledged yet.
    SettingUp(Vec<u64>),
    /// The blank page is half blue, until this time at most.
    Blue(Instant),
    /// The blank page is clear, until this time at most.
    Clear(Instant),
    /// The page was asked for.
    Open,
}

/// A picture not looked at yet.
struct Newest {
    data: String,
    alpha: Alpha,
    /// Whether the browser sent it because the page changed.
    cast: bool,
}

/// What was asked for by the app.
struct Wanted {
    target: Target,
    folder: Option<LocalFolder>,
    css: String,
    size: (u32, u32),
    /// The folder of the page's process.
    place: PathBuf,
}

/// The browser in use, and what it told.
struct Running {
    browser: Browser,
    place: Place,
    stage: Stage,
    since: Instant,
    /// The page's session.
    session: String,
    /// The page's own frame, not one in it.
    frame: String,
    /// How it writes the transparency of its pictures, once it is known.
    alpha: Option<Alpha>,
    /// Pictures to acknowledge.
    unacknowledged: VecDeque<u64>,
    newest: Option<Newest>,
    /// The last picture the browser sent, as it sent it.
    cast: String,
    /// The number of the question for one more picture.
    shot: Option<u64>,
    settle: Option<Instant>,
    /// The status of the page being loaded.
    status: Option<u16>,
    /// Whether the page is there: it was loaded, and it is not an error.
    loaded: bool,
}

/// The page as the process's loop draws it.
pub(super) struct ChromiumPage {
    wanted: Wanted,
    /// The browsers not tried yet.
    programs: VecDeque<Program>,
    running: Option<Running>,
    /// The rows last given.
    shown: Vec<u8>,
    /// Where the next ones are read.
    fresh: Vec<u8>,
}

impl ChromiumPage {
    /// Start the first of `programs` that can be.
    pub(super) fn new(
        opening: &Opening,
        target: Target,
        programs: VecDeque<Program>,
    ) -> Result<Self, HostProblem> {
        let folder = match &target.folder {
            Some(folder) => {
                Some(LocalFolder::new(Path::new(folder)).ok_or(HostProblem::NotLoaded)?)
            }
            None => None,
        };
        let mut page = Self {
            wanted: Wanted {
                target,
                folder,
                css: opening.css.clone(),
                size: (opening.width, opening.height),
                place: PathBuf::from(&opening.profile),
            },
            programs,
            running: None,
            shown: Vec::new(),
            fresh: Vec::new(),
        };
        if page.start_next() {
            Ok(page)
        } else {
            Err(HostProblem::Failed)
        }
    }

    /// End the browser in use and start the next one; `false` when there
    /// is none left.
    fn start_next(&mut self) -> bool {
        self.end();
        while let Some(program) = self.programs.pop_front() {
            if let Some(running) = Running::start(&program, &self.wanted) {
                self.running = Some(running);
                return true;
            }
        }
        false
    }

    fn end(&mut self) {
        if let Some(Running { browser, place, .. }) = self.running.take() {
            drop(browser);
            place.leave();
        }
    }

    /// The browser ended, or is of no use.
    fn give_up(&mut self, news: &mut Vec<PageNews>) {
        let opened = self
            .running
            .as_ref()
            .is_some_and(|running| running.stage == Stage::Open);
        if opened {
            // A new process starts it again.
            self.end();
            news.push(PageNews::Ended);
        } else if !self.start_next() {
            news.push(PageNews::Problem(HostProblem::Failed));
        }
    }

    /// Read the newest picture; whether the page changed.
    fn look(&mut self, rows: &mut Vec<u8>) -> bool {
        let Some(running) = &mut self.running else {
            return false;
        };
        let Some(newest) = running.newest.take() else {
            return false;
        };
        if !running.loaded || (newest.cast && newest.data == running.cast) {
            return false;
        }
        if !decode(
            &newest.data,
            self.wanted.size,
            newest.alpha,
            &mut self.fresh,
        ) {
            return false;
        }
        if newest.cast {
            running.cast = newest.data;
            running.settle = Some(Instant::now() + SETTLE);
        }
        if self.fresh == self.shown {
            return false;
        }
        std::mem::swap(&mut self.fresh, &mut self.shown);
        rows.clone_from(&self.shown);
        true
    }
}

impl PageView for ChromiumPage {
    fn turn(&mut self, until: Instant, rows: &mut Vec<u8>, news: &mut Vec<PageNews>) -> bool {
        while let Some(running) = &mut self.running {
            let step = match running
                .browser
                .inbox
                .recv_timeout(until.saturating_duration_since(Instant::now()))
            {
                Ok(message) => running.hear(&message, &self.wanted, news),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => None,
            };
            if step.is_none() {
                self.give_up(news);
            }
            // A page that keeps talking does not hold the turn.
            if Instant::now() >= until {
                break;
            }
        }
        if let Some(running) = &mut self.running {
            if running.pass_time(&self.wanted).is_none() {
                self.give_up(news);
            }
        }
        if news
            .iter()
            .any(|news| matches!(news, PageNews::Problem(_) | PageNews::Loaded))
        {
            // The app shows nothing any more: the same picture counts again.
            self.shown.clear();
        }
        let changed = self.look(rows);
        if let Some(running) = &mut self.running {
            running.acknowledge();
        }
        changed
    }

    fn reload(&mut self) {
        let Some(running) = &mut self.running else {
            return;
        };
        // Not there yet: it is about to load anyway.
        if running.stage != Stage::Open {
            return;
        }
        if running.loaded {
            running.tell("Page.reload", &json!({}));
        } else {
            running.navigate(&self.wanted);
        }
    }
}

impl Drop for ChromiumPage {
    fn drop(&mut self) {
        self.end();
    }
}

/// A step of the page; `None` when the browser is of no use any more.
type Step = Option<()>;

impl Running {
    fn start(program: &Program, wanted: &Wanted) -> Option<Self> {
        let place = Place::of(program, &wanted.place)?;
        let mut flags: Vec<String> = FLAGS.iter().map(|flag| (*flag).to_owned()).collect();
        flags.push(format!("--user-data-dir={}", place.profile.to_str()?));
        flags.push(format!("--window-size={},{}", wanted.size.0, wanted.size.1));
        flags.push("about:blank".to_owned());
        let started = match program.kind {
            Kind::Plain => &wanted.place,
            Kind::Snap => &place.profile,
        };
        let Ok(browser) = Browser::start(program, &flags, started, &place.variables) else {
            place.leave();
            return None;
        };
        Some(Self {
            browser,
            place,
            stage: Stage::Looking(Err(Instant::now())),
            since: Instant::now(),
            session: String::new(),
            frame: String::new(),
            alpha: None,
            unacknowledged: VecDeque::new(),
            newest: None,
            cast: String::new(),
            shot: None,
            settle: None,
            status: None,
            loaded: false,
        })
    }

    /// Give a command to the page.
    fn tell(&mut self, method: &str, params: &Value) -> u64 {
        self.browser.ask(&self.session, method, params)
    }

    fn navigate(&mut self, wanted: &Wanted) {
        self.tell("Page.navigate", &json!({ "url": wanted.target.address }));
    }

    fn colour(&mut self, (blue, alpha): (u8, f64)) -> u64 {
        self.tell(
            "Emulation.setDefaultBackgroundColorOverride",
            &json!({ "color": { "r": 0, "g": 0, "b": blue, "a": alpha } }),
        )
    }

    /// What does not come from a message: what is overdue.
    fn pass_time(&mut self, wanted: &Wanted) -> Step {
        let now = Instant::now();
        match self.stage {
            Stage::Open => {
                if self.shot.is_none() && self.settle.is_some_and(|settle| now >= settle) {
                    self.settle = None;
                    self.shot = Some(self.tell(
                        "Page.captureScreenshot",
                        &json!({ "format": "png", "optimizeForSpeed": true }),
                    ));
                }
                return Some(());
            }
            Stage::Looking(Err(again)) if now >= again => {
                let asked = self.browser.ask("", "Target.getTargets", &json!({}));
                self.stage = Stage::Looking(Ok(asked));
            }
            // A browser that sends no picture of a blank page may still
            // send those of a page.
            Stage::Blue(until) if now >= until => self.clear(),
            Stage::Clear(until) if now >= until => self.open(wanted),
            _ => {}
        }
        (self.since.elapsed() < START).then_some(())
    }

    fn hear(&mut self, message: &Message, wanted: &Wanted, news: &mut Vec<PageNews>) -> Step {
        if let Some(number) = message.answers {
            return self.answered(number, message, wanted);
        }
        let own = message.session == self.session && !self.session.is_empty();
        match message.event.as_str() {
            "Fetch.requestPaused" => self.requested(message, own, wanted),
            "Fetch.authRequired" => {
                self.browser.ask(
                    &message.session,
                    "Fetch.continueWithAuth",
                    &json!({
                        "requestId": message.text("/requestId"),
                        "authChallengeResponse": { "response": "CancelAuth" },
                    }),
                );
            }
            "Target.attachedToTarget" if !message.session.is_empty() => self.joined(message),
            "Page.javascriptDialogOpening" => {
                // Leaving is not refused: Reload would do nothing.
                let accept = message.text("/type") == "beforeunload";
                self.browser.ask(
                    &message.session,
                    "Page.handleJavaScriptDialog",
                    &json!({ "accept": accept }),
                );
            }
            "Page.screencastFrame" if own => self.painted(message, wanted),
            "Page.frameNavigated" if own => self.arrived(message, news),
            "Inspector.targetCrashed" if own => return None,
            "Target.detachedFromTarget" if message.text("/sessionId") == self.session => {
                return None
            }
            _ => {}
        }
        Some(())
    }

    fn answered(&mut self, number: u64, message: &Message, wanted: &Wanted) -> Step {
        if self.shot == Some(number) {
            self.shot = None;
            // A picture sent since is newer.
            if !message.refused && self.newest.is_none() {
                self.newest = Some(Newest {
                    data: message.text("/data").to_owned(),
                    alpha: Alpha::Straight,
                    cast: false,
                });
            }
            return Some(());
        }
        match &mut self.stage {
            Stage::Looking(Ok(asked)) if *asked == number => {
                let page = message
                    .body
                    .pointer("/targetInfos")
                    .and_then(Value::as_array)
                    .and_then(|targets| targets.iter().find(|target| target["type"] == "page"))
                    .and_then(|page| page["targetId"].as_str());
                self.stage = if let Some(page) = page {
                    page.clone_into(&mut self.frame);
                    let join = json!({ "targetId": page, "flatten": true });
                    Stage::Joining(self.browser.ask("", "Target.attachToTarget", &join))
                } else {
                    Stage::Looking(Err(Instant::now() + LOOK_AGAIN))
                };
            }
            Stage::Joining(asked) if *asked == number => {
                if message.refused {
                    return None;
                }
                message.text("/sessionId").clone_into(&mut self.session);
                self.stage = Stage::SettingUp(self.set_up(wanted));
            }
            Stage::SettingUp(waiting) if waiting.contains(&number) => {
                // A page is never shown without one of its restrictions.
                if message.refused {
                    return None;
                }
                waiting.retain(|waited| *waited != number);
                if waiting.is_empty() {
                    if self.alpha.is_some() {
                        self.clear();
                    } else {
                        self.stage = Stage::Blue(Instant::now() + BLANK);
                    }
                }
            }
            _ => {}
        }
        Some(())
    }

    /// Close what the page may not do, and ask for its pictures.
    fn set_up(&mut self, wanted: &Wanted) -> Vec<u64> {
        let (width, height) = wanted.size;
        let mut asked = vec![
            self.browser.ask(
                "",
                "Browser.setDownloadBehavior",
                &json!({ "behavior": "deny" }),
            ),
            // No permission is granted, and every other one is refused.
            self.browser.ask(
                "",
                "Browser.grantPermissions",
                &json!({ "permissions": [] }),
            ),
            self.tell("Page.enable", &json!({})),
            self.tell("Inspector.enable", &json!({})),
            self.tell(
                "Emulation.setDeviceMetricsOverride",
                &json!({
                    "width": width, "height": height, "deviceScaleFactor": 1, "mobile": false,
                }),
            ),
            self.colour(HALF_BLUE),
        ];
        if wanted.folder.is_some() {
            // The user's own file may speak to the programs of this
            // computer, as overlays made for them do; a site may not, nor
            // a frame of one. Each version of the browser knows some of
            // the names, and one without them does not ask.
            for name in ["local-network-access", "local-network", "loopback-network"] {
                self.browser.ask(
                    "",
                    "Browser.setPermission",
                    &json!({
                        "permission": { "name": name },
                        "setting": "granted",
                        "origin": format!("https://{LOCAL_HOST}"),
                    }),
                );
            }
        }
        let session = self.session.clone();
        asked.extend(self.guard(&session));
        if !wanted.css.trim().is_empty() {
            asked.push(self.tell(
                "Page.addScriptToEvaluateOnNewDocument",
                &json!({ "source": style_script(&wanted.css) }),
            ));
        }
        asked.push(self.tell("Page.startScreencast", &json!({ "format": "png" })));
        asked
    }

    /// Have every request of `session` pass through here, and those of the
    /// frames other processes of the browser draw for it.
    fn guard(&mut self, session: &str) -> [u64; 2] {
        [
            self.browser.ask(
                session,
                "Fetch.enable",
                &json!({
                    "handleAuthRequests": true,
                    "patterns": [
                        { "urlPattern": "*" },
                        {
                            "urlPattern": "*",
                            "resourceType": "Document",
                            "requestStage": "Response",
                        },
                    ],
                }),
            ),
            self.browser.ask(
                session,
                "Target.setAutoAttach",
                &json!({ "autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true }),
            ),
        ]
    }

    /// Something the page opened: a frame of another site, which waits to
    /// be guarded, a worker, or a window, which is closed.
    fn joined(&mut self, message: &Message) {
        let session = message.text("/sessionId").to_owned();
        if message.text("/targetInfo/type") == "page" {
            let window = json!({ "targetId": message.text("/targetInfo/targetId") });
            self.browser.ask("", "Target.closeTarget", &window);
            return;
        }
        self.guard(&session);
        self.browser
            .ask(&session, "Runtime.runIfWaitingForDebugger", &json!({}));
    }

    fn requested(&mut self, message: &Message, own: bool, wanted: &Wanted) {
        let asked = Asked::of(message);
        let page = own && asked.document && message.text("/frameId") == self.frame;
        let answered = message
            .body
            .get("responseStatusCode")
            .and_then(Value::as_u64);
        if message.body.get("responseErrorReason").is_some() || answered.is_some() {
            // The answer of a document, let through: only its status counts.
            if page {
                self.status = answered.and_then(|status| u16::try_from(status).ok());
            }
            self.browser.ask(
                &message.session,
                "Fetch.continueRequest",
                &json!({ "requestId": asked.request }),
            );
            return;
        }
        // A frame of another site has a session of its own: the folder is
        // not served there.
        let answer = asked.answer(wanted.folder.as_ref().filter(|_| own));
        if page {
            self.status = answer.served;
        }
        self.browser
            .ask(&message.session, answer.method, &answer.params);
    }

    /// The page, or a frame in it, shows another document.
    fn arrived(&mut self, message: &Message, news: &mut Vec<PageNews>) {
        if self.stage != Stage::Open || message.text("/frame/id") != self.frame {
            return;
        }
        let error = !message.text("/frame/unreachableUrl").is_empty()
            || self.status.is_some_and(|status| status >= 400);
        self.loaded = !error;
        // What was painted before is another page.
        self.newest = None;
        self.cast.clear();
        self.settle = Some(Instant::now() + SETTLE);
        news.push(if error {
            PageNews::Problem(HostProblem::NotLoaded)
        } else {
            PageNews::Loaded
        });
    }

    fn painted(&mut self, message: &Message, wanted: &Wanted) {
        if let Some(number) = message.body.get("sessionId").and_then(Value::as_u64) {
            self.unacknowledged.push_back(number);
        }
        let data = message.text("/data");
        if self.stage == Stage::Open {
            self.newest = Some(Newest {
                data: data.to_owned(),
                // What Chromium has done for years, where it was not seen.
                alpha: self.alpha.unwrap_or(Alpha::Premultiplied),
                cast: true,
            });
            return;
        }
        let mut rows = Vec::new();
        if !decode(data, wanted.size, Alpha::Straight, &mut rows) {
            return;
        }
        match self.stage {
            Stage::Blue(_) | Stage::SettingUp(_) => {
                self.alpha = self.alpha.or(alpha_of_half_blue(&rows));
                if self.alpha.is_some() && matches!(self.stage, Stage::Blue(_)) {
                    self.clear();
                }
            }
            Stage::Clear(_) if rows.first_chunk() == Some(&[0; 4]) => self.open(wanted),
            _ => {}
        }
    }

    fn clear(&mut self) {
        self.colour(CLEAR);
        self.stage = Stage::Clear(Instant::now() + BLANK);
    }

    fn open(&mut self, wanted: &Wanted) {
        self.stage = Stage::Open;
        self.navigate(wanted);
    }

    /// Say one more picture was taken, so that the browser draws no more
    /// of them than there are turns; every one before the page is open.
    fn acknowledge(&mut self) {
        let count = if self.stage == Stage::Open {
            1
        } else {
            usize::MAX
        };
        for _ in 0..count.min(self.unacknowledged.len()) {
            if let Some(number) = self.unacknowledged.pop_front() {
                self.tell("Page.screencastFrameAck", &json!({ "sessionId": number }));
            }
        }
    }
}
