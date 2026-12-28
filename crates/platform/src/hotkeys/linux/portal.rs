//! Global hotkeys on a Wayland desktop (ADR-0397): the desktop's portal,
//! `org.freedesktop.portal.GlobalShortcuts`, over D-Bus.
//!
//! The desktop asks the user, once for its own memory, which keys do what:
//! ours are a preference. It may give others, or none. Desktops without
//! this portal have no global shortcuts for a program.

use std::pin::Pin;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use ashpd::desktop::global_shortcuts::{
    BindShortcutsOptions, GlobalShortcuts, NewShortcut, Shortcut,
};
use ashpd::desktop::{CreateSessionOptions, ResponseError, Session};
use ashpd::{Error, PortalError};
use async_io::Timer;
use futures::channel::oneshot;
use futures::future::{select, Either};
use futures::{Stream, StreamExt as _};
use openrecord_application::ports::global_hotkeys::{
    press_channel, Chord, ChordKey, HotkeyBinding, HotkeyError, HotkeyId, HotkeyPresses,
    HotkeyRegistration, HotkeyState,
};
use tracing::{debug, info, warn};

use super::super::PRESS_QUEUE;
use crate::dbus::{is_absent, Bus};

/// Open Record's application id, which a portal keeps the user's choice
/// under.
const APP_ID: &str = "fr.buudevoff.openrecord";

/// How long the user has to answer the desktop's question.
const ANSWER_WAIT: Duration = Duration::from_secs(300);

