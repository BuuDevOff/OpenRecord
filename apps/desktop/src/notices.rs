//! The system's notifications and the shortcuts that work in the
//! background, handed to the interface (ADR-0247, ADR-0248), and the
//! automatic remux's event for the window's inbox.
//!
//! - The system's notifier is opened the first time the window tells it
//!   something, on a thread of its own ([`LazyNotifier`]): asking Windows
//!   whether it shows Open Record's toasts may take seconds, and most
//!   runs never need it, so the start does not wait for it. Until it
//!   answers, what is posted waits; once it refused, every post answers
//!   [`NotifyError::Unavailable`] and the window's own notifications
//!   stay the only ones.
//! - The global hotkeys adapter registers nothing until the user switches
//!   a shortcut on for the background on the Hotkeys page: the Production
//!   view asks it for the switches saved, and for none when none is.
//! - The window's inbox ([`hand_inbox`]) takes what other threads post:
//!   an automatic remux that wrote its copy posts its event there
//!   ([`remux_notice`]), one that failed too ([`remux_failed_notice`]),
//!   as do the disk space watch its stop and the Record control a
//!   recording that ended on its own ([`StopNotices`]).

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use openrecord_application::ports::destinations::metadata::MetadataError;
use openrecord_application::ports::global_hotkeys::GlobalHotkeys;
use openrecord_application::ports::notifications::{
    Notice, NoticeTopic, NotifyError, SystemNotifier,
};
use openrecord_application::services::destinations::TitleFailedHook;
use openrecord_application::services::program_output::RecordingEnd;
use openrecord_application::services::recorder::EndedHook;
use openrecord_application::services::recorder_space::SpaceStopHook;
use openrecord_ui::{
    BackgroundEvent, NotificationInbox, SavedFile, SettingsNews, TitleNotSet, TitleProblem,
    UiServices,
};
use tracing::{info, warn};

/// Take Open Record's app user model id, the one the installer's
/// shortcuts carry: Windows shows the notifications under it and groups
/// the window with the pinned shortcut by it (ADR-0247). Call it before
/// the first window. Whether Windows took it; elsewhere it does nothing.
pub fn take_app_id() -> bool {
    let taken = openrecord_platform::toast::adopt_app_user_model_id();
    if cfg!(windows) && !taken {
        warn!("Windows did not take the app user model id");
    }
    taken
}

/// Name of the thread that opens the system's notifier.
pub const OPEN_THREAD: &str = "openrecord-notices-open";

/// The most posts and withdrawals kept while the notifier opens; later
/// ones are dropped, as the toast queue drops them when full.
const WAITING: usize = 16;

/// Opens the system's notifier, or says why it cannot. Run once, on a
/// thread of its own.
pub type OpenNotifier = Box<dyn FnOnce() -> Result<Arc<dyn SystemNotifier>, String> + Send>;

/// The inbox for what happens away from the window, which the window's
/// notifications of `services` take from now on: made by the first call.
pub fn hand_inbox(services: &mut UiServices) -> Arc<NotificationInbox> {
    Arc::clone(services.notifications.get_or_insert_with(Arc::default))
}

/// Say once the window opens that `file` could not be read and was moved
/// aside: until the user sets again what it held, the defaults apply.
pub fn tell_set_aside(services: &mut UiServices, file: SavedFile) {
    hand_inbox(services).post_event(BackgroundEvent::SetAside(file));
}

/// Say once the window opens that the settings, the channels or the audio
/// routing are not kept in this run, because `newer` or because the file
/// could not be opened: once, however many of them say so.
pub fn tell_not_kept(services: &mut UiServices, newer: bool) {
    let news = if newer {
        SettingsNews::Newer
    } else {
        SettingsNews::NotOpened
    };
    hand_inbox(services).post_event_once(BackgroundEvent::Settings(news));
}

/// Say once the window opens that the scenes open last could not be opened
/// again: others are, or an empty collection.
pub fn tell_scenes_unread(services: &mut UiServices) {
    hand_inbox(services).post_event_once(BackgroundEvent::Settings(SettingsNews::ScenesUnread));
}

/// Say once the window opens what became of the import or the reset that
/// waited for this start.
pub fn tell_settings_change(services: &mut UiServices, news: SettingsNews) {
    hand_inbox(services).post_event(BackgroundEvent::Settings(news));
}

