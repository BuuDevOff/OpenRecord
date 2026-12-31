//! System notifications: Windows toasts (ADR-0247), the notification
//! service of a Linux desktop and Notification Center on macOS (ADR-0397).
//!
//! [`SystemToasts`] implements the application's
//! [`SystemNotifier`]: a notice goes to a bounded queue, and a thread of
//! its own shows it, through WinRT's `ToastNotificationManager` on Windows,
//! so that [`SystemNotifier::post`] never waits for the system. A toast is tagged
//! with its topic ([`NoticeTopic::tag`]) in the group [`TOAST_GROUP`]: a
//! later notice on the same topic replaces the earlier one in the
//! notification centre, and [`SystemNotifier::withdraw`] removes it from
//! there. Toasts are silent, so that their chime never ends up in a
//! recording or a stream of the desktop's sound.
//!
//! **The app user model id.** An unpackaged program shows toasts under an
//! app user model id that Windows knows. Windows learns it from a Start
//! menu shortcut that carries it (`System.AppUserModel.ID`), which the
//! installer creates, or from a key under
//! `HKCU\Software\Classes\AppUserModelId`, which this module never writes.
//! [`SystemToasts::open`] asks Windows for the toast setting of
//! [`APP_USER_MODEL_ID`] first and refuses when Windows does not know the
//! id or the user or a policy turned toasts off; the window's own
//! notifications then stay the only ones. A development run, without the
//! installer's shortcut, is refused that way.
//!
//! **Linux.** Whatever answers `org.freedesktop.Notifications` on the
//! session bus shows them, muted and without the notice being kept twice:
//! a topic's notice replaces the one shown. A click brings the window
//! forward when the application said how ([`on_click`]).
//!
//! **macOS.** Only an application run from its bundle (`Open Record.app`)
//! may use Notification Center; the bare program is told so and stays with
//! the window's own notifications. The first notice makes macOS ask the
//! user, once. macOS itself brings the application forward on a click, and
//! shows nothing while its window is in front.
//!
//! Nothing here logs what a notice says: only its topic, and the code of
//! a failure.

// The queue, the thread and the sink are reached only through the
// systems' adapters; elsewhere they are compiled for their tests alone, as
// Windows' settings are.
#![cfg_attr(not(windows), allow(dead_code))]

use std::fmt;
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::OnceLock;
use std::thread;
use std::time::Duration;

use openrecord_application::ports::notifications::{
    Notice, NoticeTopic, NotifyError, SystemNotifier,
};

#[cfg(target_os = "linux")]
pub(crate) mod linux;
#[cfg(target_os = "macos")]
pub(crate) mod macos;
#[cfg(windows)]
mod win32;
#[cfg(windows)]
mod winrt;

/// The app user model id Open Record's toasts are shown under. The
/// installer's Start menu shortcut must carry the same id (ADR-0247), and
/// the process should take it with [`adopt_app_user_model_id`] so that
/// its windows group with that shortcut on the taskbar. Never change it:
/// Windows keeps the user's notification settings by it.
pub const APP_USER_MODEL_ID: &str = "BuuDevOff.OpenRecord";

/// The toast group of every notice, beside its topic's tag.
pub const TOAST_GROUP: &str = "openrecord";

/// The most notices waiting for the toast thread; a notice posted while
/// it is full is dropped.
const QUEUE: usize = 16;

/// How long [`SystemToasts::open`] waits for Windows to answer.
const OPEN_WAIT: Duration = Duration::from_secs(5);

/// Why toasts cannot be shown; the window's own notifications are then
/// the only ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToastsUnavailable {
    /// Windows does not know [`APP_USER_MODEL_ID`]: no Start menu
    /// shortcut carries it, as in a development run or a copy that was
    /// not installed.
    NotRegistered,
    /// The user turned Open Record's notifications off in the system's
    /// settings.
    OffForApp,
    /// The user turned every notification off in Windows.
    OffForUser,
    /// A group policy turned notifications off.
    OffByPolicy,
    /// The app's manifest turned toasts off.
    OffByManifest,
    /// This system has no notifications.
    Unsupported,
    /// No notification service runs on this Linux desktop.
    NoService,
    /// macOS shows the notifications of an application bundle only, and
    /// this is the bare program.
    NotBundled,
    /// macOS has not asked the user yet; the first notice makes it ask.
    /// Only the permission says it: opening is then no failure.
    NotAsked,
    /// The system did not answer in time, or the toast thread could not
    /// start.
    NoAnswer,
}