/// Ask the desktop on `bus` for `bindings`; waits for the user. `freed`
/// runs once they are given back, as the registration is dropped.
pub(super) fn register(
    bus: &Bus,
    bindings: &[HotkeyBinding],
    freed: impl FnOnce() + Send + 'static,
) -> Result<HotkeyRegistration, HotkeyError> {
    let (sender, queue) = press_channel(PRESS_QUEUE);
    let (ready, states) = mpsc::sync_channel(1);
    let (stop, stopped) = oneshot::channel::<()>();
    let (bus, bindings) = (bus.clone(), bindings.to_vec());
    let thread = thread::Builder::new()
        .name("openrecord-hotkeys".into())
        .spawn(move || {
            zbus::block_on(async {
                let names = names(&bindings);
                let mut shortcuts = match Shortcuts::open(&bus).await {
                    Ok(shortcuts) => shortcuts,
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                let states = shortcuts.bind(&bindings, &names).await;
                let bound = states.is_ok();
                if ready.send(states).is_ok() && bound {
                    let id_of = |name: &str| {
                        let index = names.iter().position(|known| known == name)?;
                        Some(bindings[index].id)
                    };
                    shortcuts.listen(id_of, &sender, stopped).await;
                }
                shortcuts.close().await;
            });
        })
        .map_err(|_| HotkeyError::Failed)?;
    let states = states.recv().unwrap_or(Err(HotkeyError::Failed))?;
    Ok(HotkeyRegistration::new(states, queue, move || {
        let _ = stop.send(());
        let _ = thread.join();
        freed();
    }))
}

/// The portal's name for each binding: what it does, so that the desktop
/// finds the user's choice again whatever else is bound, with a number
/// where two do the same.
fn names(bindings: &[HotkeyBinding]) -> Vec<String> {
    let mut names: Vec<String> = Vec::with_capacity(bindings.len());
    for binding in bindings {
        let mut name = binding.description.clone();
        let mut number = 1;
        while names.contains(&name) {
            number += 1;
            name = format!("{} {number}", binding.description);
        }
        names.push(name);
    }
    names
}

/// `chord` as the shortcuts specification of freedesktop.org writes it,
/// for example `CTRL+SHIFT+r`.
fn preferred(chord: Chord) -> String {
    let held = chord.modifiers;
    let mut parts: Vec<String> = [
        (held.control, "CTRL"),
        (held.alt, "ALT"),
        (held.shift, "SHIFT"),
        (held.platform, "LOGO"),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .map(|(_, name)| name.to_owned())
    .collect();
    parts.push(match chord.key {
        ChordKey::Letter(letter) => char::from(letter.to_ascii_lowercase()).to_string(),
        ChordKey::Digit(digit) => digit.to_string(),
        ChordKey::Function(number) => format!("F{number}"),
    });
    parts.join("+")
}

/// What became of each binding, from the shortcuts the desktop bound.
fn states(
    bindings: &[HotkeyBinding],
    names: &[String],
    bound: &[Shortcut],
) -> Vec<(HotkeyId, HotkeyState)> {
    bindings
        .iter()
        .zip(names)
        .map(|(binding, name)| {
            let state = match bound.iter().find(|shortcut| shortcut.id() == name) {
                Some(shortcut) if !shortcut.trigger_description().is_empty() => {
                    HotkeyState::Active {
                        trigger: shortcut.trigger_description().to_owned(),
                    }
                }
                // Left out by the user, or bound to no keys.
                _ => HotkeyState::Refused,
            };
            (binding.id, state)
        })
        .collect()
}

/// A session of the portal, on a connection of its own: what the portal
/// sends there is for this session.
struct Shortcuts {
    connection: zbus::Connection,
    portal: GlobalShortcuts,
    session: Session<GlobalShortcuts>,
    /// The names of the shortcuts pressed.
    pressed: Pin<Box<dyn Stream<Item = String> + Send>>,
}

impl Shortcuts {
    async fn open(bus: &Bus) -> Result<Self, HotkeyError> {
        let connection = bus.connect().await.map_err(|_| {
            info!("no global shortcuts: this session has no message bus");
            HotkeyError::Unavailable
        })?;
        // Says who asks where the desktop did not start the app itself.
        // Older portals have no such call, and know the app or not.
        if let Ok(id) = APP_ID.parse() {
            let told = ashpd::register_host_app_with_connection(connection.clone(), id).await;
            if let Err(error) = told {
                debug!(%error, "the portal was not told the application's id");
            }
        }
        let portal = GlobalShortcuts::with_connection(connection.clone())
            .await
            .map_err(|error| failed(&error))?;
        let session = portal
            .create_session(CreateSessionOptions::default())
            .await
            .map_err(|error| failed(&error))?;
        // Heard before the shortcuts exist: no press is missed.
        let pressed = portal
            .receive_activated()
            .await
            .map_err(|error| failed(&error))?
            .map(|press| press.shortcut_id().to_owned());
        Ok(Self {
            connection,
            portal,
            session,
            pressed: Box::pin(pressed),
        })
    }

    /// Ask for `bindings`, and wait for the user.
    async fn bind(
        &self,
        bindings: &[HotkeyBinding],
        names: &[String],
    ) -> Result<Vec<(HotkeyId, HotkeyState)>, HotkeyError> {
        let wanted: Vec<NewShortcut> = bindings
            .iter()
            .zip(names)
            .filter(|(binding, _)| binding.chord.is_allowed())
            .map(|(binding, name)| {
                NewShortcut::new(name, &binding.description)
                    .preferred_trigger(preferred(binding.chord).as_str())
            })
            .collect();
        let asked = Box::pin(self.portal.bind_shortcuts(
            &self.session,
            &wanted,
            None,
            BindShortcutsOptions::default(),
        ));
        let answer = match select(asked, Timer::after(ANSWER_WAIT)).await {
            Either::Left((answer, _)) => answer.and_then(|request| request.response()),
            Either::Right(_) => {
                info!("the desktop's question about global shortcuts was not answered");
                return Err(HotkeyError::Failed);
            }
        };
        match answer {
            Ok(answer) => Ok(states(bindings, names, answer.shortcuts())),
            Err(Error::Response(ResponseError::Cancelled)) => {
                info!("the user refused the global shortcuts");
                Ok(states(bindings, names, &[]))
            }
            Err(error) => Err(failed(&error)),
        }
    }

    /// Send the presses until `stopped`, or until the bus ends.
    async fn listen(
        &mut self,
        id_of: impl Fn(&str) -> Option<HotkeyId>,
        presses: &HotkeyPresses,
        mut stopped: oneshot::Receiver<()>,
    ) {
        while let Either::Left((Some(name), _)) = select(self.pressed.next(), &mut stopped).await {
            if let Some(id) = id_of(&name) {
                let _ = presses.press(id);
            }
        }
    }

    /// Give the keys back.
    async fn close(self) {
        // The desktop gives them back too when the connection ends.
        let _ = self.session.close().await;
        let _ = self.connection.close().await;
    }
}

/// What the port says of a portal's `error`; its cause is logged.
fn failed(error: &Error) -> HotkeyError {
    let is_absent = match error {
        Error::PortalNotFound(_) => true,
        Error::Zbus(error) | Error::Portal(PortalError::ZBus(error)) => is_absent(error),
        _ => false,
    };
    if is_absent {
        info!("no global shortcuts: this desktop has no portal for them");
        return HotkeyError::Unavailable;
    }
    warn!(%error, "the desktop did not take the global shortcuts");
    HotkeyError::Failed
}

#[cfg(test)]
mod tests;