/// Post the end of an automatic remux that wrote its copy to `inbox`
/// (ADR-0247): said in the window, and told to the system while the
/// window is away. Only queues, as the remux's thread needs.
pub fn remux_notice(inbox: Arc<NotificationInbox>) -> Arc<dyn Fn() + Send + Sync> {
    Arc::new(move || inbox.post_event(BackgroundEvent::RemuxFinished))
}

/// Post the failure of an automatic remux to `inbox`, said as
/// [`remux_notice`] says its end: without it the user would count on a
/// copy that is not there. Only queues.
pub fn remux_failed_notice(inbox: Arc<NotificationInbox>) -> Arc<dyn Fn() + Send + Sync> {
    Arc::new(move || inbox.post_event(BackgroundEvent::RemuxFailed))
}

/// What the Record control calls when a recording stops that nobody
/// stopped. Each only queues, as the threads that call them need.
pub struct StopNotices {
    /// The disk space watch stopped it.
    pub low_space: SpaceStopHook,
    /// It ended on its own: its file could not be written, or its capture
    /// or encoder failed.
    pub ended: EndedHook,
}

/// Post to `inbox` each recording that stops without the user, and why
/// (ADR-0247): said in the window, and told to the system while the
/// window is away. The status line of Production says it too, to who
/// looks at it.
pub fn stop_notices(inbox: &Arc<NotificationInbox>) -> StopNotices {
    let (low_space, ended) = (Arc::clone(inbox), Arc::clone(inbox));
    StopNotices {
        low_space: Arc::new(move || low_space.post_event(BackgroundEvent::LowSpaceStop)),
        ended: Arc::new(move |why| {
            // Every recording says one of these; what else could end it
            // is its pipeline.
            let end = RecordingEnd::of_sentence(why).unwrap_or(RecordingEnd::Pipeline);
            ended.post_event(BackgroundEvent::RecordingEnded(end));
        }),
    }
}

/// Post to `inbox` which channel's title was not set at Go Live and why
/// (ADR-0190, ADR-0341, ADR-0348): the stream goes on, with the title its
/// platform has.
pub fn title_notice(inbox: Arc<NotificationInbox>) -> TitleFailedHook {
    Arc::new(move |unset| {
        inbox.post_title_not_set(TitleNotSet {
            channel: unset.channel,
            platform: unset.platform,
            problem: title_problem(unset.error),
        });
    })
}

/// What the user can act on in `error`.
const fn title_problem(error: MetadataError) -> TitleProblem {
    match error {
        MetadataError::NoBroadcast => TitleProblem::NoBroadcast,
        MetadataError::BroadcastNotOpened => TitleProblem::BroadcastNotOpened,
        MetadataError::Refused | MetadataError::Invalid => TitleProblem::Refused,
        MetadataError::RateLimited | MetadataError::Unreachable => TitleProblem::Unreachable,
        MetadataError::NoApi
        | MetadataError::NotSignedIn
        | MetadataError::SignInExpired
        | MetadataError::NotAllowed => TitleProblem::Account,
    }
}

/// Post to `inbox` whether what the viewers of a delayed stream did not
/// see was saved (ADR-0300), said as [`remux_notice`] says its end. Only
/// queues, as the save's thread needs.
pub fn delay_clip_notice(inbox: Arc<NotificationInbox>) -> Box<dyn Fn(bool) + Send + Sync> {
    Box::new(move |saved| {
        inbox.post_event(if saved {
            BackgroundEvent::DelayClipSaved
        } else {
            BackgroundEvent::DelayClipFailed
        });
    })
}

/// `services` with the system's notifier as Windows toasts (none
/// elsewhere), the global hotkeys of the system and whether it allows
/// them (ADR-0065). None is opened, registers or reads anything here.
pub fn with_system_notices(mut services: UiServices) -> UiServices {
    services.system_permissions = Arc::new(openrecord_platform::SystemPermissionsAdapter);
    let toasts: Option<OpenNotifier> = cfg!(windows).then(|| Box::new(open_toasts) as _);
    with_system_notices_over(
        services,
        toasts,
        Arc::new(openrecord_platform::SystemGlobalHotkeys::new()),
    )
}

