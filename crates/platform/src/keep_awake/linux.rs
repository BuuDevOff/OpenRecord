//! Idle sleep held off by the desktop and by logind (ADR-0397).
//!
//! Sources:
//! - the Inhibit portal,
//!   <https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Inhibit.html>:
//!   flag 4 is suspend; closing the request ends it;
//! - "Power management specification",
//!   <https://www.freedesktop.org/wiki/Specifications/power-management-spec/>:
//!   `Inhibit` answers a cookie for `UnInhibit`;
//! - "Inhibitor locks",
//!   <https://systemd.io/INHIBITOR_LOCKS/>: a lock lasts until its
//!   descriptor closes; `sleep` also blocks what a user asks for, `idle`
//!   only what idleness starts.
//!
//! The desktop's holds end with the connection that took them, and logind's
//! with the descriptor: a crash leaves nothing.

use std::collections::HashMap;
use std::time::Duration;

use futures::future::{select, Either};
use futures::StreamExt as _;
use openrecord_application::ports::keep_awake::{AwakeHold, KeepAwakeError};
use tracing::{debug, info};
use zbus::wire::{ObjectPath, OwnedFd, OwnedObjectPath, OwnedVariant, Variant};
use zbus::{Connection, MatchRule, MessageStream};

use crate::dbus::{is_absent, Bus};

const APP: &str = "Open Record";
const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const REQUEST: &str = "org.freedesktop.portal.Request";
/// The portal's flag for suspending.
const SUSPEND: u32 = 4;
const POWER: &str = "org.freedesktop.PowerManagement";
const POWER_PATH: &str = "/org/freedesktop/PowerManagement/Inhibit";
const POWER_INHIBIT: &str = "org.freedesktop.PowerManagement.Inhibit";

/// How long the portal has to say that it refuses; most answer at once, and
/// one that says nothing took the request.
const REFUSAL: Duration = Duration::from_millis(500);

/// Why one side did not hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum No {
    /// It is not there.
    Absent,
    /// It said no.
    Refused,
}

impl From<zbus::Error> for No {
    fn from(error: zbus::Error) -> Self {
        debug!(%error, "a request to stay awake failed");
        if is_absent(&error) {
            Self::Absent
        } else {
            Self::Refused
        }
    }
}

async fn connect(bus: &Bus) -> Result<Connection, No> {
    bus.connect().await.map_err(|error| {
        debug!(%error, "no message bus");
        No::Absent
    })
}

/// See [`super::SystemKeepAwake`].
pub(super) fn hold(reason: &'static str) -> Result<AwakeHold, KeepAwakeError> {
    hold_on(&Bus::Session, &Bus::System, reason)
}

fn hold_on(session: &Bus, system: &Bus, reason: &str) -> Result<AwakeHold, KeepAwakeError> {
    let (desktop, logind) = zbus::block_on(async {
        futures::join!(Desktop::hold(session, reason), logind(system, reason))
    });
    info!(
        desktop = desktop.is_ok(),
        logind = logind.is_ok(),
        "asked the system to stay awake"
    );
    match (desktop, logind) {
        (Err(No::Absent), Err(No::Absent)) => Err(KeepAwakeError::Unavailable),
        (Err(_), Err(_)) => Err(KeepAwakeError::Refused),
        (desktop, logind) => Ok(AwakeHold::new(move || {
            if let Ok(desktop) = desktop {
                zbus::block_on(desktop.release());
            }
            drop(logind);
        })),
    }
}

/// logind's lock on idleness.
async fn logind(system: &Bus, reason: &str) -> Result<OwnedFd, No> {
    let bus = connect(system).await?;
    let lock = bus
        .call_method(
            Some("org.freedesktop.login1"),
            "/org/freedesktop/login1",
            Some("org.freedesktop.login1.Manager"),
            "Inhibit",
            &("idle", APP, reason, "block"),
        )
        .await?;
    Ok(lock.body().deserialize::<OwnedFd>()?)
}

/// What the desktop holds, over the connection it was asked on.
struct Desktop {
    bus: Connection,
    held: DesktopHold,
}

enum DesktopHold {
    Portal(OwnedObjectPath),
    PowerManagement(u32),
}

impl Desktop {
    async fn hold(session: &Bus, reason: &str) -> Result<Self, No> {
        let bus = connect(session).await?;
        let held = match portal(&bus, reason).await {
            Ok(request) => DesktopHold::Portal(request),
            Err(No::Refused) => return Err(No::Refused),
            Err(No::Absent) => {
                let cookie = bus
                    .call_method(
                        Some(POWER),
                        POWER_PATH,
                        Some(POWER_INHIBIT),
                        "Inhibit",
                        &(APP, reason),
                    )
                    .await?;
                DesktopHold::PowerManagement(cookie.body().deserialize()?)
            }
        };
        Ok(Self { bus, held })
    }

    async fn release(self) {
        let released = match &self.held {
            DesktopHold::Portal(request) => {
                self.bus
                    .call_method(Some(PORTAL), request, Some(REQUEST), "Close", &())
                    .await
            }
            DesktopHold::PowerManagement(cookie) => {
                self.bus
                    .call_method(
                        Some(POWER),
                        POWER_PATH,
                        Some(POWER_INHIBIT),
                        "UnInhibit",
                        cookie,
                    )
                    .await
            }
        };
        if let Err(error) = released {
            debug!(%error, "the desktop was not told; it sees the connection close");
        }
        let _ = self.bus.close().await;
    }
}

/// The portal's request that holds suspending off.
async fn portal(bus: &Connection, reason: &str) -> Result<OwnedObjectPath, No> {
    // Before the call: the answer may come with it.
    let responses = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface(REQUEST)
        .member("Response")
        .build()?;
    let mut responses = MessageStream::for_match_rule(responses, bus, None).await?;
    let options = HashMap::from([("reason", Variant::from(reason))]);
    let request: OwnedObjectPath = bus
        .call_method(
            Some(PORTAL),
            PORTAL_PATH,
            Some("org.freedesktop.portal.Inhibit"),
            "Inhibit",
            &("", SUSPEND, options),
        )
        .await?
        .body()
        .deserialize()?;
    let refused = async {
        while let Some(Ok(message)) = responses.next().await {
            if message.header().path().map(ObjectPath::as_str) != Some(request.as_str()) {
                continue;
            }
            let body = message.body();
            return body
                .deserialize::<(u32, HashMap<String, OwnedVariant>)>()
                .is_ok_and(|(code, _)| code != 0);
        }
        false
    };
    match select(Box::pin(refused), async_io::Timer::after(REFUSAL)).await {
        Either::Left((true, _)) => Err(No::Refused),
        _ => Ok(request),
    }
}

#[cfg(test)]
mod tests;
