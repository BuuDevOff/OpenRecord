//! Notifications through the desktop's service, `org.freedesktop.Notifications`
//! on the session bus (ADR-0397).
//!
//! Source: "Desktop Notifications Specification",
//! <https://specifications.freedesktop.org/notification-spec/latest/>. A
//! body may hold markup where the service says `body-markup`: it is
//! escaped there and sent as it is elsewhere. `suppress-sound` keeps the
//! service's chime out of what records the desktop's sound. The action
//! called `default` is what a click on the notification does.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures::StreamExt as _;
use openrecord_application::ports::notifications::{Notice, NoticeTopic};
use tracing::{debug, info, warn};
use zbus::wire::Variant;
use zbus::{Connection, MatchRule, Message, MessageStream};

use super::{Click, SinkFailed, ToastSink, ToastsUnavailable, CLICK};
use crate::dbus::Bus;

const SERVICE: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
const APP: &str = "Open Record";
/// The name of the installed icon.
const ICON: &str = "openrecord";
/// The desktop entry without its extension
/// (`tools/release/fr.buudevoff.openrecord.desktop`).
const ENTRY: &str = "fr.buudevoff.openrecord";
/// The action a click runs.
const DEFAULT: &str = "default";
/// Urgency "normal": a critical one stays until it is dismissed.
const NORMAL: u8 = 1;

/// How long a notification stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stays {
    /// As the desktop does, kept in its list if it has one.
    AsUsual,
    /// This long, then nowhere.
    For(Duration),
}

/// The desktop's notification service, over a connection of its own.
#[derive(Debug)]
pub(crate) struct Service {
    bus: Connection,
    /// Whether bodies hold markup.
    markup: bool,
    /// Whether a click is told.
    actions: bool,
}

impl Service {
    /// The service of the session on `bus`, started if the desktop starts
    /// it on demand.
    pub(crate) fn open(bus: &Bus) -> Result<Self, ToastsUnavailable> {
        zbus::block_on(async {
            let bus = bus.connect().await.map_err(|error| {
                debug!(%error, "no session bus");
                ToastsUnavailable::NoService
            })?;
            let can: Vec<String> = call(&bus, "GetCapabilities", &())
                .await
                .and_then(|answer| answer.body().deserialize())
                .map_err(|error| {
                    debug!(%error, "no notification service");
                    ToastsUnavailable::NoService
                })?;
            let can = |what: &str| can.iter().any(|one| one == what);
            Ok(Self {
                markup: can("body-markup"),
                actions: can("actions"),
                bus,
            })
        })
    }

    /// Show `title` and `body` in place of the notification `replaces` (0
    /// for none), and give the identifier of the new one. A click is told
    /// when `clicks`.
    pub(crate) fn notify(
        &self,
        replaces: u32,
        (title, body): (&str, &str),
        stays: Stays,
        clicks: bool,
    ) -> zbus::Result<u32> {
        let body = if self.markup {
            escaped(body)
        } else {
            body.to_owned()
        };
        let actions: &[&str] = if clicks { &[DEFAULT, APP] } else { &[] };
        let mut hints = HashMap::from([
            ("suppress-sound", Variant::from(true)),
            ("desktop-entry", Variant::from(ENTRY)),
            ("urgency", Variant::from(NORMAL)),
        ]);
        let expires = match stays {
            Stays::AsUsual => -1,
            Stays::For(time) => {
                hints.insert("transient", Variant::from(true));
                i32::try_from(time.as_millis()).unwrap_or(-1)
            }
        };
        let notification = (APP, replaces, ICON, title, body, actions, hints, expires);
        zbus::block_on(call(&self.bus, "Notify", &notification))?
            .body()
            .deserialize()
    }

    /// Take the notification `id` away, if it is still there.
    pub(crate) fn close(&self, id: u32) -> zbus::Result<()> {
        zbus::block_on(call(&self.bus, "CloseNotification", &id)).map(drop)
    }
}