impl fmt::Display for ToastsUnavailable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotRegistered => "Windows does not know Open Record's app id",
            Self::OffForApp => "Open Record's notifications are off in the system's settings",
            Self::OffForUser => "notifications are off in Windows",
            Self::OffByPolicy => "a policy turned notifications off",
            Self::OffByManifest => "the app manifest turned notifications off",
            Self::Unsupported => "system notifications are not supported here",
            Self::NoService => "this desktop has no notification service",
            Self::NotBundled => {
                "macOS only shows notifications of Open Record.app, not of the bare program"
            }
            Self::NotAsked => "macOS has not asked about notifications yet",
            Self::NoAnswer => "the system did not answer about notifications",
        })
    }
}

impl std::error::Error for ToastsUnavailable {}

/// What Windows' toast setting for the app id says: the value of
/// `Windows.UI.Notifications.NotificationSetting`, or `None` when reading
/// it failed, which is what an id Windows does not know gives.
pub(crate) fn availability(setting: Option<i32>) -> Result<(), ToastsUnavailable> {
    match setting {
        Some(0) => Ok(()),
        Some(1) => Err(ToastsUnavailable::OffForApp),
        Some(2) => Err(ToastsUnavailable::OffForUser),
        Some(3) => Err(ToastsUnavailable::OffByPolicy),
        Some(4) => Err(ToastsUnavailable::OffByManifest),
        Some(_) | None => Err(ToastsUnavailable::NotRegistered),
    }
}

/// A failed toast call; only its code is kept, for the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SinkFailed(pub i32);

/// Where the toast thread shows and removes toasts.
pub(crate) trait ToastSink {
    /// Show `notice`, replacing the toast on its topic.
    fn show(&mut self, notice: &Notice) -> Result<(), SinkFailed>;
    /// Remove the toast on `topic` from the notification centre.
    fn remove(&mut self, topic: NoticeTopic) -> Result<(), SinkFailed>;
}

/// What the toast thread is asked to do.
enum Command {
    Show(Notice),
    Remove(NoticeTopic),
}

impl Command {
    fn topic(&self) -> NoticeTopic {
        match self {
            Self::Show(notice) => notice.topic,
            Self::Remove(topic) => *topic,
        }
    }
}

/// What a click on a notification does, once per process.
type Click = Box<dyn Fn() + Send + Sync>;

static CLICK: OnceLock<Click> = OnceLock::new();

/// Run `click` when the user clicks a notification on Linux, on a thread
/// of its own: bring the window forward. Said once, before the first
/// notice; until then notifications have nothing to click. Windows and
/// macOS do what they do by themselves.
pub fn on_click(click: impl Fn() + Send + Sync + 'static) {
    let _ = CLICK.set(Box::new(click));
}

/// The system's notifications, on Windows under [`APP_USER_MODEL_ID`]. Cheap to share; the toast
/// thread ends when the last handle goes.
#[derive(Debug)]
pub struct SystemToasts {
    queue: SyncSender<Command>,
}