/// Windows toasts, or why not (ADR-0247).
fn open_toasts() -> Result<Arc<dyn SystemNotifier>, String> {
    openrecord_platform::SystemToasts::open()
        .map(|toasts| Arc::new(toasts) as Arc<dyn SystemNotifier>)
        .map_err(|reason| reason.to_string())
}

/// [`with_system_notices`] over `toasts`, opened at the first notice, and
/// `hotkeys`.
pub fn with_system_notices_over(
    mut services: UiServices,
    toasts: Option<OpenNotifier>,
    hotkeys: Arc<dyn GlobalHotkeys>,
) -> UiServices {
    services.system_notifier =
        toasts.map(|open| Arc::new(LazyNotifier::new(open)) as Arc<dyn SystemNotifier>);
    services.global_hotkeys = hotkeys;
    services
}

/// A system notifier opened the first time a notice is posted.
pub struct LazyNotifier {
    state: Arc<Mutex<State>>,
}

/// Where the notifier stands.
enum State {
    /// Not asked for yet.
    Shut(Option<OpenNotifier>),
    /// Being opened; what was asked meanwhile, oldest first.
    Opening(Vec<Waiting>),
    /// Open.
    Open(Arc<dyn SystemNotifier>),
    /// The system refused it, or it could not be opened.
    Refused,
}

/// What waits for the notifier to open.
enum Waiting {
    Post(Notice),
    Withdraw(NoticeTopic),
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

impl LazyNotifier {
    /// A notifier that `open` makes at the first notice.
    pub fn new(open: OpenNotifier) -> Self {
        Self {
            state: Arc::new(Mutex::new(State::Shut(Some(open)))),
        }
    }

    /// Open the notifier with `open` on a thread of its own, then hand it
    /// what waits.
    fn start(&self, open: OpenNotifier) -> Result<(), NotifyError> {
        let state = Arc::clone(&self.state);
        let spawned = thread::Builder::new()
            .name(OPEN_THREAD.to_owned())
            .spawn(move || {
                let opened = open();
                let mut state = lock(&state);
                let waiting = match std::mem::replace(&mut *state, State::Refused) {
                    State::Opening(waiting) => waiting,
                    _ => Vec::new(),
                };
                match opened {
                    Ok(notifier) => {
                        // Posting only queues: the lock is held briefly.
                        for waiting in waiting {
                            let _ = match waiting {
                                Waiting::Post(notice) => notifier.post(&notice),
                                Waiting::Withdraw(topic) => notifier.withdraw(topic),
                            };
                        }
                        *state = State::Open(notifier);
                    }
                    Err(reason) => info!(%reason, "system notifications stay in the window"),
                }
            });
        if spawned.is_err() {
            *lock(&self.state) = State::Refused;
            return Err(NotifyError::Unavailable);
        }
        Ok(())
    }
}

impl SystemNotifier for LazyNotifier {
    fn post(&self, notice: &Notice) -> Result<(), NotifyError> {
        let mut state = lock(&self.state);
        match &mut *state {
            State::Open(notifier) => notifier.post(notice),
            State::Refused => Err(NotifyError::Unavailable),
            State::Opening(waiting) => {
                if waiting.len() < WAITING {
                    waiting.push(Waiting::Post(notice.clone()));
                }
                Ok(())
            }
            State::Shut(open) => {
                let Some(open) = open.take() else {
                    *state = State::Refused;
                    return Err(NotifyError::Unavailable);
                };
                *state = State::Opening(vec![Waiting::Post(notice.clone())]);
                drop(state);
                self.start(open)
            }
        }
    }

    fn withdraw(&self, topic: NoticeTopic) -> Result<(), NotifyError> {
        let mut state = lock(&self.state);
        match &mut *state {
            State::Open(notifier) => notifier.withdraw(topic),
            State::Refused => Err(NotifyError::Unavailable),
            State::Opening(waiting) => {
                if waiting.len() < WAITING {
                    waiting.push(Waiting::Withdraw(topic));
                }
                Ok(())
            }
            // Nothing was posted, so nothing is shown.
            State::Shut(_) => Ok(()),
        }
    }
}

#[cfg(test)]
#[path = "notices_tests.rs"]
mod tests;