async fn call<B>(bus: &Connection, method: &'static str, body: &B) -> zbus::Result<Message>
where
    B: serde::Serialize + zbus::wire::DynamicType,
{
    bus.call_method(Some(SERVICE), PATH, Some(SERVICE), method, body)
        .await
}

/// `text` as markup that reads the same.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The notices of the application, one per topic.
pub(crate) struct Desktop {
    service: Service,
    /// The last notification of each topic.
    last: HashMap<NoticeTopic, u32>,
    /// Those whose click is told, for the thread that hears clicks; `None`
    /// when none are.
    clickable: Option<Arc<Mutex<HashSet<u32>>>>,
}

impl Desktop {
    /// The notices on `bus`; a click on one runs what the application said.
    pub(super) fn open(bus: &Bus) -> Result<Self, ToastsUnavailable> {
        Self::open_with(bus, CLICK.get())
    }

    pub(super) fn open_with(
        bus: &Bus,
        click: Option<&'static Click>,
    ) -> Result<Self, ToastsUnavailable> {
        let service = Service::open(bus)?;
        let clickable = click
            .filter(|_| service.actions)
            .and_then(|click| hear_clicks(&service.bus, click));
        Ok(Self {
            service,
            last: HashMap::new(),
            clickable,
        })
    }
}

impl ToastSink for Desktop {
    fn show(&mut self, notice: &Notice) -> Result<(), SinkFailed> {
        let last = self.last.get(&notice.topic).copied().unwrap_or(0);
        let id = self.service.notify(
            last,
            (&notice.title, &notice.body),
            Stays::AsUsual,
            self.clickable.is_some(),
        )?;
        if let Some(clickable) = &self.clickable {
            let mut clickable = lock(clickable);
            clickable.remove(&last);
            clickable.insert(id);
        }
        self.last.insert(notice.topic, id);
        Ok(())
    }

    fn remove(&mut self, topic: NoticeTopic) -> Result<(), SinkFailed> {
        let Some(id) = self.last.remove(&topic) else {
            return Ok(());
        };
        if let Some(clickable) = &self.clickable {
            lock(clickable).remove(&id);
        }
        match self.service.close(id) {
            // Gone already: some services then answer an error without a
            // name of the specification.
            Err(zbus::Error::FDO(_) | zbus::Error::MethodError(..)) | Ok(()) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        // Ends the thread that hears clicks, which has a connection to it.
        let _ = zbus::block_on(self.service.bus.clone().close());
    }
}

impl From<zbus::Error> for SinkFailed {
    /// D-Bus errors have names, not codes; the name alone is logged.
    fn from(error: zbus::Error) -> Self {
        match &error {
            zbus::Error::MethodError(name, ..) => warn!(%name, "a notification was refused"),
            zbus::Error::FDO(_) => warn!("a notification was refused by the bus"),
            _ => warn!("the notification service was not reached"),
        }
        Self(-1)
    }
}

fn lock(ids: &Mutex<HashSet<u32>>) -> MutexGuard<'_, HashSet<u32>> {
    ids.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Run `click` for each click on a notification of the set returned, until
/// `bus` closes. `None` when clicks cannot be heard.
fn hear_clicks(bus: &Connection, click: &'static Click) -> Option<Arc<Mutex<HashSet<u32>>>> {
    let clickable = Arc::new(Mutex::new(HashSet::new()));
    let heard = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface(SERVICE)
        .member("ActionInvoked")
        .build()
        .and_then(|rule| zbus::block_on(MessageStream::for_match_rule(rule, bus, None)));
    let mut heard = match heard {
        Ok(heard) => heard,
        Err(error) => {
            debug!(%error, "clicks on notifications are not heard");
            return None;
        }
    };
    let ours = Arc::clone(&clickable);
    std::thread::Builder::new()
        .name("openrecord-toast-clicks".into())
        .spawn(move || {
            zbus::block_on(async {
                while let Some(Ok(message)) = heard.next().await {
                    let body = message.body();
                    let Ok((id, action)) = body.deserialize::<(u32, String)>() else {
                        continue;
                    };
                    if action == DEFAULT && lock(&ours).contains(&id) {
                        info!("a notification was clicked");
                        click();
                    }
                }
            });
        })
        .ok()
        .map(|_| clickable)
}

#[cfg(test)]
mod tests;