impl SystemToasts {
    /// Toasts, when Windows knows [`APP_USER_MODEL_ID`] and lets it show
    /// them, or the desktop or macOS shows Open Record's notifications;
    /// why not otherwise. Starts the toast thread and waits for the
    /// system's answer, at most a few seconds: call it once, at startup,
    /// off the UI thread.
    pub fn open() -> Result<Self, ToastsUnavailable> {
        #[cfg(windows)]
        {
            // A package has an id of its own, which Windows knows (ADR-0472).
            let app_id = crate::package::app_id().unwrap_or(APP_USER_MODEL_ID);
            Self::start(move || winrt::WinRtToasts::open(app_id, TOAST_GROUP))
        }
        #[cfg(target_os = "linux")]
        {
            Self::start(|| linux::Desktop::open(&crate::dbus::Bus::Session))
        }
        #[cfg(target_os = "macos")]
        {
            Self::start(macos::NotificationCenter::open)
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        {
            Err(ToastsUnavailable::Unsupported)
        }
    }

    /// Start the toast thread over the sink `open_sink` makes there, and
    /// wait for it, at most [`OPEN_WAIT`].
    pub(crate) fn start<S, F>(open_sink: F) -> Result<Self, ToastsUnavailable>
    where
        S: ToastSink,
        F: FnOnce() -> Result<S, ToastsUnavailable> + Send + 'static,
    {
        let (queue, commands) = sync_channel(QUEUE);
        let (opened, answer) = sync_channel(1);
        thread::Builder::new()
            .name("openrecord-toasts".to_owned())
            .spawn(move || {
                let sink = match open_sink() {
                    Ok(sink) => {
                        let _ = opened.send(Ok(()));
                        sink
                    }
                    Err(reason) => {
                        let _ = opened.send(Err(reason));
                        return;
                    }
                };
                run(sink, &commands);
            })
            .map_err(|_| ToastsUnavailable::NoAnswer)?;
        match answer.recv_timeout(OPEN_WAIT) {
            Ok(Ok(())) => Ok(Self { queue }),
            Ok(Err(reason)) => Err(reason),
            Err(_) => Err(ToastsUnavailable::NoAnswer),
        }
    }

    fn send(&self, command: Command) -> Result<(), NotifyError> {
        let topic = command.topic().tag();
        match self.queue.try_send(command) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => {
                tracing::debug!(topic, "toast queue full; notice dropped");
                Ok(())
            }
            Err(TrySendError::Disconnected(_)) => Err(NotifyError::Unavailable),
        }
    }
}

impl SystemNotifier for SystemToasts {
    fn post(&self, notice: &Notice) -> Result<(), NotifyError> {
        self.send(Command::Show(notice.clone()))
    }

    fn withdraw(&self, topic: NoticeTopic) -> Result<(), NotifyError> {
        self.send(Command::Remove(topic))
    }
}

/// The toast thread: shows and removes toasts until every handle went.
fn run<S: ToastSink>(mut sink: S, commands: &Receiver<Command>) {
    for command in commands {
        let topic = command.topic().tag();
        let done = match &command {
            Command::Show(notice) => sink.show(notice),
            Command::Remove(topic) => sink.remove(*topic),
        };
        if let Err(SinkFailed(code)) = done {
            tracing::warn!(topic, code = %format_args!("{code:#010x}"), "toast call failed");
        }
    }
}

/// Whether the system lets Open Record show notifications now, read from
/// it: shows and writes nothing. May take a moment.
pub(crate) fn allowed() -> Result<(), ToastsUnavailable> {
    #[cfg(windows)]
    {
        winrt::WinRtToasts::open(APP_USER_MODEL_ID, TOAST_GROUP).map(drop)
    }
    #[cfg(target_os = "linux")]
    {
        linux::Desktop::open(&crate::dbus::Bus::Session).map(drop)
    }
    #[cfg(target_os = "macos")]
    {
        macos::allowed()
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        Err(ToastsUnavailable::Unsupported)
    }
}

/// Make [`APP_USER_MODEL_ID`] the process's app user model id, so that
/// its windows group on the taskbar with the installer's Start menu
/// shortcut, which carries the same id (ADR-0247). Call it once, before
/// the first window. Writes nothing to the registry. Returns whether
/// Windows took it; elsewhere it does nothing and returns `false`.
pub fn adopt_app_user_model_id() -> bool {
    #[cfg(windows)]
    {
        // A package already has the id Windows gave it (ADR-0472).
        crate::package::is_packaged() || win32::set_process_app_id(APP_USER_MODEL_ID)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(test)]
mod tests;
